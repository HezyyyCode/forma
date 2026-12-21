//! The shared runtime owns numeric hit maps and display entities only.
//! Typed bindings are installed by the owning plugin for the same generation.
use super::*;
use forma_runtime::{ScrollScope, Session};

pub(super) struct Personal {
    pub frame: Arc<WorldPanelFrame<usize>>,
    pub display: Display,
    pub generation: u64,
    pub bound: bool,
    hint: Option<(usize, Box<WorldPanelFrame<usize>>)>,
    pressed: bool,
}
impl Personal {
    pub fn has_hint(&self) -> bool {
        self.hint.is_some()
    }
    fn replace(
        &mut self,
        next: Arc<WorldPanelFrame<usize>>,
        plane: Plane,
        preserve: Option<&crate::GlyphIndex>,
    ) -> Result<(), Error> {
        let previous = self.hint.as_ref().map_or(&*self.frame, |(_, frame)| frame);
        let hint = if let (Some(index), Some((target, _))) = (preserve, &self.hint)
            && let Some(old) = self.frame.target(*target)
            && let Some(current) = next
                .targets()
                .iter()
                .find(|hit| hit.area.key == old.area.key)
            && next.has_hover(current.id.0)
        {
            next.with_interaction_from(
                index,
                previous,
                crate::visual_time(),
                Some(current.id.0),
                self.pressed.then_some(current.id.0),
            )?
            .map(|frame| (current.id.0, Box::new(frame)))
        } else {
            None
        };
        self.display.update(
            previous,
            hint.as_ref().map_or(&*next, |(_, frame)| frame),
            plane,
        )?;
        if self.frame.interaction_bounds() != next.interaction_bounds() {
            self.display.reset_interactions();
        }
        self.pressed &= hint.is_some();
        self.hint = hint;
        self.frame = next;
        Ok(())
    }
}

/// A fresh visual sample can arrive between two wheel samples, including before
/// the first pixel has moved. Preserve both the displayed offset and destination.
pub(super) fn carry_scroll(
    next: &mut Arc<WorldPanelFrame<usize>>,
    previous: &WorldPanelFrame<usize>,
    index: &crate::GlyphIndex,
    policy: forma_render::motion::MotionPolicy,
) -> Result<(), Error> {
    if previous
        .scroll_regions()
        .any(|(_, r)| r.offset != r.initial && r.document.is_none() && !r.controlled)
    {
        Arc::make_mut(next).keep_scroll(index, previous)?;
    }
    if previous.scrolling() {
        Arc::make_mut(next).advance_scroll(
            index,
            previous,
            crate::visual_time(),
            policy == forma_render::motion::MotionPolicy::Reduced,
        )?;
    }
    Ok(())
}

impl Panel {
    pub(super) fn current(
        &self,
        user: Connection,
    ) -> (&Arc<WorldPanelFrame<usize>>, &Display, u64) {
        self.personal
            .get(&user)
            .map_or((&self.frame, &self.display, self.generation), |p| {
                (&p.frame, &p.display, p.generation)
            })
    }

    pub(super) fn personalize(&mut self, user: Connection) -> &mut Personal {
        self.personal.entry(user).or_insert_with(|| {
            if let Some(player) = self.viewers.get(&user).and_then(Weak::upgrade) {
                self.display.untrack(&player);
            }
            Personal {
                frame: Arc::clone(&self.frame),
                display: Display::default(),
                generation: self.generation,
                bound: false,
                hint: None,
                pressed: false,
            }
        })
    }

    // A bound frame can own a paused or running clip without any scroll regions.
    fn needs_private_frame(&self, user: Connection) -> bool {
        self.options.personal
            || self.personal.get(&user).is_some_and(|p| p.bound)
            || self
                .saved
                .get(&user)
                .is_some_and(|s| !s.viewports().is_empty())
    }

    pub(super) fn blur(&mut self, player: &Player, user: Connection) {
        if !self.needs_private_frame(user) {
            self.personal.remove(&user);
        }
        if let Some(p) = self.personal.get_mut(&user) {
            p.display.blur(player);
            if let Some((_, hint)) = &p.hint
                && p.display.update(hint, &p.frame, self.plane).is_ok()
            {
                p.hint = None;
            }
        } else {
            self.display.blur(player);
        }
    }

    pub(super) fn hint(
        &mut self,
        user: Connection,
        target: usize,
        pressed: bool,
        runtime: &Runtime,
    ) -> Result<(), Error> {
        if self
            .personal
            .get(&user)
            .filter(|p| p.pressed == pressed)
            .and_then(|p| p.hint.as_ref())
            .is_some_and(|(id, frame)| *id == target && frame.next_interaction_change().is_none())
        {
            return Ok(());
        }
        let active = self
            .personal
            .get(&user)
            .and_then(|p| p.hint.as_ref())
            .map_or_else(
                || self.current(user).0.as_ref(),
                |(_, frame)| frame.as_ref(),
            );
        let Some(hint) = active.with_interaction(
            &runtime.index,
            crate::visual_time(),
            Some(target),
            pressed.then_some(target),
        )?
        else {
            return Ok(());
        };
        let plane = self.plane;
        let p = self.personalize(user);
        let previous = p.hint.as_ref().map_or(&*p.frame, |(_, frame)| frame);
        p.display.update(previous, &hint, plane)?;
        p.hint = Some((target, Box::new(hint)));
        p.pressed = pressed;
        Ok(())
    }

    pub(super) fn pair(
        &mut self,
        player: &Arc<Player>,
        user: Connection,
        ids: &crate::transport::EntityIds,
        allow: bool,
    ) -> Result<(), Error> {
        let (display, frame) = if let Some(p) = self.personal.get_mut(&user) {
            (
                &mut p.display,
                p.hint.as_ref().map_or(&*p.frame, |(_, frame)| frame),
            )
        } else {
            (&mut self.display, &*self.frame)
        };
        display.track(
            player,
            allow && !frame.targets().is_empty(),
            ids,
            &self.options,
            self.plane,
            frame,
        )
    }

    fn install(
        &mut self,
        user: Connection,
        next: Arc<WorldPanelFrame<usize>>,
        bound: bool,
        preserve: Option<&crate::GlyphIndex>,
    ) -> Result<u64, Error> {
        let plane = self.plane;
        self.sequence += 1;
        let seq = self.sequence;
        let p = self.personalize(user);
        let keep = preserve.filter(|_| p.bound == bound && p.frame.same_input_map(&next));
        p.replace(next, plane, keep)?;
        if keep.is_none() {
            p.generation = seq;
        }
        p.bound = bound;
        Ok(p.generation)
    }

    pub(super) fn publish(
        &mut self,
        next: Arc<WorldPanelFrame<usize>>,
        rebind: bool,
        index: &crate::GlyphIndex,
    ) -> Result<(), Error> {
        self.display.update(&self.frame, &next, self.plane)?;
        if rebind || !self.frame.same_input_map(&next) {
            self.sequence += 1;
            self.generation = self.sequence;
            if rebind || self.frame.interaction_bounds() != next.interaction_bounds() {
                self.display.reset_interactions();
            }
        }
        self.frame = next;
        // A callback may have allocated only a session identity. It does not
        // need a private drawing once its transient hint expires.
        self.personal.retain(|user, frame| {
            frame.bound
                || self.options.personal
                || self
                    .saved
                    .get(user)
                    .is_some_and(|s| !s.viewports().is_empty())
        });
        for (user, p) in &mut self.personal {
            if p.bound {
                continue;
            }
            let mut next = Arc::clone(&self.frame);
            if let Some(session) = self.saved.get(user) {
                Arc::make_mut(&mut next).restore_scroll(index, session.viewports())?;
            }
            carry_scroll(&mut next, &p.frame, index, self.options.motion)?;
            let stable = !rebind && p.frame.same_input_map(&next);
            p.replace(next, self.plane, stable.then_some(index))?;
            if !stable {
                self.sequence += 1;
                p.generation = self.sequence;
            }
        }
        Ok(())
    }

    pub(super) fn restore(
        &mut self,
        user: Connection,
        index: &crate::GlyphIndex,
    ) -> Result<bool, Error> {
        let Some(session) = self.saved.get(&user).filter(|s| !s.viewports().is_empty()) else {
            return Ok(false);
        };
        let mut next = (*self.frame).clone();
        next.restore_scroll(index, session.viewports())?;
        self.install(user, Arc::new(next), false, None)?;
        Ok(true)
    }

    pub(super) fn advance_scroll(
        &mut self,
        user: Connection,
        index: &crate::GlyphIndex,
    ) -> Result<(), Error> {
        let shared = self.options.scope == ScrollScope::Shared;
        let frame = if shared {
            &self.frame
        } else {
            self.current(user).0
        };
        let now = crate::visual_time();
        let cadence = self.options.motion.next(true, None).unwrap_or_default();
        if !frame.declared_scroll_regions().iter().any(|r| {
            r.flight
                .as_ref()
                .is_some_and(|f| now.saturating_sub(f.sampled) >= cadence)
        }) {
            return Ok(());
        }
        let mut next = (**frame).clone();
        next.advance_scroll(
            index,
            frame,
            now,
            self.options.motion == forma_render::motion::MotionPolicy::Reduced,
        )?;
        let next = Arc::new(next);
        if shared {
            self.publish(next, false, index)?;
        } else {
            let bound = self.personal.get(&user).is_some_and(|p| p.bound);
            self.install(user, Arc::clone(&next), bound, Some(index))?;
            remember(Arc::make_mut(self.saved.entry(user).or_default()), &next);
        }
        Ok(())
    }

    pub(super) fn apply_wheel(
        &mut self,
        user: Connection,
        point: [i32; 2],
        delta: [i32; 2],
        index: &crate::GlyphIndex,
    ) -> Result<(), Error> {
        let update = self.current(user).0.scrolled_at(
            index,
            point,
            delta,
            (self.options.motion != forma_render::motion::MotionPolicy::Reduced)
                .then(crate::visual_time),
        )?;
        if let Some(frame) = update.frame {
            self.install_wheel(user, Arc::new(frame), false, index)?;
        }
        Ok(())
    }

    fn install_wheel(
        &mut self,
        user: Connection,
        frame: Arc<WorldPanelFrame<usize>>,
        managed: bool,
        index: &crate::GlyphIndex,
    ) -> Result<(), Error> {
        if self.options.scope == ScrollScope::Shared {
            return self.publish(frame, false, index);
        }
        let bound = self.personal.get(&user).is_some_and(|p| p.bound);
        self.install(user, Arc::clone(&frame), bound, None)?;
        if !managed {
            let session = Arc::make_mut(self.saved.entry(user).or_default());
            remember(session, &frame);
        }
        Ok(())
    }
}
fn remember(session: &mut Session, frame: &WorldPanelFrame<usize>) {
    for (_, r) in frame.scroll_regions() {
        session.remember_retained(r);
    }
}

fn published(
    session: &mut Arc<Session>,
    frame: &WorldPanelFrame<usize>,
    sample: forma_runtime::SessionSample,
) {
    if session.has_pending_requests()
        || !session.diagnostics().is_empty()
        || !session.viewports().is_empty()
        || !frame.declared_scroll_regions().is_empty()
    {
        Arc::make_mut(session).publish(sample, frame.declared_scroll_regions(), None);
    }
}

impl Panels {
    pub(crate) fn wheel_frame(
        &self,
        id: WorldPanelId,
        user: Connection,
        generation: u64,
    ) -> Result<(Arc<WorldPanelFrame<usize>>, bool), Error> {
        let slot = self.get(id)?;
        let panel = lock(&slot);
        let (frame, _, current) = panel.current(user);
        if !panel.viewers.contains_key(&user) || current != generation {
            return Err(Error::Expired);
        }
        Ok((
            Arc::clone(frame),
            panel.options.motion != forma_render::motion::MotionPolicy::Reduced,
        ))
    }

    pub(crate) fn commit_wheel(
        &self,
        id: WorldPanelId,
        user: Connection,
        previous: &Arc<WorldPanelFrame<usize>>,
        next: &Arc<WorldPanelFrame<usize>>,
        managed: bool,
        index: &crate::GlyphIndex,
    ) -> Result<(), Error> {
        let slot = self.get(id)?;
        let mut panel = lock(&slot);
        if !panel.viewers.contains_key(&user) || !Arc::ptr_eq(panel.current(user).0, previous) {
            return Err(Error::Expired);
        }
        panel.install_wheel(user, Arc::clone(next), managed, index)
    }

    pub fn published(
        &self,
        id: WorldPanelId,
        publication: &crate::declaration::Publication,
    ) -> Result<(), Error> {
        let slot = self.get(id)?;
        let mut session = lock(&publication.session);
        published(&mut session, &lock(&slot).frame, publication.sample);
        Ok(())
    }
    pub fn session(
        &self,
        id: WorldPanelId,
        user: Connection,
        shared: &mut Arc<Session>,
    ) -> Result<Option<Arc<Session>>, Error> {
        let slot = self.get(id)?;
        let mut panel = lock(&slot);
        if !panel.viewers.contains_key(&user) {
            return Err(Error::Expired);
        }
        if panel.options.scope == ScrollScope::PerViewer {
            if let Some(session) = panel.saved.get(&user) {
                return Ok(Some(Arc::clone(session)));
            }
            let mut session = Arc::<Session>::default();
            let sample = session.sample_requests();
            published(&mut session, panel.current(user).0, sample);
            panel.saved.insert(user, Arc::clone(&session));
            Ok(Some(session))
        } else {
            if panel.frame.scroll_regions().any(|(_, r)| {
                !r.controlled
                    && r.document.is_none()
                    && shared
                        .viewports()
                        .get(r.key.as_str())
                        .map_or([0, 0], |p| p.offset)
                        != r.extent(r.offset).offset
            }) {
                remember(Arc::make_mut(shared), &panel.frame);
            }
            Ok(None)
        }
    }
    pub fn viewer_locale(&self, id: WorldPanelId, user: Connection) -> Option<String> {
        let slot = self.get(id).ok()?;
        let player = lock(&slot).viewers.get(&user)?.upgrade()?;
        Some(player.config.load().locale.clone())
    }
    pub fn per_viewer(&self, id: WorldPanelId) -> bool {
        self.get(id)
            .is_ok_and(|slot| lock(&slot).options.scope == ScrollScope::PerViewer)
    }
    pub fn save(
        &self,
        id: WorldPanelId,
        user: Connection,
        expected: &Arc<Session>,
        session: Arc<Session>,
    ) -> Result<(), Error> {
        let slot = self.get(id)?;
        let mut panel = lock(&slot);
        if !panel.viewers.contains_key(&user) {
            return Err(Error::Expired);
        }
        let previous = panel.saved.get_mut(&user).ok_or(Error::Expired)?;
        // Retained wheel input may have moved the viewer while a callback ran.
        if !Arc::ptr_eq(previous, expected) {
            return Err(Error::Expired);
        }
        *previous = session;
        Ok(())
    }
    // Independent scroll state does not make a public panel locale-dependent.
    pub fn invalidate_locale(&self, id: WorldPanelId, user: Connection) -> bool {
        let Ok(slot) = self.get(id) else { return false };
        let mut panel = lock(&slot);
        if !panel.options.personal || !panel.viewers.contains_key(&user) {
            return false;
        }
        panel.personalize(user).bound = true;
        true
    }
    pub fn invalidate(&self, id: WorldPanelId, user: Connection) {
        if let Ok(slot) = self.get(id) {
            let mut panel = lock(&slot);
            if panel.viewers.contains_key(&user) {
                panel.personalize(user).bound = true;
            }
        }
    }
    /// Route a terminal sample only to viewers displaying the corresponding bindings.
    /// Normal input validation checks the generation and operator permissions on dispatch.
    pub fn animation_recipients(
        &self,
        id: WorldPanelId,
        only: Option<Connection>,
        mut emit: impl FnMut(&Weak<Player>, u64),
    ) {
        let Ok(slot) = self.get(id) else { return };
        let panel = lock(&slot);
        if let Some(user) = only {
            if let Some(player) = panel.viewers.get(&user)
                && let Some(personal) = panel.personal.get(&user).filter(|p| p.bound)
            {
                emit(player, personal.generation);
            }
        } else {
            for (&user, player) in &panel.viewers {
                if !panel.personal.get(&user).is_some_and(|p| p.bound) {
                    emit(player, panel.current(user).2);
                }
            }
        }
    }
    pub fn sessions(
        &self,
        id: WorldPanelId,
        only: Option<Connection>,
    ) -> Result<Vec<(Connection, Arc<Session>)>, Error> {
        let slot = self.get(id)?;
        let panel = lock(&slot);
        let active = |user: &Connection, session: &Arc<Session>| {
            (panel.viewers.contains_key(user)
                && (panel.needs_private_frame(*user) || session.has_pending_requests()))
            .then(|| (*user, Arc::clone(session)))
        };
        if let Some(user) = only {
            return Ok(panel
                .saved
                .get(&user)
                .and_then(|s| active(&user, s))
                .into_iter()
                .collect());
        }
        Ok(panel
            .saved
            .iter()
            .filter_map(|(u, s)| active(u, s))
            .collect())
    }
    pub fn deliver(
        &self,
        id: WorldPanelId,
        user: Connection,
        session: &Arc<Session>,
        frame: &Arc<WorldPanelFrame<usize>>,
        declaration: Option<(forma_runtime::SessionSample, bool)>,
        index: &crate::GlyphIndex,
    ) -> Result<(), Error> {
        let slot = self.get(id)?;
        let mut panel = lock(&slot);
        if !panel.viewers.contains_key(&user)
            || !panel
                .saved
                .get(&user)
                .is_some_and(|s| Arc::ptr_eq(s, session))
        {
            return Err(Error::Expired);
        }
        let mut next = Arc::clone(frame);
        carry_scroll(
            &mut next,
            panel.current(user).0,
            index,
            panel.options.motion,
        )?;
        let rebind = declaration.is_some_and(|(_, rebind)| rebind);
        panel.install(user, Arc::clone(&next), true, (!rebind).then_some(index))?;
        if let Some((sample, _)) = declaration {
            published(
                panel.saved.get_mut(&user).ok_or(Error::Expired)?,
                &next,
                sample,
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_model::{Node, Profile, ScrollAxis};
    use forma_render::{Atlas, Engine};

    fn panel(scope: ScrollScope) -> (Panel, Atlas) {
        let options = Options {
            opacity: 255,
            interpolation: 0,
            personal: false,
            world: Weak::new(),
            position: Point::new(0., 0., 0.),
            width: 4.,
            yaw: 0.,
            pitch: 0.,
            distance: 12.,
            reach: None,
            facing: Facing::Fixed,
            audience: Audience::All,
            operators: Audience::All,
            interactive: true,
            scope,
            motion: forma_render::motion::MotionPolicy::Economy,
            cursor_palette: Default::default(),
            shown: true,
        };
        let mut atlas = Atlas::default();
        let profile = Profile::new(180, 100);
        let frame = WorldPanelFrame::compile(
            &Engine::default(),
            &mut atlas,
            profile,
            Node::stack("rows")
                .size(120, 60)
                .scrollable(ScrollAxis::Vertical)
                .child(Node::new("body").size(120, 220).on_click(1)),
        )
        .unwrap();
        atlas.seal();
        (
            Panel {
                movement: None,
                plane: Plane::new(&options, profile).unwrap(),
                options,
                frame: Arc::new(frame),
                sequence: 1,
                generation: 1,
                personal: HashMap::new(),
                saved: HashMap::new(),
                display: Display::default(),
                viewers: HashMap::new(),
                owner: Weak::new(),
                id: WorldPanelId(3),
            },
            atlas,
        )
    }
    fn offset(p: &Panel, user: Connection) -> i32 {
        p.current(user).0.scroll_regions().next().unwrap().1.offset[1]
    }

    #[test]
    fn shared_updates_are_broadcast_and_independent_views_detach_only_on_write() {
        let a = Connection {
            player: Uuid::nil(),
            id: 1,
        };
        let b = Connection {
            player: Uuid::nil(),
            id: 2,
        };
        for scope in [ScrollScope::Shared, ScrollScope::PerViewer] {
            let (mut p, atlas) = panel(scope);
            assert!(Arc::ptr_eq(p.current(a).0, p.current(b).0));
            p.apply_wheel(a, [4, 4], [0, 24], atlas.index()).unwrap();
            assert_eq!(offset(&p, a), 24);
            if scope == ScrollScope::Shared {
                assert_eq!(offset(&p, b), 24);
                assert!(p.saved.is_empty() && p.personal.is_empty());
                assert!(Arc::ptr_eq(p.current(a).0, p.current(b).0));
            } else {
                assert_eq!(offset(&p, b), 0);
                assert_ne!(p.current(a).2, p.current(b).2);
                p.detach(a);
                assert!(p.personal.is_empty());
                assert!(!p.restore(b, atlas.index()).unwrap());
                assert!(p.restore(a, atlas.index()).unwrap());
                assert_eq!(offset(&p, a), 24);
                p.options.audience = Audience::Only(Arc::default());
                p.detach(a);
                assert!(p.saved.is_empty() && p.personal.is_empty());
            }
        }
    }
    #[test]
    fn a_session_identity_does_not_pin_a_private_display_or_overwrite_more_recent_input() {
        let (mut panel, atlas) = panel(ScrollScope::PerViewer);
        let user = Connection {
            player: Uuid::nil(),
            id: 7,
        };
        let id = panel.id;
        panel.viewers.insert(user, Weak::new());
        let region = Region::new(Uuid::nil(), panel.plane, 20.);
        let panels = Panels::default();
        lock(&panels.0).insert(id, panel, region);
        let previous = panels
            .session(id, user, &mut Arc::default())
            .unwrap()
            .unwrap();
        let slot = panels.get(id).unwrap();
        {
            let mut p = lock(&slot);
            p.personalize(user);
            let frame = Arc::clone(&p.frame);
            p.publish(frame, false, atlas.index()).unwrap();
            assert!(p.personal.is_empty());
            p.apply_wheel(user, [4, 4], [0, 24], atlas.index()).unwrap();
        }
        assert!(panels.save(id, user, &previous, Arc::default()).is_err());
        assert_eq!(lock(&slot).saved[&user].viewports()["rows"].offset, [0, 24]);
    }

    #[test]
    fn world_redraw_keeps_wheel_destination_before_the_first_sample() {
        use forma_model::{Motion, ScrollBehavior};
        use forma_render::motion::MotionPolicy;
        let mut atlas = Atlas::default();
        let mut compile = |behavior| {
            Arc::new(
                WorldPanelFrame::compile(
                    &Engine::default(),
                    &mut atlas,
                    Profile::new(180, 100),
                    Node::stack("rows")
                        .size(120, 60)
                        .scrollable(ScrollAxis::Vertical)
                        .scroll_behavior(behavior)
                        .child(Node::new("body").size(120, 220).on_click(1usize)),
                )
                .unwrap(),
            )
        };
        let base = compile(ScrollBehavior::Smooth(Motion::new().duration_ms(5000)));
        let mut local = compile(ScrollBehavior::Immediate);
        atlas.seal();
        let moving = base
            .scrolled_at(atlas.index(), [5, 5], [0, 24], Some(crate::visual_time()))
            .unwrap()
            .frame
            .unwrap();
        let mut redraw = Arc::clone(&base);
        carry_scroll(&mut redraw, &moving, atlas.index(), MotionPolicy::Tick).unwrap();
        assert!(redraw.scrolling());
        assert_eq!(redraw.declared_scroll_regions()[0].destination(), [0, 24]);
        // A viewer preference can settle the declaration without changing panel cadence.
        carry_scroll(&mut local, &redraw, atlas.index(), MotionPolicy::Tick).unwrap();
        assert!(!local.scrolling());
        assert_eq!(local.declared_scroll_regions()[0].offset, [0, 24]);
        let mut still = Arc::clone(&base);
        carry_scroll(&mut still, &redraw, atlas.index(), MotionPolicy::Reduced).unwrap();
        assert!(!still.scrolling());
        assert_eq!(still.declared_scroll_regions()[0].offset, [0, 24]);
        assert!(!base.scrolling());
    }

    #[test]
    fn animation_recipients_follow_published_bindings_even_without_scroll_state() {
        let (mut panel, atlas) = panel(ScrollScope::PerViewer);
        let shared = Connection {
            player: Uuid::nil(),
            id: 1,
        };
        let private = Connection { id: 2, ..shared };
        panel.viewers.insert(shared, Weak::new());
        panel.viewers.insert(private, Weak::new());
        panel.saved.insert(private, Arc::default());
        let id = panel.id;
        let frame = Arc::clone(&panel.frame);
        let generation = panel
            .install(private, Arc::clone(&frame), true, None)
            .unwrap();
        panel.publish(frame, false, atlas.index()).unwrap();
        let shared_generation = panel.generation;
        let region = Region::new(Uuid::nil(), panel.plane, 20.);
        let panels = Panels::default();
        lock(&panels.0).insert(id, panel, region);
        assert_eq!(panels.sessions(id, None).unwrap().len(), 1);
        let recipients = |only| {
            let mut result = Vec::new();
            panels.animation_recipients(id, only, |_, rev| result.push(rev));
            result
        };
        assert_eq!(recipients(None), [shared_generation]);
        assert_eq!(recipients(Some(private)), [generation]);
        assert!(recipients(Some(shared)).is_empty());
        lock(&panels.get(id).unwrap()).detach(private);
        assert!(recipients(Some(private)).is_empty());
        assert!(panels.sessions(id, None).unwrap().is_empty());
    }

    #[test]
    fn locale_changes_only_rebind_personal_panels() {
        let (mut panel, _) = panel(ScrollScope::PerViewer);
        let user = Connection {
            player: Uuid::nil(),
            id: 3,
        };
        panel.viewers.insert(user, Weak::new());
        let id = panel.id;
        let region = Region::new(Uuid::nil(), panel.plane, 20.);
        let panels = Panels::default();
        lock(&panels.0).insert(id, panel, region);
        let slot = panels.get(id).unwrap();
        assert!(!panels.invalidate_locale(id, user));
        assert!(lock(&slot).personal.is_empty());
        let _session = panels.session(id, user, &mut Arc::default()).unwrap();
        assert!(!panels.invalidate_locale(id, user));
        assert!(lock(&slot).personal.is_empty());
        lock(&slot).options.personal = true;
        assert!(panels.invalidate_locale(id, user));
        assert!(lock(&slot).personal[&user].bound);
    }

    #[test]
    fn visual_panel_ticks_leave_requests_for_the_pending_declaration() {
        let (mut panel, atlas) = panel(ScrollScope::PerViewer);
        let user = Connection {
            player: Uuid::nil(),
            id: 6,
        };
        let id = panel.id;
        panel.viewers.insert(user, Weak::new());
        let frame = Arc::clone(&panel.frame);
        let mut session = Session::default();
        session.scroll_by(forma_model::NodeId::new("rows"), [0, 20]);
        let session = Arc::new(session);
        panel.saved.insert(user, Arc::clone(&session));
        let region = Region::new(Uuid::nil(), panel.plane, 20.);
        let panels = Panels::default();
        lock(&panels.0).insert(id, panel, region);
        panels
            .deliver(id, user, &session, &frame, None, atlas.index())
            .unwrap();
        let slot = panels.get(id).unwrap();
        assert!(lock(&slot).saved[&user].has_pending_requests());
        panels
            .deliver(
                id,
                user,
                &session,
                &frame,
                Some((session.sample_requests(), false)),
                atlas.index(),
            )
            .unwrap();
        assert!(!lock(&slot).saved[&user].has_pending_requests());
    }

    #[test]
    fn a_departed_viewer_releases_private_bindings_and_cannot_publish_a_stale_read() {
        let (mut panel, atlas) = panel(ScrollScope::PerViewer);
        let user = Connection {
            player: Uuid::nil(),
            id: 5,
        };
        let id = panel.id;
        let inbox = Arc::new(crate::schedule::Inbox::default());
        panel.owner = Arc::downgrade(&inbox);
        panel.viewers.insert(user, Weak::new());
        panel
            .apply_wheel(user, [5, 5], [0, 24], atlas.index())
            .unwrap();
        let frame = Arc::clone(panel.current(user).0);
        let region = Region::new(Uuid::nil(), panel.plane, 20.);
        let panels = Panels::default();
        lock(&panels.0).insert(id, panel, region);
        let session = panels.sessions(id, Some(user)).unwrap().pop().unwrap().1;
        panels
            .deliver(
                id,
                user,
                &session,
                &frame,
                Some((session.sample_requests(), true)),
                atlas.index(),
            )
            .unwrap();
        lock(&panels.get(id).unwrap()).detach(user);
        assert!(
            panels
                .deliver(
                    id,
                    user,
                    &session,
                    &frame,
                    Some((session.sample_requests(), true)),
                    atlas.index()
                )
                .is_err()
        );
        let mut released = false;
        inbox.dispatch_events(|e| {
            released = matches!(e,crate::schedule::Event::Detached(key,who) if key==id && who==user)
        });
        assert!(released);
        panels.forget(user);
        assert!(lock(&panels.get(id).unwrap()).saved.is_empty());
    }
}
