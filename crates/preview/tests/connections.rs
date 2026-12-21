//! Exercise the host contract without relying on Workbench's own state management.
#![cfg(all(feature = "build", not(target_arch = "wasm32")))]

use forma_assets::GlyphIndex;
use forma_model::{EngineError, Input, Node};
use forma_preview::{
    PreviewApp, PreviewContext, PreviewEntry, PreviewSession, PreviewState, PreviewSurface,
    PreviewTiming, PreviewUpdate, Workbench,
};
use forma_render::{CanvasFrame, Damage, Engine};
use forma_runtime::Viewer;
use serde_json::Value;
use std::{cell::Cell, rc::Rc, time::Duration};

const DELAY: Duration = Duration::from_millis(25);

#[derive(Default)]
struct Counts {
    fail: Cell<bool>,
    local_steps: Cell<usize>,
    hidden_queries: Cell<usize>,
    draws: Cell<usize>,
    shared_steps: Cell<usize>,
    initial_deadline: Cell<Option<Duration>>,
    local_delta: Cell<Duration>,
}

// Deliberately neither Clone nor Send. The host clones only local state for inputs and advertised downloads.
#[derive(Default)]
struct Simulation(Rc<Counts>);

#[derive(Clone)]
struct Player {
    counts: Rc<Counts>,
    watches: bool,
    fired: bool,
    edits: usize,
}

impl PreviewApp for Simulation {
    type Action = ();
    type Local = Player;
    type Shared = Option<Duration>;

    fn create_shared(&self) -> Option<Duration> {
        None
    }
    fn connect(&self, viewer: Viewer) -> Player {
        Player {
            counts: Rc::clone(&self.0),
            watches: viewer.player.0 == 1,
            fired: false,
            edits: 0,
        }
    }
    fn title(&self) -> &str {
        "Connections"
    }
    fn entries(&self) -> Vec<PreviewEntry> {
        Vec::new()
    }
    fn player_count(&self) -> usize {
        512
    }
    fn shared_deadline(&self, enabled: &Option<Duration>) -> Option<Duration> {
        enabled.map(|t| t + Duration::from_millis(100))
    }
    fn advance_shared(&self, epoch: &mut Option<Duration>, delta: Duration) {
        *epoch = epoch.map(|t| t + delta);
        assert!(delta >= Duration::from_millis(100));
        self.0.shared_steps.set(self.0.shared_steps.get() + 1);
    }
}

impl PreviewState<Simulation> for Player {
    fn active_entry(&self) -> usize {
        0
    }
    fn meta(&self, _: PreviewContext<'_, Option<Duration>>) -> forma_preview::PreviewMeta {
        forma_preview::PreviewMeta {
            downloads: vec![forma_preview::PreviewDownload {
                id: "sample".into(),
                label: "Sample".into(),
                filename: "sample.png".into(),
            }],
            ..Default::default()
        }
    }
    fn export_rgba(&self, id: &str) -> Result<Option<(u16, u16, Vec<u8>)>, String> {
        assert_eq!(
            id, "sample",
            "only advertised ids may reach the application"
        );
        Ok(Some((1, 1, vec![u8::from(self.edits > 0), 0, 0, 255])))
    }
    fn interaction_revision(&self) -> u64 {
        self.edits as u64
    }

    fn timing(&self, ctx: PreviewContext<'_, Option<Duration>>) -> PreviewTiming {
        if ctx.background() {
            self.counts
                .hidden_queries
                .set(self.counts.hidden_queries.get() + 1);
        }
        PreviewTiming {
            local_deadline: if self.watches && !self.fired {
                ctx.shared()
                    .map(|t| t + DELAY)
                    .or_else(|| self.counts.initial_deadline.get())
            } else {
                None
            },
            ..Default::default()
        }
    }
    fn advance_local(&mut self, ctx: &mut PreviewUpdate<'_, Option<Duration>>, delta: Duration) {
        if self.watches
            && !self.fired
            && let Some(epoch) = *ctx.shared()
        {
            self.counts.local_delta.set(delta);
            assert_eq!(ctx.now.saturating_sub(epoch), DELAY);
            self.fired = true;
            self.counts
                .local_steps
                .set(self.counts.local_steps.get() + 1);
        }
    }
    fn open(
        &mut self,
        ctx: &mut PreviewUpdate<'_, Option<Duration>>,
        index: usize,
    ) -> Result<(), String> {
        self.edits += 1;
        *ctx.shared_mut() = Some(ctx.now);
        if index > 0 {
            return Err("rejected".into());
        }
        Ok(())
    }
    fn input(
        &mut self,
        ctx: &mut PreviewUpdate<'_, Option<Duration>>,
        (): (),
        _: Input,
    ) -> Result<(), String> {
        self.edits += 1;
        *ctx.shared_mut() = Some(ctx.now);
        Ok(())
    }
    fn render(
        &self,
        _: PreviewContext<'_, Option<Duration>>,
        _: Option<&PreviewSurface<()>>,
        index: &GlyphIndex,
    ) -> Result<(PreviewSurface<()>, Damage), EngineError> {
        if self.counts.fail.get() {
            return Err(EngineError::InvalidState("unavailable"));
        }
        self.counts.draws.set(self.counts.draws.get() + 1);
        let node = Node::new("button").size(24, 24).on_click(());
        let frame = CanvasFrame::render(&Engine::new(index.text()), index, node)?;
        Ok((PreviewSurface::Screen(frame), Damage::Full))
    }
}

fn session() -> Result<PreviewSession<Simulation>, forma_preview::PreviewError> {
    let bundle = Workbench::new("probe")
        .screen(
            "view",
            "View",
            |_| Node::new("button").size(24, 24).on_click(()),
            |_, _| Ok(()),
        )
        .build_bundle()?;
    Ok(PreviewSession::with_app(Simulation::default(), bundle))
}

fn render(session: &mut PreviewSession<Simulation>) -> Result<Value, String> {
    serde_json::from_str(&session.render()?).map_err(|e| e.to_string())
}

#[test]
fn downloads_require_the_advertised_window_and_a_completed_publication() {
    let mut s = session().unwrap();
    let first = render(&mut s).unwrap();
    let window = s.window();
    let revision = first["visualRevision"].as_u64().unwrap();
    assert_eq!(s.export_rgba("private", window, revision).unwrap(), None);
    assert_eq!(
        s.export_rgba("sample", window, revision)
            .unwrap()
            .unwrap()
            .2[0],
        0
    );
    s.dispatch(
        serde_json::from_value(first["generation"].clone()).unwrap(),
        0,
    )
    .unwrap();
    assert!(s.export_rgba("sample", window, revision).is_err());
    s.app().0.fail.set(true);
    assert!(s.render().is_err());
    assert!(s.export_rgba("sample", window, revision).is_err());
    s.app().0.fail.set(false);
    let next = render(&mut s).unwrap()["visualRevision"].as_u64().unwrap();
    assert!(s.export_rgba("sample", window, revision).is_err());
    assert_eq!(
        s.export_rgba("sample", window, next).unwrap().unwrap().2[0],
        1
    );
    s.reconnect(0).unwrap();
    let newer = render(&mut s).unwrap()["visualRevision"].as_u64().unwrap();
    assert!(s.export_rgba("sample", window, newer).is_err());
}

#[test]
fn host_assigns_windows_and_retries_only_publication() {
    let mut s = session().unwrap();
    let first = render(&mut s).unwrap();
    assert_eq!(first["player"], 0);
    assert_eq!(first["connection"], 1);
    assert_eq!(first["mount"], 1);
    let window = s.window();
    assert!(s.open(1).is_err());
    assert_eq!(window, s.window());
    assert_eq!(s.local().edits, 0);
    assert!(s.shared().is_none());
    let generation = serde_json::from_value(first["generation"].clone()).unwrap();
    let pixels = s.pixels(0, 0, 1, 1).unwrap();
    s.dispatch(generation, 0).unwrap();
    s.app().0.fail.set(true);
    assert!(s.render().is_err());
    assert_eq!(s.pixels(0, 0, 1, 1).unwrap(), pixels);
    assert!(s.dispatch(generation, 0).is_err());
    assert!(s.shared().is_some());
    assert_eq!(s.local().edits, 1);
    s.app().0.fail.set(false);
    let next = render(&mut s).unwrap();
    assert_ne!(next["generation"], generation);
    assert_eq!(s.local().edits, 1);
    assert_eq!(s.window(), window);
    s.open(0).unwrap();
    render(&mut s).unwrap();
    assert_ne!(s.window().mount, window.mount);
    s.switch_player(1).unwrap();
    s.app().0.fail.set(true);
    assert!(s.render().is_err());
    assert!(s.pixels(0, 0, 1, 1).is_err());
    assert!(s.pixels_hd().unwrap().is_empty());
    s.app().0.fail.set(false);
    let other = render(&mut s).unwrap();
    assert_eq!(other["player"], 1);
    assert_ne!(other["connection"], first["connection"]);
    s.reconnect(1).unwrap();
    assert_ne!(render(&mut s).unwrap()["connection"], other["connection"]);
    s.reset();
    assert!(s.pixels(0, 0, 1, 1).is_err());
    assert_ne!(render(&mut s).unwrap()["connection"], first["connection"]);
    assert!(s.shared().is_none());
}

#[test]
fn only_dependent_timers_wake_and_receive_the_accumulated_delta() {
    let mut s = session().unwrap();
    let counts = Rc::clone(&s.app().0);
    for slot in 1..512 {
        s.switch_player(slot).unwrap();
    }
    render(&mut s).unwrap();
    counts.hidden_queries.set(0);
    s.advance(300).unwrap();
    assert!(render(&mut s).unwrap()["nextMs"].is_null());
    assert_eq!(counts.hidden_queries.get(), 0);
    s.open(0).unwrap();
    assert_eq!(render(&mut s).unwrap()["nextMs"], 25);
    assert_eq!(counts.hidden_queries.get(), 1);
    s.advance(24).unwrap();
    assert_eq!(render(&mut s).unwrap()["nextMs"], 1);
    assert_eq!(counts.local_steps.get(), 0);
    s.advance(1).unwrap();
    assert_eq!(render(&mut s).unwrap()["nextMs"], 75);
    assert_eq!(counts.local_steps.get(), 1);
    assert_eq!(counts.hidden_queries.get(), 2);
    assert!(counts.draws.get() <= 5);
    s.advance(75).unwrap();
    assert_eq!(render(&mut s).unwrap()["nextMs"], 100);
    assert_eq!(counts.shared_steps.get(), 1);
    assert_eq!(counts.hidden_queries.get(), 2);
    s.switch_player(0).unwrap();
    assert!(s.local().fired);
}

#[test]
fn disconnect_and_reset_remove_parked_deadlines() {
    let mut s = session().unwrap();
    s.switch_player(1).unwrap();
    s.open(0).unwrap();
    assert_eq!(render(&mut s).unwrap()["nextMs"], 25);
    s.disconnect(0).unwrap();
    assert_eq!(render(&mut s).unwrap()["nextMs"], 100);
    s.advance(25).unwrap();
    render(&mut s).unwrap();
    assert_eq!(s.app().0.local_steps.get(), 0);
    s.reset();
    assert!(render(&mut s).unwrap()["nextMs"].is_null());
}

#[test]
fn a_replaced_hidden_deadline_uses_the_new_task_epoch_and_keeps_connection_time() {
    let mut s = session().unwrap();
    let counts = Rc::clone(&s.app().0);
    counts.initial_deadline.set(Some(Duration::from_secs(1)));
    s.switch_player(1).unwrap();
    assert_eq!(render(&mut s).unwrap()["nextMs"], 1000);
    s.advance(500).unwrap();
    assert_eq!(render(&mut s).unwrap()["nextMs"], 500);
    s.open(0).unwrap();
    assert_eq!(render(&mut s).unwrap()["nextMs"], 25);
    s.advance(24).unwrap();
    assert_eq!(render(&mut s).unwrap()["nextMs"], 1);
    assert_eq!(counts.local_steps.get(), 0);
    s.advance(1).unwrap();
    assert_eq!(counts.local_steps.get(), 1);
    assert_eq!(counts.local_delta.get(), Duration::from_millis(525));
}
