//! Route input against the published interaction map.

use super::{Change, PreviewSession};
use crate::{PreviewApp, PreviewState, PreviewSurface, snapshot};
use forma_model::{FormValues, Input, MouseButton, Shortcut};
use forma_runtime::input::{self, KeyRoute};

impl<A: PreviewApp> PreviewSession<A> {
    fn accepts_input(&self, generation: u32) -> bool {
        self.publication == super::Publication::Ready
            && self.pending.is_none()
            && u64::from(generation) == self.revision.interaction
    }

    /// Confirm a primary action by its published generation and target index.
    ///
    /// # Errors
    ///
    /// Rejects stale generations, unavailable actions and rejected application input.
    pub fn dispatch(&mut self, generation: u32, index: usize) -> Result<(), String> {
        if !self.accepts_input(generation) {
            return Err("stale frame".into());
        }
        if matches!(self.active.surface(),Some(PreviewSurface::NativeDialog(frame)) if frame.exit().is_some_and(|exit|exit.0==index))
        {
            return self.update(Change::Remount, |local, ctx| local.exit_native_dialog(ctx));
        }
        let action = self
            .active
            .surface()
            .and_then(|surface| surface.action_for(index, MouseButton::Primary))
            .ok_or("invalid action")?;
        let action = action.clone();
        self.stage_input(action, Input::Confirm, Change::Activate(index))
    }

    /// Dispatch a primary pointer event with its keyboard modifier.
    ///
    /// # Errors
    ///
    /// Rejects stale frames, misses, and actions rejected by the application.
    pub fn press(
        &mut self,
        generation: u32,
        index: usize,
        [left, top]: [i32; 2],
        shift: bool,
    ) -> Result<(), String> {
        if !self.accepts_input(generation) {
            return Err("stale frame".into());
        }
        let scene = self.active.surface().ok_or("outside target")?;
        if let PreviewSurface::NativeDialog(frame) = scene {
            if !frame.hotspots().iter().any(|hit| {
                hit.target.0 == index
                    && hit
                        .bounds
                        .contains(f64::from(left) + 0.5, f64::from(top) + 0.5)
            }) {
                return Err("outside target".into());
            }
            return self.dispatch(generation, index);
        }
        let hit = scene
            .pick_pixel(left, top, MouseButton::Primary)
            .filter(|hit| hit.target.id.0 == index)
            .ok_or("outside target")?;
        let input = input::press(&hit, MouseButton::Primary, forma_model::Modifiers { shift });
        self.stage_input(hit.action.clone(), input, Change::Activate(index))
    }

    /// Deliver a sampled gesture. Continuations refer to the capture generation.
    ///
    /// # Errors
    /// Rejects stale starts, wrong captures and removed controls.
    pub fn drag(
        &mut self,
        generation: u32,
        index: usize,
        start: [i32; 2],
        end: [i32; 2],
        phase: forma_model::DragPhase,
    ) -> Result<(), String> {
        use forma_model::DragPhase;
        if self.pending.is_some() || self.publication != super::Publication::Ready {
            return Err("inactive frame".into());
        }
        if phase == DragPhase::Start {
            let Some(PreviewSurface::Screen(frame)) = self.active.surface() else {
                return Err("drag requires a screen".into());
            };
            if !self.accepts_input(generation) || self.capture.is_some() {
                return Err("stale drag".into());
            }
            let drag =
                input::DragCapture::begin(frame, index, start).ok_or("invalid drag origin")?;
            let (action, event) = drag
                .event(frame, start, phase)
                .ok_or("missing drag binding")?;
            self.stage_input(action.clone(), event, Change::Refresh)?;
            self.capture = Some(super::Capture {
                generation,
                index,
                drag,
                start,
            });
            return Ok(());
        }
        if !self.captured_drag(generation, index, start) {
            return Err("stale drag".into());
        }
        self.continue_drag(end, phase)
    }

    // Host interruptions use the same transaction as a browser Cancel, even
    // when a failed publication has temporarily blocked external input.
    pub(super) fn cancel_drag(&mut self) -> Result<(), String> {
        if let Some(capture) = &self.capture
            && self
                .active
                .frame
                .as_ref()
                .is_some_and(|frame| frame.window == self.window())
        {
            self.continue_drag(capture.start, forma_model::DragPhase::Cancel)?;
        }
        Ok(())
    }

    fn continue_drag(
        &mut self,
        end: [i32; 2],
        phase: forma_model::DragPhase,
    ) -> Result<(), String> {
        use forma_model::DragPhase;
        let Some(PreviewSurface::Screen(frame)) = self.active.surface() else {
            return Err("drag requires a screen".into());
        };
        let capture = self.capture.as_ref().ok_or("stale drag")?;
        let (action, event) = capture
            .drag
            .event(frame, end, phase)
            .ok_or("missing drag control")?;
        self.stage_input(action.clone(), event, Change::Refresh)?;
        if matches!(phase, DragPhase::End | DragPhase::Cancel) {
            self.capture = None;
        }
        Ok(())
    }

    /// Update hover feedback on a screen. Pass `None` when the pointer leaves.
    ///
    /// # Errors
    ///
    /// Reports tooltip rendering or snapshot encoding failures.
    pub fn hover(
        &mut self,
        generation: u32,
        point: Option<[i32; 2]>,
    ) -> Result<Option<String>, String> {
        if !self.accepts_input(generation) {
            return Ok(None);
        }
        self.update_screen(None, self.focus, point)
    }

    /// Set transient activation paint. This never dispatches an action.
    ///
    /// # Errors
    /// Reports paint or snapshot errors. An invalid or stale input is ignored.
    pub fn set_pressed(
        &mut self,
        generation: u32,
        pressed: Option<usize>,
    ) -> Result<Option<String>, String> {
        if !self.accepts_input(generation) || self.pressed == pressed {
            return Ok(None);
        }
        let valid = |hit: &forma_scene::Hit| hit.is_actionable();
        match self.active.surface() {
            Some(PreviewSurface::Screen(frame)) => {
                if pressed.is_some_and(|id| !frame.target(id).is_some_and(valid)) {
                    return Ok(None);
                }
                let old = std::mem::replace(&mut self.pressed, pressed);
                let result = self.update_screen(None, self.focus, self.active.pointer);
                if result.is_err() {
                    self.pressed = old
                }
                result
            }
            Some(PreviewSurface::WorldPanel(frame)) => {
                if pressed.is_some_and(|id| !frame.target(id).is_some_and(valid)) {
                    return Ok(None);
                }
                let hover = self.world_hover.and_then(crate::WorldHover::control);
                let Some(next) = frame
                    .with_interaction(self.bundle.index(), self.visual_time, hover, pressed)
                    .map_err(|e| e.to_string())?
                else {
                    return Ok(None);
                };
                self.publish_world(next, self.world_hover, pressed, false)
                    .map(Some)
            }
            _ => Ok(None),
        }
    }

    /// Scroll a screen or world panel in logical pixels. Returns no update at a boundary.
    ///
    /// # Errors
    ///
    /// Reports failed bindings, rendering errors or snapshot encoding failures.
    pub fn scroll(
        &mut self,
        generation: u32,
        point: [i32; 2],
        scroll: [i32; 2],
    ) -> Result<Option<String>, String> {
        if scroll == [0, 0] || !self.accepts_input(generation) {
            return Ok(None);
        }
        if let Some(PreviewSurface::WorldPanel(current)) = self.active.surface() {
            let index = self.bundle.index();
            let update = current
                .scrolled_at(
                    index,
                    point,
                    scroll,
                    (!self.timing().reduced_motion).then_some(self.visual_time),
                )
                .map_err(|e| e.to_string())?;
            if !update.actions.is_empty() {
                self.stage_scroll(
                    update.actions,
                    update.frame.iter().flat_map(|frame| frame.scroll_regions()),
                )?;
                self.world_hover = None;
                return self
                    .render_frame(update.frame.map(PreviewSurface::WorldPanel), None)
                    .map(Some);
            }
            let Some(mut frame) = update.frame else {
                return Ok(None);
            };
            if let Some(clean) = frame
                .with_interaction(index, self.visual_time, None, None)
                .map_err(|e| e.to_string())?
            {
                frame = clean;
            }
            return self.publish_world(frame, None, None, true).map(Some);
        }
        let Some(PreviewSurface::Screen(current)) = self.active.surface() else {
            return Ok(None);
        };
        let index = self.bundle.index();
        let update = current
            .scrolled_at(
                index,
                point,
                scroll,
                (!self.timing().reduced_motion).then_some(self.visual_time),
            )
            .map_err(|e| e.to_string())?;
        if !update.actions.is_empty() {
            self.stage_scroll(
                update.actions,
                update.frame.iter().flat_map(|frame| frame.scroll_regions()),
            )?;
            return self
                .render_frame(update.frame.map(PreviewSurface::Screen), Some(point))
                .map(Some);
        }
        let Some(frame) = update.frame else {
            return Ok(None);
        };
        self.update_screen(Some(frame), self.focus, Some(point))
    }

    // One wheel event can both move retained ancestors and rebuild lazy rows.
    // Stage both changes before resolving the new tree against its session.
    fn stage_scroll<'a>(
        &mut self,
        actions: Vec<(A::Action, forma_model::ScrollInput)>,
        regions: impl Iterator<Item = (forma_model::Rect, &'a forma_scene::ScrollRegion)>,
    ) -> Result<(), String> {
        self.update(Change::Refresh, |next, ctx| {
            if let Some(session) = next.session_mut() {
                for (_, region) in regions {
                    session.remember_retained(region);
                }
            }
            next.scroll_batch(ctx, actions)
        })
    }

    // Encode feedback against the published nodes first. Until encoding succeeds,
    // only scrolling or a tooltip patch needs a separate frame.
    fn update_screen(
        &mut self,
        scrolled: Option<forma_render::CanvasFrame<A::Action>>,
        focus: Option<usize>,
        point: Option<[i32; 2]>,
    ) -> Result<Option<String>, String> {
        let Some(surface @ PreviewSurface::Screen(current)) = self.active.surface() else {
            return Ok(None);
        };
        let index = self.bundle.index();
        let moved = scrolled.is_some();
        let frame = scrolled.as_ref().unwrap_or(current);
        let focus = if scrolled.is_some() {
            focus
                .and_then(|id| current.target(id))
                .and_then(|h| frame.focus_by_key(&h.area.key))
                .or_else(|| frame.initial_focus())
        } else {
            focus
        };
        let hover = point.and_then(|[x, y]| frame.at(f64::from(x) + 0.5, f64::from(y) + 0.5));
        let (candidate, feedback) = if let Some(mut frame) = scrolled {
            frame
                .set_interaction(index, self.visual_time, hover, focus, self.pressed)
                .map_err(|e| e.to_string())?;
            (Some(frame), None)
        } else if let Some(feedback) =
            current.project_feedback(self.visual_time, hover, focus, self.pressed)
        {
            if focus == self.focus && feedback == current.feedback() {
                self.active.pointer = point;
                return Ok(None);
            }
            (None, Some(feedback))
        } else {
            let patched = current
                .with_interaction(index, self.visual_time, hover, focus, self.pressed)
                .map_err(|e| e.to_string())?;
            (patched, None)
        };
        let mut revision = self.revision;
        let next = candidate.as_ref().unwrap_or(current);
        if candidate.is_some() && !current.same_input_map(next) {
            revision.bump_interaction().map_err(|e| e.to_string())?;
        }
        revision.bump_visual().map_err(|e| e.to_string())?;
        // Local feedback changes only the semantic overlay. The current clock,
        // stream and tooltip stay in place until a new frame is published.
        let damage = candidate
            .as_ref()
            .map_or(forma_render::Damage::None, |frame| {
                frame.damage_since(current)
            });
        let candidate = candidate.map(PreviewSurface::Screen);
        let surface = candidate.as_ref().unwrap_or(surface);
        let timing = self.timing();
        let encoded = self.encoder.encode::<A>(
            &self.active.local,
            self.active.context(&self.shared),
            self.player,
            surface,
            snapshot::Update {
                reduced_motion: timing.reduced_motion,
                next_update: super::frame::wake_delay(
                    self.visual_time,
                    timing,
                    self.background_due(),
                    surface,
                ),
                locale: self.active.local.content_locale(),
                damage,
                revision,
                focused: focus,
                feedback,
                paused: self.paused,
                host_reduced_motion: self.environment.reduced_motion,
                world_hover: None,
            },
        )?;
        if let Some(candidate) = candidate {
            *self.active.surface_mut().ok_or("no published frame")? = candidate;
        } else if let Some(PreviewSurface::Screen(current)) = self.active.surface_mut() {
            current
                .set_interaction(index, self.visual_time, hover, focus, self.pressed)
                .map_err(|e| e.to_string())?;
        }
        self.active.pointer = point;
        let changed = moved || self.focus != focus;
        self.focus = focus;
        let json = self.commit_snapshot(encoded)?;
        if changed {
            self.remember(None);
        }
        Ok(Some(json))
    }

    /// Dispatch a secondary press on a screen or world panel.
    /// Returns `false` for a stale frame or a point without a secondary action.
    ///
    /// # Errors
    ///
    /// Returns the application error if the action is rejected.
    pub fn secondary_press(
        &mut self,
        generation: u32,
        [left, top]: [i32; 2],
        shift: bool,
    ) -> Result<bool, String> {
        if !self.accepts_input(generation) {
            return Ok(false);
        }
        let Some(hit) = self
            .active
            .surface()
            .and_then(|scene| scene.pick_pixel(left, top, MouseButton::Secondary))
        else {
            return Ok(false);
        };
        self.stage_input(
            hit.action.clone(),
            input::press(
                &hit,
                MouseButton::Secondary,
                forma_model::Modifiers { shift },
            ),
            Change::Refresh,
        )?;
        Ok(true)
    }

    /// Submit typed form values, or cancel with `None`.
    ///
    /// # Errors
    ///
    /// Rejects stale forms, invalid submitted fields or a failed application callback.
    pub fn form(&mut self, generation: u32, values: Option<FormValues>) -> Result<(), String> {
        let Some(PreviewSurface::NativeForm(form)) = self.active.surface() else {
            return Err("stale form".into());
        };
        if !self.accepts_input(generation) {
            return Err("stale form".into());
        }
        if let Some(values) = &values {
            form.validate_values(values)
                .map_err(|error| error.to_string())?;
        }
        self.update(Change::Refresh, |next, ctx| next.submit_form(ctx, values))
    }

    /// Synchronize keyboard or assistive technology focus with the active mount.
    ///
    /// # Errors
    ///
    /// Rejects non-screen surfaces, stale frames and targets outside keyboard traversal.
    pub fn focus(&mut self, generation: u32, id: usize) -> Result<Option<String>, String> {
        let Some(PreviewSurface::Screen(frame)) = self.active.surface() else {
            return Err("expected a screen".into());
        };
        if !self.accepts_input(generation)
            || !frame.target(id).is_some_and(forma_scene::Hit::focusable)
        {
            return Err("stale focus".into());
        }
        self.update_screen(None, Some(id), self.active.pointer)
    }

    /// Route one key from the session's current focus. Return the updated snapshot
    /// if the key activated a binding, scrolled a viewport or moved focus.
    ///
    /// # Errors
    ///
    /// Rejects stale or non-screen input and propagates binding and rendering failures.
    pub fn navigate(&mut self, generation: u32, key: Shortcut) -> Result<Option<String>, String> {
        if !self.accepts_input(generation) {
            return Err("stale frame".into());
        }
        let Some(PreviewSurface::Screen(frame)) = self.active.surface() else {
            return Err("expected a screen".into());
        };
        match input::key(
            frame,
            self.focus,
            key,
            self.active.pointer.filter(|_| self.focus.is_none()),
        ) {
            Some(KeyRoute::Activate(action)) => {
                self.stage_input(action.clone(), Input::Shortcut(key), Change::Refresh)?
            }
            Some(KeyRoute::Focus(next)) => {
                return self.update_screen(None, Some(next), self.active.pointer);
            }
            Some(KeyRoute::Scroll { point, delta }) => {
                if let Some((action, input)) =
                    input::key_scroll(frame, self.focus, key, point, delta)
                {
                    self.stage_input(action.clone(), input, Change::Refresh)?;
                } else {
                    return self.scroll(generation, point, delta);
                }
            }
            None => return Ok(None),
        }
        self.render().map(Some)
    }

    /// Publish world hover feedback, returning the new snapshot when it changed.
    ///
    /// # Errors
    ///
    /// Rejects stale generations and unknown world target indices.
    pub fn set_world_hover(
        &mut self,
        generation: u32,
        target: Option<crate::WorldHover>,
    ) -> Result<Option<String>, String> {
        if !self.accepts_input(generation) {
            return Err("stale frame".into());
        }
        let Some(PreviewSurface::WorldPanel(frame)) = self.active.surface() else {
            return Ok(None);
        };
        if target.is_some_and(|idx| idx.resolve(frame).is_none()) {
            return Err("invalid target".into());
        }
        if self.world_hover == target {
            return Ok(None);
        }
        let frame = frame
            .with_interaction(
                self.bundle.index(),
                self.visual_time,
                target.and_then(crate::WorldHover::control),
                self.pressed,
            )
            .map_err(|e| e.to_string())?
            .unwrap_or_else(|| frame.clone());
        self.publish_world(frame, target, self.pressed, false)
            .map(Some)
    }

    fn publish_world(
        &mut self,
        frame: forma_render::WorldPanelFrame<A::Action>,
        hover: Option<crate::WorldHover>,
        pressed: Option<usize>,
        scrolled: bool,
    ) -> Result<String, String> {
        let mut revision = self.revision;
        if scrolled {
            revision.bump_interaction().map_err(|e| e.to_string())?;
        }
        revision.bump_visual().map_err(|e| e.to_string())?;
        let surface = PreviewSurface::WorldPanel(frame);
        let timing = self.timing();
        let encoded = self.encoder.encode::<A>(
            &self.active.local,
            self.active.context(&self.shared),
            self.player,
            &surface,
            snapshot::Update {
                reduced_motion: timing.reduced_motion,
                next_update: super::frame::wake_delay(
                    self.visual_time,
                    timing,
                    self.background_due(),
                    &surface,
                ),
                locale: self.active.local.content_locale(),
                damage: forma_render::Damage::Full,
                revision,
                focused: None,
                feedback: None,
                paused: self.paused,
                host_reduced_motion: self.environment.reduced_motion,
                world_hover: hover,
            },
        )?;
        let current = self
            .active
            .frame
            .as_deref_mut()
            .ok_or("no published frame")?;
        current.surface = surface;
        current.world_hover = hover;
        self.world_hover = hover;
        self.pressed = pressed;
        let json = self.commit_snapshot(encoded)?;
        if scrolled {
            self.remember(None);
        }
        Ok(json)
    }

    fn stage_input(
        &mut self,
        action: A::Action,
        input: Input,
        change: Change,
    ) -> Result<(), String> {
        let focus = if let Change::Activate(id) = change
            && let Some(PreviewSurface::Screen(frame)) = self.active.surface()
            && let Some(target) = frame.target(id).filter(|h| h.focusable())
        {
            Some((
                target.area.key.clone(),
                frame.modal.clone(),
                self.memory.clone(),
            ))
        } else {
            None
        };
        self.update(change, |next, ctx| {
            if let Some((key, modal, memory)) = focus
                && let Some(session) = next.session_mut()
            {
                session.remember_focus(Some(key.as_str()), modal.as_deref(), &memory);
            }
            next.input(ctx, action, input)
        })
    }
}

#[cfg(all(test, feature = "build"))]
mod tests {
    use super::*;
    use crate::{Workbench, WorkbenchAction};
    use forma_model::Node;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    fn screen_frame(
        session: &PreviewSession<Workbench>,
    ) -> Option<&forma_render::CanvasFrame<WorkbenchAction>> {
        match session.active.surface()? {
            PreviewSurface::Screen(frame) => Some(frame),
            _ => None,
        }
    }

    #[test]
    fn local_feedback_reuses_layout_and_detaches_only_shared_semantics() {
        let builds = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&builds);
        let mut session = Workbench::new("Focus")
            .screen(
                "page",
                "Page",
                move |_| {
                    counted.fetch_add(1, Ordering::Relaxed);
                    Node::stack("root")
                        .child(Node::new("a").size(30, 20).on_click(0))
                        .child(Node::new("b").at(35, 0).size(30, 20).on_click(1))
                },
                |_, _| Ok(()),
            )
            .into_session()
            .unwrap();
        session.render().unwrap();
        let builds_at_render = builds.load(Ordering::Relaxed);
        let revision = session.revision;
        let generation = u32::try_from(revision.interaction).unwrap();
        let storage = screen_frame(&session).unwrap().semantics.as_ptr();

        // Exercise the encoding error path without invalidating the last frame.
        session.revision.interaction = u64::from(u32::MAX) + 1;
        assert_eq!(
            session
                .update_screen(None, Some(1), Some([2, 2]))
                .unwrap_err(),
            "input generation exhausted"
        );
        assert_eq!(session.active.pointer, None);
        assert_eq!(session.focus, Some(0));
        assert_eq!(screen_frame(&session).unwrap().semantics.as_ptr(), storage);
        assert!(
            screen_frame(&session)
                .unwrap()
                .semantics
                .iter()
                .any(|node| node.key == "a"
                    && screen_frame(&session)
                        .unwrap()
                        .interaction(&node.key)
                        .focused)
        );
        session.revision = revision;

        let moved = session
            .navigate(generation, Shortcut::Right)
            .unwrap()
            .unwrap();
        let state: serde_json::Value = serde_json::from_str(&moved).unwrap();
        assert_eq!(state["focused"], 1);
        assert_eq!(state["generation"], generation);
        assert_eq!(state["visualRevision"], revision.visual + 1);
        assert!(
            state["frame"]["semantics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|node| node["key"] == "b" && node["interaction"]["focused"] == true)
        );
        assert_eq!(screen_frame(&session).unwrap().semantics.as_ptr(), storage);

        let published = Arc::clone(&screen_frame(&session).unwrap().semantics);
        let hover = Some([2, 2]);
        assert!(session.hover(generation, hover).unwrap().is_some());
        assert!(Arc::ptr_eq(
            &screen_frame(&session).unwrap().semantics,
            &published
        ));
        assert!(
            screen_frame(&session)
                .unwrap()
                .semantics
                .iter()
                .any(|node| node.key == "a"
                    && screen_frame(&session)
                        .unwrap()
                        .interaction(&node.key)
                        .hovered)
        );
        assert!(session.hover(generation, hover).unwrap().is_none());

        // External focus synchronization need not have painted a frame yet.
        session.focus(generation, 0).unwrap();
        assert!(
            session
                .navigate(generation, Shortcut::Right)
                .unwrap()
                .is_some()
        );
        assert_eq!(session.focus, Some(1));
        assert_eq!(builds.load(Ordering::Relaxed), builds_at_render);
    }
}
