//! Deliver queued input and due work on the plugin tick.
use super::{Client, EventContext, Mount, Phase};
use crate::{
    Error, Interaction, Key, lock, report,
    resources::idle_screen,
    schedule::{Event, Task},
};
use pumpkin::{
    plugin::{
        BoxFuture, Context, EventPriority, EventRoHandler, events::server::ServerTickEndEvent,
    },
    server::Server,
};
use std::{
    sync::{Arc, Weak, atomic::Ordering},
    time::Instant,
};

pub(super) fn register(context: &Arc<Context>, client: &Arc<Client>) {
    context
        .register_event_nonblocking::<pumpkin::plugin::events::player::PlayerLocaleChangeEvent, _>(
            Arc::new(Driver(Arc::downgrade(client))),
            EventPriority::Normal,
        );
    context.register_event_nonblocking::<ServerTickEndEvent, _>(
        Arc::new(Driver(Arc::downgrade(client))),
        EventPriority::Normal,
    );
}

impl Client {
    fn activate(self: &Arc<Self>, input: &Interaction) -> Result<(), Error> {
        let rt = self.runtime()?;
        let player = input
            .player
            .upgrade()
            .filter(|p| !p.client.closed())
            .ok_or(Error::Expired)?;
        let slot = self.get(input.key)?;
        let (actions, elapsed) = {
            let m = lock(&slot);
            if m.failed || !m.active(rt) {
                return Err(Error::Expired);
            }
            let (current, personal) = match input.key {
                Key::Page(id) => (rt.revision(&player, id)?.interaction, false),
                Key::WorldPanel(id) => {
                    let user = crate::Connection::of(&player)?;
                    if !rt.packs.ready(user)
                        || !player.has_client_loaded()
                        || rt.pages.with_frame(user, |_| Ok(())).is_ok()
                    {
                        return Err(Error::Expired);
                    }
                    rt.panels.generation(id, &player).ok_or(Error::Expired)?
                }
                Key::Hud(_) => return Err(Error::Expired),
            };
            if input.generation != current {
                return Err(Error::Expired);
            }
            (
                if personal {
                    m.personal.get(&crate::Connection::of(&player)?).cloned()
                } else {
                    m.actions.clone()
                },
                m.phase.started().ok_or(Error::Expired)?.elapsed(),
            )
        };
        match &input.event {
            crate::InteractionEvent::Action {
                input: event,
                action,
            } => {
                let ctx = EventContext {
                    client: self,
                    elapsed,
                    player: &player,
                    key: input.key,
                    input: event,
                };
                actions.ok_or(Error::Expired)?.invoke(&ctx, *action)
            }
            crate::InteractionEvent::Wheel { point, deltas, .. } => {
                let wheel = super::WheelUpdate::prepare(rt, &player, input, *point, deltas)?;
                let Some(&(_, movement)) = wheel.actions.first() else {
                    return wheel.publish(rt, &player, input.key, false);
                };
                let movement = forma_model::Input::Scroll(movement);
                let ctx = EventContext {
                    client: self,
                    elapsed,
                    player: &player,
                    key: input.key,
                    input: &movement,
                };
                actions.ok_or(Error::Expired)?.scroll(&ctx, &wheel)
            }
        }
    }
    fn event(self: &Arc<Self>, event: Event) -> Result<(), Error> {
        let user = match event {
            Event::Detached(id, user) => {
                if let Ok(slot) = self.get(Key::WorldPanel(id)) {
                    let mut mount = lock(&slot);
                    mount.personal.remove(&user);
                    mount.viewer_tracks.remove(&user);
                }
                return Ok(());
            }
            Event::Removed(key) => {
                self.forget(key);
                return Ok(());
            }
            Event::Input(input) => return self.activate(&input),
            Event::Left(user) | Event::Ready(user) | Event::Failed(user) => user,
        };
        let mut result = Ok(());
        for (key, slot) in self.for_player(user) {
            let mount = lock(&slot);
            if matches!(event, Event::Ready(_)) {
                let Phase::Pending { origin, .. } = mount.phase else {
                    continue;
                };
                let current = match key {
                    Key::Page(id) => {
                        self.runtime()?.clear_pending(user, id)
                            && origin.is_some()
                            && mount
                                .player
                                .upgrade()
                                .is_some_and(|p| origin == idle_screen(&p))
                    }
                    _ => true,
                };
                if current {
                    let loaded = Mount::read(&slot, mount).and_then(|(mount, doc)| {
                        Mount::start(&slot, mount, self, doc, None).map(drop)
                    });
                    if loaded.is_ok() {
                        continue;
                    }
                    result = result.and(loaded);
                } else {
                    drop(mount);
                }
            } else {
                drop(mount);
            }
            let close = self.close(key);
            result = result.and(close);
        }
        if matches!(event, Event::Left(_)) {
            self.locales.forget(user);
        }
        if matches!(event, Event::Left(_))
            && let Some(on_leave) = self.leave.get()
        {
            on_leave(user);
        }
        result
    }
    pub(super) fn panel_animation_events(
        &self,
        id: crate::WorldPanelId,
        only: Option<crate::Connection>,
        tracks: &mut forma_render::motion::Tracks,
        view: &crate::declaration::Declaration,
        elapsed: std::time::Duration,
    ) {
        tracks.collect_events(view, elapsed, |slot, outcome| {
            let Some(&action) = view.indexed.bindings().get(*slot) else {
                return;
            };
            let Ok(rt) = self.runtime() else { return };
            rt.panels
                .animation_recipients(id, only, |player, generation| {
                    self.inbox.push(Event::Input(Interaction {
                        key: Key::WorldPanel(id),
                        player: Weak::clone(player),
                        generation,
                        event: crate::InteractionEvent::Action {
                            action,
                            input: forma_model::Input::Animation(outcome),
                        },
                    }));
                });
        });
    }
    fn refresh_viewers(
        &self,
        key: Key,
        only: Option<crate::Connection>,
        visual: bool,
    ) -> Result<(), Error> {
        let Key::WorldPanel(id) = key else {
            return Ok(());
        };
        let slot = self.get(key)?;
        let (read, profile, palette, version, started, policy, interactive) = {
            let mount = lock(&slot);
            let super::spec::Surface::WorldPanel {
                viewer: Some(read),
                profile,
                options,
                ..
            } = &mount.surface
            else {
                return Ok(());
            };
            (
                Arc::clone(read),
                *profile,
                options.cursor_palette,
                mount.version,
                mount.phase.started(),
                mount.motion_policy(),
                options.interactive,
            )
        };
        let rt = self.runtime()?;
        for (user, session) in rt.panels.sessions(id, only)? {
            if !visual {
                lock(&self.pending_viewers).remove(&(id, user));
            }
            let result = (|| -> Result<(), Error> {
                let cached = lock(&slot).viewer_tracks.get(&user).cloned();
                let sample = (!visual).then(|| session.sample_requests());
                let doc = if visual {
                    let Some(state) = &cached else { return Ok(()) };
                    let Some(due) = state.due else { return Ok(()) };
                    if due > Instant::now() {
                        self.inbox.schedule(key, Task::Animation, due);
                        return Ok(());
                    }
                    super::spec::Document {
                        post_effects: Default::default(),
                        publication: None,
                        view: Arc::clone(&state.view),
                        actions: lock(&slot).personal.get(&user).cloned(),
                    }
                } else {
                    self.locales
                        .ensure(user, || rt.panels.viewer_locale(id, user));
                    let doc = read(user, &session)?;
                    if !interactive {
                        forma_model::Capabilities::READ_ONLY_WORLD_PANEL
                            .validate(doc.view.indexed.tree())?;
                    }
                    doc
                };
                let now = Instant::now();
                let elapsed = now.saturating_duration_since(self.start);
                let image_time = started.map_or(std::time::Duration::ZERO, |t| {
                    now.saturating_duration_since(t)
                });
                let palette = doc.view.presentation.map_or(palette, |p| p.cursor.palette);
                let reduced = policy == forma_render::motion::MotionPolicy::Reduced
                    || doc.view.presentation.is_some_and(|p| p.motion.reduced);
                let scope = if !visual && (doc.view.transitions || doc.view.has_images()) {
                    super::prepare::motion_layout(
                        &doc.view,
                        profile,
                        &rt.index,
                        &self.package.layouts,
                    )?
                } else {
                    Default::default()
                };
                let plan = if visual {
                    Arc::clone(&cached.as_ref().ok_or(Error::Expired)?.plan)
                } else {
                    Arc::new(forma_render::motion::MotionPlan::new(&doc.view, &scope))
                };
                let mut tracks = if visual {
                    cached.and_then(|entry| entry.tracks)
                } else if doc.view.transitions
                    || cached
                        .as_ref()
                        .and_then(|s| s.tracks.as_ref())
                        .is_some_and(|t| t.has_exits())
                {
                    let old = cached.and_then(|entry| entry.tracks).unwrap_or_default();
                    Some(Arc::new(
                        old.retarget_in(&doc.view, elapsed, reduced, &scope)?,
                    ))
                } else {
                    None
                };

                let view = doc.view.sample_frame(
                    tracks.as_deref(),
                    elapsed,
                    if reduced {
                        std::time::Duration::ZERO
                    } else {
                        image_time
                    },
                )?;
                let next = self.frames.find(
                    super::prepare::Config::WorldPanel {
                        profile,
                        palette,
                        reduced,
                    },
                    view,
                );
                let super::prepare::Frame::WorldPanel(frame) =
                    next.finish(&rt.index, &self.package.layouts, None)?
                else {
                    return Err(Error::Expired);
                };
                let mut frame = Arc::clone(frame);
                if !visual && let Some(t) = tracks.as_mut().filter(|t| t.needs_layout()) {
                    Arc::make_mut(&mut frame).bind_layout(&rt.index, Arc::make_mut(t), elapsed)?;
                }
                let change = tracks.as_ref().and_then(|t| t.next_change(elapsed));
                let mut mount = lock(&slot);
                if mount.version != version || matches!(mount.phase, Phase::Closed) {
                    return Err(Error::Expired);
                }
                let actions = doc.actions.ok_or(Error::Expired)?;
                let rebind = !visual
                    && mount
                        .personal
                        .get(&user)
                        .is_none_or(|old| !old.same(actions.as_ref()));
                rt.panels.deliver(
                    id,
                    user,
                    &session,
                    &frame,
                    sample.map(|s| (s, rebind)),
                    &rt.index,
                )?;
                // Drop the old cache reference after publication, before mutating the
                // sampled clock. A normal visual tick can now reuse the allocation.
                if let Some(previous) = mount.viewer_tracks.get_mut(&user) {
                    previous.tracks = None;
                }
                if let Some(state) = &mut tracks {
                    let tracks = Arc::make_mut(state);
                    self.panel_animation_events(id, Some(user), tracks, &doc.view, elapsed);
                    tracks.settle(elapsed);
                }
                let due = if reduced {
                    change
                } else {
                    policy.next(
                        false,
                        change.into_iter().chain(plan.next_image(image_time)).min(),
                    )
                }
                .map(|delay| now + delay);
                if due.is_some() || tracks.is_some() {
                    mount.viewer_tracks.insert(
                        user,
                        super::mount::ViewerMotion {
                            plan,
                            view: doc.view,
                            tracks,
                            due,
                        },
                    );
                } else {
                    mount.viewer_tracks.remove(&user);
                }
                if let Some(due) = due {
                    self.inbox.schedule(key, Task::Animation, due);
                }
                mount.personal.insert(user, actions);
                Ok(())
            })();
            if let Err(error) = result
                && !matches!(error, Error::Expired)
            {
                lock(&slot).viewer_tracks.remove(&user);
                if !visual {
                    lock(&slot).personal.remove(&user);
                    rt.panels.invalidate(id, user);
                }
                report(&self.context, "world viewport", &error);
            }
        }
        Ok(())
    }
    fn task(self: &Arc<Self>, key: Key, task: Task, now: Instant) -> Result<(), Error> {
        let result = self.run_task(key, task, now);
        if task != Task::Wake
            && let Err(error) = &result
            && !matches!(error, Error::Expired)
            && let Ok(slot) = self.get(key)
        {
            lock(&slot).failed = true;
        }
        result
    }
    fn run_task(self: &Arc<Self>, key: Key, task: Task, now: Instant) -> Result<(), Error> {
        let slot = self.get(key)?;
        let mut mount = lock(&slot);
        // Visibility gates drawing. A hidden hud can still have a live
        // domain clock, e.g. playback that ends while a menu is in front.
        let hud_wake = task == Task::Wake && matches!(key, Key::Hud(_));
        if !hud_wake && !mount.active(self.runtime()?) {
            mount.suspend();
            return Ok(());
        }
        if task == Task::Wake {
            let Some(wake) = mount.phase.take_due(now) else {
                return Ok(());
            };
            let player = mount.player.upgrade();
            let elapsed = mount.phase.started().ok_or(Error::Expired)?.elapsed();
            drop(mount);
            if let Some(player) = player.filter(|p| !p.client.closed()) {
                match key {
                    Key::Page(id) => {
                        self.runtime()?.revision(&player, id)?;
                    }
                    Key::Hud(_) => {
                        self.runtime()?.route(key)?;
                    }
                    Key::WorldPanel(_) => return Err(Error::Expired),
                }
                wake(&EventContext {
                    client: self,
                    elapsed,
                    player: &player,
                    key,
                    input: &forma_model::Input::Timer,
                })?;
            }
            return Ok(());
        }
        if let Some(last) = mount.last
            && now < last + mount.interval()
        {
            self.inbox.schedule(key, task, last + mount.interval());
            return Ok(());
        }
        if task != Task::Render {
            if mount.failed {
                return Ok(());
            }
            drop(Mount::render(&slot, mount, self, None, now, None)?);
            return self.refresh_viewers(key, None, true);
        }
        let (mut mount, doc) = Mount::read(&slot, mount)?;
        if !mount.active(self.runtime()?) {
            mount.suspend();
            return Ok(());
        }
        drop(Mount::render(&slot, mount, self, doc, now, None)?);
        self.refresh_viewers(key, None, false)
    }
}

struct Driver(Weak<Client>);
impl EventRoHandler<ServerTickEndEvent> for Driver {
    fn handle<'a>(&'a self, _: &'a Arc<Server>, _: &'a ServerTickEndEvent) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let Some(client) = self.0.upgrade() else {
                return;
            };
            if client.stopped.load(Ordering::Acquire) {
                return;
            }
            if client.runtime.get().is_none()
                && let Err(error) = client.connect().await
            {
                client.stopped.store(true, Ordering::Release);
                report(&client.context, "host", &error);
                return;
            }
            client.inbox.dispatch_events(|event| {
                if let Err(error) = client.event(event) {
                    report(&client.context, "event", &error);
                }
            });
            let now = Instant::now();
            client.inbox.dispatch_due(now, |tasks| {
                for &(key, task) in tasks {
                    if let Err(error) = client.task(key, task, now) {
                        report(&client.context, "update", &error);
                    }
                }
            });
            let pending = std::mem::take(&mut *lock(&client.pending_viewers));
            for (id, user) in pending {
                if let Err(error) = client.refresh_viewers(Key::WorldPanel(id), Some(user), false) {
                    report(&client.context, "world viewport", &error);
                }
            }
        })
    }
}

impl EventRoHandler<pumpkin::plugin::events::player::PlayerLocaleChangeEvent> for Driver {
    fn handle<'a>(
        &'a self,
        _: &'a Arc<Server>,
        event: &'a pumpkin::plugin::events::player::PlayerLocaleChangeEvent,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if let Some(client) = self.0.upgrade() {
                client.language_changed(&event.player)
            }
        })
    }
}
