use super::{
    backend::{self, Backend},
    canvas::Drag,
    data::{Info, Presentation, Snapshot},
    element, parse, preference, system_motion,
};
use crate::{PreviewDownload, protocol::Request};
use futures_channel::mpsc::{Receiver, Sender};
use futures_util::StreamExt;
use leptos::prelude::*;
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::HtmlElement;

pub(super) enum Command {
    Repaint,
    Input(Request),
    Pointer,
    Download(PreviewDownload),
    Tick(u32, u32),
}

#[derive(Clone, Copy)]
pub(super) struct Ui {
    pub viewport: RwSignal<crate::PreviewViewport>,
    pub drafts: StoredValue<std::collections::HashMap<u64, (Option<u64>, forma_model::NativeForm)>>,
    pub info: StoredValue<Info>,
    pub snapshot: RwSignal<Arc<Snapshot>>,
    pub entry: Memo<usize>,
    sender: StoredValue<Sender<Command>>,
    pointer: StoredValue<Option<Request>>,
    pub paused: RwSignal<bool>,
    pub picking: RwSignal<bool>,
    pub drag: RwSignal<Option<Drag>>,
    pub selected: RwSignal<String>,
    pub collapsed: RwSignal<HashSet<String>>,
    pub point: RwSignal<Option<[f32; 2]>>,
    pub cursor_mode: RwSignal<super::cursor::Mode>,
    pub cursor_rtt_ms: RwSignal<u16>,
    pub cursor_offset: RwSignal<f32>,
    pub pressed: RwSignal<bool>,
    pub damage: RwSignal<bool>,
    pub focus_ring: RwSignal<bool>,
    pub regions: RwSignal<bool>,
    pub motion: RwSignal<bool>,
    pub cutoff: RwSignal<bool>,
    pub submitting: RwSignal<bool>,
    pub history: RwSignal<VecDeque<String>>,
    pub timing: RwSignal<f64>,
    pub error: RwSignal<Option<String>>,
}

impl Ui {
    pub fn new(info: Info, snapshot: Snapshot, sender: Sender<Command>) -> Self {
        let motion = RwSignal::new(snapshot.reduced_motion);
        let cutoff = RwSignal::new(snapshot.world_alpha_cutoff);
        let snapshot = RwSignal::new(Arc::new(snapshot));
        Self {
            drafts: StoredValue::new(Default::default()),
            info: StoredValue::new(info),
            motion,
            cutoff,
            snapshot,
            entry: Memo::new(move |_| snapshot.with(|s| s.entry)),
            sender: StoredValue::new(sender),
            pointer: StoredValue::new(None),
            viewport: RwSignal::new(
                preference("viewport")
                    .as_deref()
                    .and_then(crate::PreviewViewport::parse)
                    .unwrap_or_default(),
            ),
            paused: RwSignal::new(false),
            picking: RwSignal::new(false),
            drag: RwSignal::new(None),
            selected: RwSignal::new(String::new()),
            collapsed: RwSignal::new(HashSet::new()),
            point: RwSignal::new(None),
            cursor_mode: RwSignal::new(super::cursor::Mode::Game),
            cursor_rtt_ms: RwSignal::new(0),
            cursor_offset: RwSignal::new(0.),
            pressed: RwSignal::new(false),
            damage: RwSignal::new(false),
            focus_ring: RwSignal::new(false),
            regions: RwSignal::new(preference("regions").as_deref() == Some("1")),
            submitting: RwSignal::new(false),
            history: RwSignal::new(VecDeque::new()),
            timing: RwSignal::new(0.),
            error: RwSignal::new(None),
        }
    }

    pub fn title(self) -> String {
        let entry = self.entry.get();
        self.info.with_value(|info| {
            info.entries
                .get(entry)
                .map_or(&info.title, |e| &e.title)
                .clone()
        })
    }

    /// Copy a field only when it changes, without keeping an entire old frame alive.
    pub fn field<T>(self, select: fn(&Snapshot) -> &T) -> Memo<T>
    where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        Memo::new_owning(move |previous: Option<T>| {
            self.snapshot.with(|s| {
                let current = select(s);
                if let Some(old) = previous
                    && old == *current
                {
                    (old, false)
                } else {
                    (current.clone(), true)
                }
            })
        })
    }

    pub fn send(self, command: Command) {
        if let Err(error) = self.sender.write_value().try_send(command) {
            let message = if error.is_full() {
                "Preview is busy. Try again."
            } else {
                "Preview stopped."
            };
            match error.into_inner() {
                Command::Pointer => self.pointer.set_value(None),
                Command::Input(Request::Submit { .. } | Request::Cancel { .. }) => {
                    self.submitting.set(false)
                }
                _ => {}
            }
            self.fail(message.into());
        }
    }

    pub fn input(self, request: Request) {
        if matches!(
            request,
            Request::Drag {
                phase: forma_model::DragPhase::End | forma_model::DragPhase::Cancel,
                ..
            }
        ) {
            self.pointer.set_value(None);
        }
        self.send(Command::Input(request));
    }

    // Only the latest hover matters. Keep one pending sample even if an HTTP
    // paint spans several animation frames. Clicks and scrolls stay ordered.
    pub fn hover(self, request: Request) {
        if self.pointer.write_value().replace(request).is_none() {
            request_animation_frame(move || self.send(Command::Pointer));
        }
    }

    pub fn log(self, value: String) {
        self.history.update(|items| {
            if items.front() != Some(&value) {
                items.push_front(value);
                items.truncate(30);
            }
        });
    }

    fn fail(self, message: String) {
        self.log(format!("Error · {message}"));
        self.error.set(Some(message));
    }
}

fn now() -> f64 {
    window().performance().map_or(0., |clock| clock.now())
}

pub(super) fn observe(ui: Ui, live: bool) {
    if live {
        watch_server();
    }
    if let Ok(Some(query)) = window().match_media("(prefers-reduced-motion: reduce)") {
        let handler = Closure::<dyn Fn()>::new(move || {
            if preference("motion").is_none() {
                let reduced = system_motion();
                ui.motion.set(reduced);
                ui.input(Request::Motion { reduced });
            }
        });
        query.set_onchange(Some(handler.into_js_value().unchecked_ref()));
    }
    let visible = RwSignal::new(!document().hidden());
    let handler = Closure::<dyn Fn()>::new(move || visible.set(!document().hidden()));
    document().set_onvisibilitychange(Some(handler.into_js_value().unchecked_ref()));
    let sample = StoredValue::new(None::<(usize, f64)>);
    Effect::new(move |_| {
        let (entry, generation, next) = ui.snapshot.with(|s| (s.entry, s.generation, s.next_ms));
        let Some(delay) = next.filter(|_| visible.get() && !ui.paused.get()) else {
            sample.set_value(None);
            return;
        };
        let start = sample
            .get_value()
            .filter(|(i, _)| *i == entry)
            .map_or_else(now, |(_, t)| t);
        sample.set_value(Some((entry, start)));
        let wait = (start + f64::from(delay) - now() - 6.).max(0.) as u64;
        if let Ok(timer) = set_timeout_with_handle(
            move || {
                request_animation_frame(move || {
                    if ui.snapshot.with_untracked(|s| s.generation != generation)
                        || document().hidden()
                    {
                        return;
                    }
                    let time = now();
                    sample.set_value(Some((entry, time)));
                    ui.send(Command::Tick(generation, (time - start).round() as u32));
                })
            },
            Duration::from_millis(wait),
        ) {
            on_cleanup(move || timer.clear());
        }
    });
}

// The EventSource and its JS-owned listener live for this document only.
fn watch_server() {
    let Ok(source) = web_sys::EventSource::new("/api/events") else {
        return;
    };
    let mut boot = None;
    let handler =
        Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |event: web_sys::MessageEvent| {
            let next = event.data().as_string();
            if boot.is_some() && boot != next {
                let _ = window().location().reload();
            }
            boot = next;
        });
    let _ =
        source.add_event_listener_with_callback("boot", handler.into_js_value().unchecked_ref());
}

fn generation(request: &Request) -> Option<u32> {
    match *request {
        Request::Dispatch { generation, .. }
        | Request::Pressed { generation, .. }
        | Request::Press { generation, .. }
        | Request::Secondary { generation, .. }
        // Subsequent phases refer to the original generation even when
        // the start or a move has published a new frame.
        | Request::Drag { generation, phase: forma_model::DragPhase::Start, .. }
        | Request::Hover { generation, .. }
        | Request::Focus { generation, .. }
        | Request::Navigate { generation, .. }
        | Request::Submit { generation, .. }
        | Request::Cancel { generation }
        | Request::WorldHover { generation, .. } => Some(generation),
        _ => None,
    }
}

pub(super) async fn run(mut backend: impl Backend, ui: Ui, mut queue: Receiver<Command>) {
    let mut audio = super::audio::Synth::default();
    let initial = ui.snapshot.get_untracked();
    let mut retry = false;
    let mut opener = None;
    let start = now();
    if let Err(message) =
        backend::paint(&mut backend, &initial, true, ui.viewport.get_untracked()).await
    {
        ui.fail(message);
        retry = true;
    }
    ui.timing.set(now() - start);
    if initial.form.is_some() {
        focus_form();
    }
    drop(initial);
    // A burst can arrive while a previous wheel event is painting. Only rebase
    // wheel events across consecutive scrolls in this same mount.
    let mut wheel_chain = None;
    while let Some(command) = queue.next().await {
        let current = ui.snapshot.get_untracked();
        let mut request = match command {
            Command::Repaint => {
                if let Err(message) =
                    backend::paint(&mut backend, &current, true, ui.viewport.get_untracked()).await
                {
                    ui.fail(message);
                    retry = true;
                }
                continue;
            }
            Command::Download(item) => {
                if let Err(message) = backend::download(&backend, &item).await {
                    ui.fail(message);
                }
                continue;
            }
            Command::Tick(generation, millis) => {
                if ui.paused.get_untracked()
                    || generation != current.generation
                    || current.next_ms.is_none()
                    || document().hidden()
                {
                    continue;
                }
                Request::Advance { millis }
            }
            Command::Pointer => {
                let Some(request) = ui.pointer.write_value().take() else {
                    continue;
                };
                if ui.picking.get_untracked()
                    || (ui.drag.with_untracked(Option::is_some)
                        && !matches!(request, Request::Drag { .. }))
                {
                    continue;
                }
                request
            }
            Command::Input(request) => request,
        };
        // A release has no target or action. A drag or Enter can publish a new
        // generation while the release waits in the same ordered input queue.
        if let Request::Pressed {
            generation,
            index: None,
        } = &mut request
        {
            *generation = current.generation;
        }
        let wheel = matches!(request,Request::Hover{scroll,..} if scroll!=[0,0]);
        if wheel
            && let Request::Hover { generation, .. } = &mut request
            && let Some((first, last)) = wheel_chain
            && last == current.generation
            && (first..=last).contains(generation)
        {
            *generation = last;
        }
        let form = matches!(request, Request::Submit { .. } | Request::Cancel { .. });
        if generation(&request).is_some_and(|g| g != current.generation) {
            if form {
                ui.submitting.set(false);
            }
            continue;
        }
        let start = now();
        let result = update(&mut backend, ui, &current, request, &mut opener, retry).await;
        if form {
            ui.submitting.set(false);
        }
        match result {
            Ok(true) => {
                let next = ui.snapshot.get_untracked();
                if wheel
                    && current.mount.is_some()
                    && current.mount == next.mount
                    && current.entry == next.entry
                {
                    let start = wheel_chain
                        .filter(|(_, last)| *last == current.generation)
                        .map_or(current.generation, |(first, _)| first);
                    wheel_chain = Some((start, next.generation));
                } else if next.generation != current.generation || current.mount != next.mount {
                    wheel_chain = None;
                }
                retry = false;
                if let Err(error) = audio.update(next.notes.as_ref()) {
                    ui.fail(format!("Audio unavailable ({error:?})"));
                } else {
                    ui.error.set(None);
                }
                ui.timing.set(now() - start);
            }
            Ok(false) => {}
            Err(error) => {
                wheel_chain = None;
                retry = true;
                ui.fail(error);
            }
        }
    }
}

async fn update(
    backend: &mut impl Backend,
    ui: Ui,
    current: &Snapshot,
    request: Request,
    opener: &mut Option<(usize, String)>,
    retry: bool,
) -> Result<bool, String> {
    let activated = match request {
        Request::Dispatch { index, .. } | Request::Press { index, .. } => current.node(index),
        _ => None,
    };
    let reset = matches!(request, Request::Reset {});
    let open = matches!(
        request,
        Request::Open { .. } | Request::Player { .. } | Request::Disconnect {}
    );
    let direct = matches!(
        request,
        Request::Pressed { .. } | Request::Hover { .. } | Request::Navigate { .. }
    );
    let world = matches!(
        request,
        Request::WorldHover { .. } | Request::WorldAlpha { .. }
    );
    let grid = matches!(request, Request::CarrierGrid { .. });
    let disconnecting = matches!(request, Request::Disconnect {});
    let switching = matches!(request, Request::Player { .. }) || disconnecting;
    if switching {
        super::form::save_draft(ui, current);
    }
    let result = backend.input(request).await?;
    if result == "false" || (direct && result == "null") {
        return Ok(false);
    }
    if world || grid {
        if grid || current.presentation == Presentation::WorldPanel {
            backend::paint(backend, current, true, ui.viewport.get_untracked()).await?;
        }
        return Ok(true);
    }
    if reset {
        backend
            .input(Request::Motion {
                reduced: ui.motion.get_untracked(),
            })
            .await?;
        ui.drafts.update_value(|drafts| drafts.clear());
        ui.history.update(VecDeque::clear);
    }
    let next: Snapshot = if direct {
        parse(&result)?
    } else {
        parse(&backend.render().await?)?
    };
    if switching
        && (disconnecting || current.player == next.player)
        && let Some(old) = current.connection
    {
        ui.drafts.write_value().remove(&old);
    }
    let painted = backend::paint(backend, &next, retry, ui.viewport.get_untracked()).await;
    if reset || open || current.entry != next.entry {
        ui.selected.update(String::clear);
        ui.collapsed.update(HashSet::clear);
    }
    if reset || open {
        *opener = None;
    }
    if next.generation != current.generation {
        ui.log(format!(
            "Frame · #{} · {}",
            next.generation,
            next.damage_name()
        ));
    }
    let new_surface = reset || open || current.mount != next.mount || current.entry != next.entry;
    let removed = ui.drag.with_untracked(|drag| {
        drag.as_ref().is_some_and(|d| {
            next.frame
                .as_ref()
                .and_then(|frame| d.target(frame))
                .is_none()
        })
    });
    if new_surface || removed {
        super::canvas::release_capture(ui);
        ui.point.set(None);
        ui.pointer.set_value(None);
    }
    if let Some(node) = activated {
        ui.log(format!("Activate · {}", node.label));
        if next.form.is_some() {
            *opener = Some((current.entry, node.key.clone()));
        }
    }
    let form = next.form.is_some();
    let entering_form = form && (open || reset || current.form != next.form);
    let focus = if current.form.is_some() && !form {
        opener.take()
    } else {
        let active = document()
            .active_element()
            .filter(|e| e.has_attribute("data-index"));
        activated
            .map(|n| n.key.clone())
            .or_else(|| active.and_then(|e| e.get_attribute("data-key")))
            .map(|key| (current.entry, key))
    };
    let entry = next.entry;
    if form {
        ui.picking.set(false);
    }
    ui.snapshot.set(Arc::new(next));
    if entering_form {
        focus_form();
    } else if !form && (open || current.form.is_some() || focus.is_some()) {
        request_animation_frame(move || {
            let source = focus.filter(|(from, _)| *from == entry && !open);
            let index = ui.snapshot.with_untracked(|s| {
                let (_, key) = source?;
                if s.presentation.uses_canvas() {
                    return s.focused;
                }
                let frame = s.frame.as_ref()?;
                let mut targets = frame.semantics.iter().filter_map(|n| {
                    n.target
                        .as_ref()
                        .filter(|t| t.focusable)
                        .map(|t| (&n.key, t.index))
                });
                targets
                    .clone()
                    .find(|(k, _)| **k == key)
                    .or_else(|| targets.next())
                    .map(|(_, i)| i)
            });
            let target = index
                .and_then(|i| {
                    document()
                        .query_selector(&format!("#buttons button[data-index='{i}']"))
                        .ok()
                        .flatten()
                })
                .and_then(|node| node.dyn_into::<HtmlElement>().ok())
                .or_else(|| element("title"));
            if let Some(node) = target {
                let _ = node.focus();
            }
        });
    }
    painted.map(|()| true)
}

fn focus_form() {
    request_animation_frame(|| {
        if let Ok(Some(field)) =
            document().query_selector("#buttons form :is(input, textarea, select, button)")
        {
            let _ = field.unchecked_into::<HtmlElement>().focus();
        }
    });
}
