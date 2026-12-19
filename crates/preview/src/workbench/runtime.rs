//! Dispatch actions, sample motion and render the active entry.
use super::drawing::{Draw, Drawing};
use super::{ActionContext, EntryKind, Workbench, WorkbenchAction, WorkbenchEntry};
use crate::{PreviewApp, PreviewEntry, PreviewMeta, PreviewSurface};
use forma_assets::GlyphIndex;
use forma_model::{EngineError, FormValues, Input, Node};
use forma_render::{
    CanvasFrame, Damage, NativeDialogFrame, WorldPanelFrame,
    motion::{MotionPolicy, Tracks},
};
use forma_runtime::Session;
use std::{sync::Arc, time::Duration};

impl Workbench {
    fn apply_context(&mut self, ctx: ActionContext) -> Result<(), String> {
        match ctx.navigation {
            None => {
                self.state.session = ctx.state.session;
                if !ctx.scheduled.is_empty() {
                    let mut queue = self.scheduled.lock().map_err(|_| "timer queue poisoned")?;
                    for (delay, action) in ctx.scheduled {
                        queue.schedule(self.elapsed, delay, action);
                    }
                }
            }
            Some(super::Navigation::OpenPage(id)) => {
                let next = self
                    .registry
                    .entries
                    .iter()
                    .position(|entry| entry.meta.id == id)
                    .ok_or_else(|| format!("unknown entry '{id}'"))?;
                if !self.registry.entries[next].kind.is_page() {
                    return Err(format!("'{id}' is not a foreground page"));
                }
                self.enter(next, ctx.state.session)?;
            }
            Some(super::Navigation::Back | super::Navigation::ClosePage)
                if !self.registry.entries[self.active].kind.is_page() =>
            {
                return Err("navigation requires a foreground page".into());
            }
            Some(super::Navigation::Back) => {
                let previous = self.history.pop();
                self.remount(previous);
            }
            Some(super::Navigation::ClosePage) => {
                self.history.close();
                self.remount(None);
            }
        }
        self.state.preference = ctx.state.preference;
        self.state.set_store(ctx.state.store);
        self.revision = self.revision.saturating_add(1);
        if let Some(status) = ctx.status {
            self.status = Some(status);
        }
        Ok(())
    }

    fn enter(&mut self, entry: usize, previous: Arc<Session>) -> Result<(), String> {
        if entry >= self.registry.entries.len() {
            return Err(format!("unknown entry {entry}"));
        }
        let world = matches!(self.registry.entries[entry].kind, EntryKind::WorldPanel(..));
        let leaving_world = matches!(
            self.registry.entries[self.active].kind,
            EntryKind::WorldPanel(..)
        );
        if !self.closed
            && self.registry.entries[entry].kind.is_page()
            && self.registry.entries[self.active].kind.is_page()
        {
            self.history
                .push((self.active, previous))
                .map_err(|e| e.to_string())?;
        } else {
            self.history.close();
            if !self.closed && leaving_world {
                Arc::make_mut(&mut self.panels).insert(self.active, previous);
            }
        }
        let next = if world {
            Arc::make_mut(&mut self.panels)
                .remove(&entry)
                .unwrap_or_default()
        } else {
            Arc::default()
        };
        self.remount(Some((entry, next)));
        Ok(())
    }

    // History restores only local view state. Timers and animation tracks never cross mounts.
    fn remount(&mut self, next: Option<(usize, Arc<Session>)>) {
        // Release the previous mount's queue, including any drained capacity.
        self.scheduled = Default::default();
        self.elapsed = Duration::ZERO;

        self.closed = next.is_none();
        (self.active, self.state.session) = next.unwrap_or_else(|| (self.active, Arc::default()));
        self.mount.0 = self.mount.0.saturating_add(1);
        self.state.mount = self.mount;
        self.motion = super::Motion::default();
    }

    fn appearance(&self) -> Option<forma_model::Theme> {
        self.registry
            .appearance
            .as_ref()
            .and_then(|select| select(&self.state, self.active))
    }
    fn effective_cursor(&self, theme: Option<&forma_model::Theme>) -> forma_model::CursorStyle {
        let Some(theme) = theme else {
            return self.registry.cursor_style.unwrap_or_default();
        };
        let mut cursor = self.registry.cursor_style.unwrap_or(theme.cursor);
        if theme.accessibility().high_contrast {
            cursor.palette = forma_model::CursorPalette::HighContrast;
        }
        cursor
    }
    fn motion_policy(&self) -> MotionPolicy {
        if self.reduced_motion || self.appearance().is_some_and(|theme| theme.motion.reduced) {
            return MotionPolicy::Reduced;
        }
        match self
            .registry
            .entries
            .get(self.active)
            .map(|entry| &entry.kind)
        {
            Some(EntryKind::WorldPanel(..)) => self
                .registry
                .policies
                .get(&self.active)
                .copied()
                .unwrap_or(MotionPolicy::Economy),
            Some(EntryKind::NativeDialog(..)) => MotionPolicy::NativeDialog,
            _ => MotionPolicy::Tick,
        }
    }

    fn frame_interval(&self, policy: MotionPolicy) -> Option<Duration> {
        if self.smooth_preview && policy != MotionPolicy::Reduced {
            Some(Duration::from_nanos(16_666_667))
        } else {
            policy.next(true, None)
        }
    }

    pub(super) fn retarget_view<A>(
        &self,
        view: &mut Node<A>,
        scope: &forma_render::motion::MotionLayout,
    ) -> Result<(Tracks, Option<Duration>), EngineError> {
        let prev_tracks = self
            .motion
            .0
            .lock()
            .ok()
            .map(|state| Arc::clone(&state.tracks))
            .unwrap_or_default();
        let policy = self.motion_policy();
        let reduced = policy == MotionPolicy::Reduced;
        if reduced {
            view.reduce_motion();
        }
        let plan = forma_render::motion::MotionPlan::new(view, scope);
        let next_tracks = prev_tracks.retarget_in(view, self.elapsed, reduced, scope)?;
        let change = next_tracks.next_change(self.elapsed);
        let playing = change.is_some();
        if playing || next_tracks.retains_sample() {
            next_tracks.sample(view, self.elapsed)?;
        }
        let image_delay = plan
            .next_image(self.elapsed)
            .into_iter()
            .chain(change)
            .min();
        let active = plan.client_motion();
        let delay = if reduced {
            change
        } else {
            self.frame_interval(policy).and_then(|interval| {
                if active {
                    Some(interval)
                } else {
                    image_delay.map(|d| d.max(interval))
                }
            })
        };
        view.sample_images(if reduced {
            Duration::ZERO
        } else {
            self.elapsed
        });

        Ok((next_tracks, delay))
    }

    fn commit_tracks(
        &self,
        mut tracks: Tracks,
        next_motion: Option<Duration>,
        events: Vec<(WorkbenchAction, forma_model::AnimationOutcome)>,
    ) {
        let next_motion = if tracks.needs_layout() && tracks.playing(self.elapsed) {
            let delay = self.frame_interval(self.motion_policy());
            delay.into_iter().chain(next_motion).min()
        } else {
            next_motion
        };
        tracks.settle(self.elapsed);
        if let Ok(mut state) = self.motion.0.lock() {
            state.tracks = Arc::new(tracks);
            state.next_motion = if events.is_empty() {
                next_motion
            } else {
                Some(Duration::ZERO)
            };
            state.events = events;
        }
    }
}

impl PreviewApp for Workbench {
    type Action = WorkbenchAction;

    fn begin_frame(&self) {
        if let Ok(mut state) = self.motion.0.lock() {
            state.checkpoint = Some((Arc::clone(&state.tracks), state.next_motion));
        }
    }

    fn end_frame(&self, published: bool) {
        if let Ok(mut state) = self.motion.0.lock() {
            if let Some((tracks, next)) = state.checkpoint.take()
                && !published
            {
                state.tracks = tracks;
                state.next_motion = next;
            }
            let events = std::mem::take(&mut state.events);
            drop(state);
            if published
                && !events.is_empty()
                && let Ok(mut queue) = self.scheduled.lock()
            {
                for (action, outcome) in events {
                    queue.schedule(
                        self.elapsed,
                        Duration::ZERO,
                        Box::new(move |ctx| {
                            ctx.input = Input::Animation(outcome);
                            (action.0)(ctx)
                        }),
                    );
                }
            }
        }
    }

    fn title(&self) -> &str {
        &self.registry.title
    }

    fn entries(&self) -> Vec<PreviewEntry> {
        self.registry
            .entries
            .iter()
            .map(|entry| entry.meta.clone())
            .collect()
    }

    fn next_timer(&self) -> Option<Duration> {
        self.scheduled
            .lock()
            .ok()?
            .next_due()
            .map(|due| due.saturating_sub(self.elapsed))
    }
    fn catalog(&self) -> Option<&'static forma_i18n::Catalog> {
        self.registry.catalog
    }
    fn content_locale(&self) -> forma_i18n::Localizer {
        let Some(c) = self.catalog() else {
            return Default::default();
        };
        if self
            .registry
            .entries
            .get(self.active)
            .is_some_and(|e| matches!(e.kind, EntryKind::WorldPanel(..)))
            && !self.registry.personal.contains(&self.active)
        {
            return c.default_locale();
        }
        c.select(&self.state.preference, &self.state.client_locale)
    }
    fn client_locale(&self) -> forma_i18n::Localizer {
        self.catalog()
            .map_or_else(Default::default, |c| c.resolve(&self.state.client_locale))
    }
    fn set_client_locale(&mut self, tag: &str) {
        let before = self.content_locale();
        self.state.client_locale = tag.to_owned();
        if before != self.content_locale() {
            self.revision = self.revision.saturating_add(1)
        }
    }
    fn player_count(&self) -> usize {
        self.players
    }
    fn viewer(&self) -> Option<forma_runtime::Viewer> {
        Some(self.state.viewer)
    }
    fn connect(&mut self, viewer: forma_runtime::Viewer) {
        self.state.set_viewer(viewer);
        self.state.preference = Default::default();
        self.motion = super::Motion::default();
        self.scheduled = Default::default();
        self.state.session = Arc::default();
    }
    fn sync_shared(&mut self, other: &Self) {
        // Motion is a preference of the workbench, shared by all player slots.
        self.reduced_motion = other.reduced_motion;
        self.tick_clock = other.tick_clock;
        self.tick_times.clone_from(&other.tick_times);
        if !Arc::ptr_eq(&self.state.store, &other.state.store) {
            self.state.set_store(Arc::clone(&other.state.store));
            self.revision = self.revision.saturating_add(1);
        }
        for &id in self.shared_panels.iter() {
            let session = if other.active == id && !other.closed {
                Some(&other.state.session)
            } else {
                other.panels.get(&id)
            };
            if let Some(session) = session {
                if self.active == id && !self.closed {
                    self.state.session = Arc::clone(session);
                } else if !self
                    .panels
                    .get(&id)
                    .is_some_and(|old| Arc::ptr_eq(old, session))
                {
                    Arc::make_mut(&mut self.panels).insert(id, Arc::clone(session));
                }
            }
        }
    }
    fn active_entry(&self) -> usize {
        self.active
    }

    fn open(&mut self, index: usize) -> Result<(), String> {
        self.enter(index, Arc::clone(&self.state.session))
    }

    fn session(&self) -> Option<&Session> {
        Some(&self.state.session)
    }
    fn session_mut(&mut self) -> Option<&mut Session> {
        Some(Arc::make_mut(&mut self.state.session))
    }
    fn exit_native_dialog(&mut self) -> Result<(), String> {
        self.history.close();
        self.remount(None);
        Ok(())
    }

    fn interaction_revision(&self) -> Option<(forma_runtime::MountId, u64)> {
        Some((self.mount, self.revision))
    }

    fn render(
        &self,
        previous: Option<(&Self, &PreviewSurface<Self::Action>)>,
        index: &GlyphIndex,
    ) -> Result<(PreviewSurface<Self::Action>, Damage), EngineError> {
        if self.closed {
            let frame =
                CanvasFrame::render(&self.engine(index.text()), index, Node::new("closed"))?;
            return Ok((PreviewSurface::Screen(frame), Damage::Full));
        }
        let entry = self
            .registry
            .entries
            .get(self.active)
            .ok_or(EngineError::InvalidState("preview has no entries"))?;
        if let Some((old, surface)) = previous
            && old.mount == self.mount
            && (matches!(surface, PreviewSurface::NativeForm(_))
                || matches!(surface,PreviewSurface::NativeDialog(frame) if frame.exit().is_none()))
        {
            return Ok((surface.clone(), Damage::None));
        }
        let engine = self.engine(index.text());
        match &entry.kind {
            EntryKind::Screen(view_fn) | EntryKind::Hud(view_fn) => {
                let Drawing {
                    view,
                    tracks: mut next_tracks,
                    next: playing,
                } = view_fn(Draw::Live(
                    self,
                    &engine.with_resources(index.layers(), index.native_fonts()),
                ))?;
                let mut events = Vec::new();
                next_tracks.collect_events(view.tree(), self.elapsed, |id, outcome| {
                    if let Some(action) = view.bindings().get(*id) {
                        events.push((action.clone(), outcome));
                    }
                });
                let same_entry = match previous {
                    Some((
                        prev_app,
                        PreviewSurface::Screen(prev_frame) | PreviewSurface::Hud(prev_frame),
                    )) if prev_app.mount == self.mount && prev_app.active == self.active => {
                        Some(prev_frame)
                    }
                    _ => None,
                };
                let mut frame = match same_entry {
                    Some(prev_frame) => prev_frame.reconcile(&engine, index, view)?,
                    None => CanvasFrame::render(&engine, index, view)?,
                };
                let theme = self.appearance();
                frame.cursor_style = self.effective_cursor(theme.as_ref());
                if let Some(theme) = theme {
                    frame.motion = theme.motion.into();
                }
                std::sync::Arc::make_mut(&mut frame.motion).reduced |= self.reduced_motion;
                frame.bind_layout(index, &mut next_tracks, self.elapsed)?;
                let damage = same_entry.map_or(Damage::Full, |prev| frame.damage_since(prev));
                self.commit_tracks(next_tracks, playing, events);
                Ok((
                    if matches!(entry.kind, EntryKind::Hud(_)) {
                        PreviewSurface::Hud(frame)
                    } else {
                        PreviewSurface::Screen(frame)
                    },
                    damage,
                ))
            }
            EntryKind::NativeDialog(spec_fn) => {
                let mut spec = spec_fn(&self.state)?;
                let (mut next_tracks, playing) = if spec.is_live() {
                    let profile = spec.profile();
                    let layout = if forma_render::motion::MotionLayout::required(spec.root_mut()) {
                        let root = forma_model::Resolved::from(spec.root_mut().clone());
                        forma_render::motion::MotionLayout::measure(
                            &engine.with_resources(index.layers(), index.native_fonts()),
                            root.tree(),
                            profile,
                        )?
                    } else {
                        Default::default()
                    };
                    self.retarget_view(spec.root_mut(), &layout)?
                } else {
                    spec.root_mut().sample_images(Duration::ZERO);
                    (Tracks::default(), None)
                };
                let mut events = Vec::new();
                next_tracks.collect_events(spec.root_mut(), self.elapsed, |action, outcome| {
                    events.push((action.clone(), outcome))
                });
                let frame = NativeDialogFrame::render(&engine, index, spec)?;
                self.commit_tracks(next_tracks, playing, events);
                Ok((PreviewSurface::NativeDialog(frame), Damage::Full))
            }
            EntryKind::WorldPanel(profile, view_fn) => {
                let Drawing {
                    view,
                    tracks: mut next_tracks,
                    next: playing,
                } = view_fn(Draw::Live(
                    self,
                    &engine.with_resources(index.layers(), index.native_fonts()),
                ))?;
                let mut events = Vec::new();
                next_tracks.collect_events(view.tree(), self.elapsed, |id, outcome| {
                    if let Some(action) = view.bindings().get(*id) {
                        events.push((action.clone(), outcome));
                    }
                });
                let mut frame = WorldPanelFrame::render(&engine, index, *profile, view)?;
                frame.cursor_palette = self.effective_cursor(self.appearance().as_ref()).palette;
                frame.bind_layout(index, &mut next_tracks, self.elapsed)?;
                self.commit_tracks(next_tracks, playing, events);
                Ok((PreviewSurface::WorldPanel(frame), Damage::Full))
            }
            EntryKind::NativeForm(builder, _) => {
                let form = builder(&self.state)?;
                form.validate()?;
                self.commit_tracks(Tracks::default(), None, Vec::new());
                Ok((PreviewSurface::NativeForm(form), Damage::Full))
            }
        }
    }

    fn input(&mut self, action: Self::Action, input: Input) -> Result<(), String> {
        let mut ctx = ActionContext::new(input, self.state.clone());
        (action.0)(&mut ctx)?;
        self.apply_context(ctx)
    }

    fn submit_form(&mut self, values: Option<FormValues>) -> Result<(), String> {
        let Some(WorkbenchEntry {
            kind: EntryKind::NativeForm(_, on_submit),
            ..
        }) = self.registry.entries.get(self.active)
        else {
            return Err("active entry is not a form".into());
        };
        let handler = Arc::clone(on_submit);
        let mut ctx = ActionContext::new(Input::form(values.clone()), self.state.clone());
        handler(&mut ctx, values)?;
        self.apply_context(ctx)
    }

    fn advance(&mut self, delta: Duration) {
        self.advance_background(delta);
        if self.closed {
            return;
        }
        self.tick_clock = self.tick_clock.saturating_add(delta);
        for ((interval, hook), (due, last)) in
            self.registry.tick_hooks.iter().zip(&mut self.tick_times)
        {
            if self.tick_clock >= *due {
                let remainder = self.tick_clock.as_nanos() % interval.as_nanos();
                let rem = Duration::new(
                    (remainder / 1_000_000_000) as u64,
                    (remainder % 1_000_000_000) as u32,
                );
                *due = self
                    .tick_clock
                    .saturating_sub(rem)
                    .saturating_add(*interval);
                hook(self.tick_clock.saturating_sub(*last));
                *last = self.tick_clock;
            }
        }
    }

    fn advance_background(&mut self, delta: Duration) {
        if self.closed {
            return;
        }
        self.elapsed = self.elapsed.saturating_add(delta);
        let origin = self.mount;
        let due = self
            .scheduled
            .lock()
            .map(|mut q| q.take_due(self.elapsed))
            .unwrap_or_default();
        for callback in due {
            if self.mount != origin {
                return;
            }
            let mut ctx = ActionContext::new(Input::Timer, self.state.clone());
            if let Err(error) = callback(&mut ctx).and_then(|()| self.apply_context(ctx)) {
                self.status = Some(error);
            }
        }
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
    }

    fn elapsed(&self) -> Duration {
        self.elapsed
    }

    fn meta(&self) -> PreviewMeta {
        if self.closed {
            return PreviewMeta {
                status: Some("Closed".into()),
                ..PreviewMeta::default()
            };
        }
        let motion_interval = self
            .motion
            .0
            .lock()
            .ok()
            .and_then(|state| state.next_motion);
        let tick_interval = self
            .tick_times
            .iter()
            .map(|(due, _)| due.saturating_sub(self.tick_clock))
            .chain(
                self.scheduled
                    .lock()
                    .ok()
                    .and_then(|q| q.next_due())
                    .map(|time| time.saturating_sub(self.elapsed)),
            )
            .min();
        let next_update = match (motion_interval, tick_interval) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let policy = self.motion_policy();
        PreviewMeta {
            status: self.status.clone(),
            next_update,
            frame_interval: self.frame_interval(policy),
            reduced_motion: policy == MotionPolicy::Reduced,
            ..PreviewMeta::default()
        }
    }

    fn on_reset(&mut self) {
        self.tick_clock = Duration::ZERO;
        for ((interval, _), times) in self.registry.tick_hooks.iter().zip(&mut self.tick_times) {
            *times = (*interval, Duration::ZERO);
        }
        for hook in &self.registry.reset_hooks {
            hook();
        }
        self.history.close();
        self.panels = Arc::default();
        self.state = self.initial.clone();
        self.status = None;
        self.remount(Some((0, Arc::default())));
    }
}

#[test]
fn business_hooks_ignore_visual_and_background_wakes() {
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = Arc::clone(&calls);
    let ms = Duration::from_millis;
    let mut app = Workbench::new("clock").on_tick(ms(120), move |dt| log.lock().unwrap().push(dt));
    let mut background = app.clone();
    for _ in 0..5 {
        app.advance(ms(50));
        background.sync_shared(&app);
        background.advance_background(ms(50));
    }
    assert_eq!(*calls.lock().unwrap(), [ms(150), ms(100)]);
    assert_eq!(app.meta().next_update, Some(ms(110)));
}

#[test]
fn world_scroll_and_animation_use_the_same_reduced_policy() {
    let mut app = Workbench::new("world").world_panel(
        "page",
        "Page",
        forma_model::Profile::new(120, 80),
        || Node::new("root"),
    );
    app.registry_mut().policies.insert(0, MotionPolicy::Reduced);
    assert!(app.meta().reduced_motion);
    app.set_reduced_motion(false);
    assert!(app.meta().reduced_motion);
    app.registry_mut().policies.insert(0, MotionPolicy::Tick);
    assert!(!app.meta().reduced_motion);
    app.set_reduced_motion(true);
    assert!(app.meta().reduced_motion);
}

#[test]
fn action_navigation_only_targets_pages_but_the_sidebar_can_inspect_any_entry() {
    let mut app = Workbench::new("navigation")
        .screen("home", "Home", || Node::new("home"), |_, _: &()| Ok(()))
        .hud("status", "Status", Default::default(), || {
            Node::new("status")
        })
        .world_panel("board", "Board", forma_model::Profile::new(120, 80), || {
            Node::new("board")
        });
    for (index, id) in [(1, "status"), (2, "board")] {
        let mut ctx = ActionContext::new(Input::Confirm, app.state.clone());
        ctx.open_page(id);
        assert!(
            app.apply_context(ctx)
                .unwrap_err()
                .contains("not a foreground page")
        );
        assert_eq!(app.active_entry(), 0);
        app.open(index).unwrap();
        for nav in [ActionContext::back, ActionContext::close_page] {
            let mut ctx = ActionContext::new(Input::Confirm, app.state.clone());
            nav(&mut ctx);
            assert!(app.apply_context(ctx).is_err());
            assert_eq!(app.active_entry(), index);
            assert!(!app.closed);
        }
        app.open(0).unwrap();
    }
}
