//! Render and encode a candidate before publishing its state and interaction map.

use super::{Change, Pending, PreviewSession};
use crate::{PreviewApp, PreviewSurface, snapshot};
use forma_render::Damage;

impl<A: PreviewApp> PreviewSession<A> {
    /// Render the pending state and publish its snapshot as JSON.
    ///
    /// # Errors
    ///
    /// Reports application, revision or encoding failures. The previous frame remains published.
    pub fn render(&mut self) -> Result<String, String> {
        self.render_frame(None, self.pointer)
    }

    pub(super) fn render_frame(
        &mut self,
        scrolled: Option<&forma_render::CanvasFrame<A::Action>>,
        pointer: Option<[i32; 2]>,
    ) -> Result<String, String> {
        let candidate = self.pending.take();
        let current = || candidate.as_ref().map(|pending| &pending.app);
        current().unwrap_or(&self.app).begin_frame();
        let result = self.publish(candidate.as_ref(), scrolled, pointer);
        current().unwrap_or(&self.app).end_frame(result.is_ok());
        if let Some(pending) = candidate {
            self.app = pending.app;
            // Inactive viewers should not pin older snapshots of a large model.
            for player in self.parked.values_mut() {
                player.app.sync_shared(&self.app);
            }
        }
        self.failed = result.is_err();
        if !self.failed {
            self.restore_hover = None;
            self.remember();
        }
        result
    }

    pub(super) fn remember(&mut self) {
        let Some(session) = self.app.session_mut() else {
            return;
        };
        match &self.scene {
            Some(PreviewSurface::Screen(frame)) => {
                let key = self
                    .focus
                    .and_then(|id| frame.target(id))
                    .map(|h| h.area.key.as_str());
                session.publish(frame.declared_scroll_regions(), session.sequence(), key);
                session.remember_focus(key, frame.modal.as_deref(), &self.memory);
            }
            Some(PreviewSurface::WorldPanel(frame)) => {
                session.publish(frame.declared_scroll_regions(), session.sequence(), None);
            }
            _ => {}
        }
    }

    fn publish(
        &mut self,
        candidate: Option<&Pending<A>>,
        scrolled: Option<&forma_render::CanvasFrame<A::Action>>,
        pointer: Option<[i32; 2]>,
    ) -> Result<String, String> {
        let current = candidate.map_or(&self.app, |pending| &pending.app);
        let change = candidate.as_ref().map_or(&Change::Refresh, |p| &p.change);
        let previous_focus = match change {
            Change::Activate(index) => Some(*index),
            Change::Refresh | Change::Feedback => self.focus,
            Change::Remount => None,
        };
        let state = current.interaction_revision();
        let old_state = self.app.interaction_revision();
        let entry_changed = self.failed
            || matches!(change, Change::Remount)
            || current.active_entry() != self.app.active_entry()
            || state.map(|x| x.0) != old_state.map(|x| x.0);
        let previous = self.scene.as_ref().filter(|s| {
            !entry_changed
                || (candidate.is_none()
                    && self.failed
                    && (matches!(s, PreviewSurface::NativeForm(_))
                        || matches!(s,PreviewSurface::NativeDialog(f) if f.exit().is_none())))
        });
        let (mut surface, mut damage) = if let Some(previous) = previous
            && matches!(change, Change::Feedback)
        {
            (previous.clone(), Damage::None)
        } else {
            current
                .render(
                    previous.map(|surface| (&self.app, surface)),
                    self.bundle.index(),
                )
                .map_err(|error| error.to_string())?
        };
        if entry_changed {
            damage = Damage::Full;
        }
        let world_hover = match (previous, &surface) {
            (Some(PreviewSurface::WorldPanel(old)), PreviewSurface::WorldPanel(next)) => {
                self.world_hover.filter(|&hover| match hover {
                    crate::WorldHover::Control(index) => old
                        .target(index)
                        .zip(next.target(index))
                        .is_some_and(|(a, b)| a.area.key == b.area.key),
                    crate::WorldHover::Hint(index) => old
                        .cursor_regions()
                        .get(index)
                        .zip(next.cursor_regions().get(index))
                        .is_some_and(|(a, b)| a.regions == b.regions),
                })
            }
            (None, PreviewSurface::WorldPanel(next)) if self.failed && candidate.is_none() => {
                self.restore_hover.as_deref().and_then(|key| {
                    next.targets()
                        .iter()
                        .find(|hit| hit.area.key.as_str() == key)
                        .map(|hit| crate::WorldHover::Control(hit.id.0))
                })
            }
            _ => None,
        };
        let old = match previous {
            Some(PreviewSurface::Screen(frame)) if matches!(surface, PreviewSurface::Screen(_)) => {
                Some(frame)
            }
            _ => None,
        };
        let pointer = pointer.filter(|_| {
            old.is_some()
                || (self.failed
                    && candidate.is_none()
                    && matches!(surface, PreviewSurface::Screen(_)))
        });
        let pressed = self.pressed.filter(|&id| {
            match (previous, &surface) {
                (Some(PreviewSurface::Screen(prev)), PreviewSurface::Screen(next)) => {
                    prev.target(id).zip(next.target(id))
                }
                (Some(PreviewSurface::WorldPanel(prev)), PreviewSurface::WorldPanel(next)) => {
                    prev.target(id).zip(next.target(id))
                }
                _ => None,
            }
            .is_some_and(|(a, b)| a.area.key == b.area.key && b.is_actionable())
        });
        let mut memory = old.map(|_| self.memory.clone()).unwrap_or_default();
        let mut focus = None;
        let mut revision = self.revision;
        let same_map = if let PreviewSurface::Screen(next) = &mut surface {
            if let Some(previous) = old
                && (scrolled.is_some() || current.session().is_none())
            {
                next.keep_scroll(self.bundle.index(), scrolled.unwrap_or(previous))
                    .map_err(|error| error.to_string())?;
                if scrolled.is_some() {
                    damage = next.damage_since(previous);
                }
            }
            if let Some(prev) = old
                && prev.scrolling()
            {
                next.advance_scroll(
                    self.bundle.index(),
                    prev,
                    self.visual_time,
                    current.meta().reduced_motion,
                )
                .map_err(|e| e.to_string())?;
                damage = next.damage_since(prev);
            }
            if old.is_none()
                && let Some(nav) = current
                    .session()
                    .and_then(forma_runtime::Session::navigation)
            {
                memory.clone_from(&nav.memory);
                let restored =
                    memory.retarget_frame(nav.modal.as_deref(), next, nav.key.as_deref());
                focus = next
                    .requested_focus(None)
                    .or_else(|| restored.and_then(|key| next.focus_by_key(&key)))
                    .or_else(|| next.initial_focus());
            } else {
                focus = memory.reconcile(old, next, previous_focus);
            }
            let hover = pointer.and_then(|[x, y]| next.at(f64::from(x) + 0.5, f64::from(y) + 0.5));
            if next
                .set_interaction(self.bundle.index(), self.visual_time, hover, focus, pressed)
                .map_err(|e| e.to_string())?
                && let Some(prev) = old
            {
                damage = next.damage_since(prev);
            }
            old.is_some_and(|prev| prev.same_input_map(next))
        } else {
            match (previous, &mut surface) {
                (Some(PreviewSurface::WorldPanel(prev)), PreviewSurface::WorldPanel(next)) => {
                    next.keep_scroll(self.bundle.index(), prev)
                        .map_err(|e| e.to_string())?;
                    if prev.scrolling() {
                        next.advance_scroll(
                            self.bundle.index(),
                            prev,
                            self.visual_time,
                            current.meta().reduced_motion,
                        )
                        .map_err(|e| e.to_string())?;
                        damage = forma_render::Damage::Full;
                    }
                    if let Some(patched) = next
                        .with_interaction_from(
                            self.bundle.index(),
                            prev,
                            self.visual_time,
                            world_hover.and_then(crate::WorldHover::control),
                            pressed,
                        )
                        .map_err(|e| e.to_string())?
                    {
                        *next = patched;
                        damage = Damage::Full;
                    }
                    if self.world_hover.and_then(|id| id.marker(prev))
                        != world_hover.and_then(|id| id.marker(next))
                    {
                        damage = Damage::Full;
                    }
                    prev.same_input_map(next)
                }
                (None, PreviewSurface::WorldPanel(next)) if world_hover.is_some() => {
                    if let Some(patched) = next
                        .with_interaction(
                            self.bundle.index(),
                            self.visual_time,
                            world_hover.and_then(crate::WorldHover::control),
                            pressed,
                        )
                        .map_err(|e| e.to_string())?
                    {
                        *next = patched;
                        damage = Damage::Full;
                    }
                    false
                }
                (Some(PreviewSurface::NativeDialog(prev)), PreviewSurface::NativeDialog(next)) => {
                    prev.exit() == next.exit() && prev.hotspots() == next.hotspots()
                }
                (Some(PreviewSurface::Hud(_)), PreviewSurface::Hud(_)) => true,
                (Some(PreviewSurface::NativeForm(prev)), PreviewSurface::NativeForm(next)) => {
                    prev == next
                }
                _ => false,
            }
        };
        if !same_map || state != old_state || (state.is_none() && candidate.is_some()) {
            revision.bump_interaction().map_err(|e| e.to_string())?;
        }
        revision.bump_visual().map_err(|e| e.to_string())?;
        self.encoder.background_due = self
            .parked
            .values()
            .filter_map(|p| p.app.next_timer())
            .min();
        let encoded = self.encoder.encode(
            current,
            &surface,
            snapshot::Update {
                damage,
                revision,
                focused: focus,
                feedback: None,
                world_alpha_cutoff: self.world_alpha_cutoff,
                world_hover,
            },
        )?;
        if entry_changed
            || self.capture.as_ref().is_some_and(
                |capture| !matches!(&surface, PreviewSurface::Screen(hud) if capture.drag.active(hud)),
            )
        {
            self.capture = None;
        }
        self.memory = memory;
        self.focus = focus;
        self.pointer = pointer;
        self.world_hover = world_hover;
        self.pressed = pressed;
        self.scene = Some(surface);
        self.revision = revision;
        Ok(encoded)
    }
}
