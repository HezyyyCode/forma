mod motion;
pub use motion::{PanelMotion, PanelPose};
mod display;
mod geometry;
mod grid;
mod packet;
mod viewer;
mod wheel;

use crate::{Connection, Error, Interaction, Key, Runtime, WorldPanelId, lock, report};
use display::Display;
use forma_render::WorldPanelFrame;
pub use geometry::Facing;
use geometry::Plane;
use grid::{Grid, Region};
use pumpkin::{entity::player::Player, server::Server, world::World};
use pumpkin_util::math::{vector2::Vector2, vector3::Vector3};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, Weak},
};
use uuid::Uuid;

pub(crate) type Point = Vector3<f64>;

/// Players eligible to see or operate a world panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Audience {
    /// Include every player subject to the panel's other visibility and reach checks.
    #[default]
    All,
    /// Restrict access to a shared set of player UUIDs.
    Only(Arc<HashSet<Uuid>>),
}
impl Audience {
    /// Include all players.
    pub fn all() -> Self {
        Self::All
    }
    /// Collect the allowed player UUIDs into a shared set.
    pub fn only(players: impl IntoIterator<Item = Uuid>) -> Self {
        Self::Only(Arc::new(players.into_iter().collect()))
    }
    fn allows(&self, id: Uuid) -> bool {
        match self {
            Self::All => true,
            Self::Only(players) => players.contains(&id),
        }
    }
}
#[derive(Clone)]
pub(crate) struct Options {
    pub world: Weak<World>,
    pub position: Point,
    pub opacity: u8,
    pub interpolation: i32,
    pub width: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub facing: Facing,
    pub distance: f64,
    pub audience: Audience,
    pub interactive: bool,
    pub personal: bool,
    pub scope: forma_runtime::ScrollScope,
    pub motion: forma_render::motion::MotionPolicy,
    pub cursor_palette: forma_model::CursorPalette,
    pub reach: Option<f64>,
    pub operators: Audience,
    pub shown: bool,
}
#[derive(Clone, Copy)]
struct Aim {
    distance: f64,
    marker: forma_render::WorldMarker,
    target: Option<usize>,
}

struct Panel {
    movement: Option<Box<motion::Movement>>,
    options: Options,
    plane: Plane,
    frame: Arc<WorldPanelFrame<usize>>,
    generation: u64,
    display: Display,
    sequence: u64,
    personal: HashMap<Connection, viewer::Personal>,
    saved: HashMap<Connection, Arc<forma_runtime::Session>>,
    owner: Weak<crate::schedule::Inbox>,
    id: WorldPanelId,
    viewers: HashMap<Connection, Weak<Player>>,
}
impl Panel {
    fn visible(&self, player: &Player, world: &World) -> bool {
        if !self.options.shown
            || self.options.opacity == 0
            || !self.options.audience.allows(player.gameprofile.id)
            || !self
                .options
                .world
                .upgrade()
                .is_some_and(|w| std::ptr::eq(w.as_ref(), world))
        {
            return false;
        }
        let eye = player.eye_position();
        let distance = if self.options.facing == Facing::Fixed {
            self.plane.distance(eye)
        } else {
            eye.sub(&self.options.position).length()
        };
        if distance > self.options.distance {
            return false;
        }
        let chunk = Vector2::new(
            (self.options.position.x.floor() as i32) >> 4,
            (self.options.position.z.floor() as i32) >> 4,
        );
        player
            .watched_section
            .load()
            .is_within_distance(chunk.x, chunk.y)
            && lock(&player.chunk_sender).is_chunk_ready(&chunk)
    }
    fn interaction_range(&self, player: &Player) -> Option<f64> {
        if !self.options.interactive
            || self.options.facing != Facing::Fixed
            || !self.options.operators.allows(player.gameprofile.id)
        {
            return None;
        }
        let eye = player.eye_position();
        let native = player.entity_interaction_range();
        let reach = self.options.reach.map_or(native, |cap| cap.min(native));
        (self.plane.in_front(eye) && self.plane.distance(eye) <= reach).then_some(reach)
    }
    fn track(
        &mut self,
        player: &Arc<Player>,
        user: Connection,
        ids: &crate::transport::EntityIds,
        allow_focus: bool,
    ) -> Result<Option<Aim>, Error> {
        let reach = self.interaction_range(player);
        self.pair(player, user, ids, reach.is_some())?;
        self.viewers
            .entry(user)
            .or_insert_with(|| Arc::downgrade(player));
        let frame = self.current(user).0;
        Ok(reach
            .filter(|_| {
                allow_focus && (!frame.targets().is_empty() || !frame.cursor_regions().is_empty())
            })
            .and_then(|reach| {
                self.plane.hit(player, reach, |x, y| {
                    let hit = frame.pointer_at(x, y);
                    let marker = hit.world_marker(frame.cursor_palette)?;
                    Some((marker, hit.target().map(|hit| hit.id.0)))
                })
            })
            .map(|(distance, (marker, target))| Aim {
                distance,
                marker,
                target,
            }))
    }
    fn focus(
        &mut self,
        player: &Arc<Player>,
        user: Connection,
        generation: u64,
        aim: Aim,
        runtime: &Runtime,
    ) -> Result<(), Error> {
        if self.current(user).2 != generation || !self.viewers.contains_key(&user) {
            self.blur(player, user);
            return Ok(());
        }
        if let Some(target) = aim.target
            && self.current(user).0.has_hover(target)
        {
            self.hint(user, target, false, runtime)?;
            self.pair(player, user, &runtime.compositor.ids, true)?;
        } else if self
            .personal
            .get(&user)
            .is_some_and(viewer::Personal::has_hint)
        {
            self.blur(player, user);
            self.pair(player, user, &runtime.compositor.ids, true)?;
        }
        let display = self
            .personal
            .get_mut(&user)
            .map_or(&mut self.display, |p| &mut p.display);
        display.focus(
            player,
            &runtime.compositor.ids,
            &runtime.index,
            &self.options,
            self.plane,
            aim.marker,
        )
    }
    fn detach(&mut self, user: Connection) {
        if let Some(player) = self.viewers.remove(&user).and_then(|weak| weak.upgrade()) {
            self.display.untrack(&player);
        }
        if self.personal.remove(&user).is_some_and(|p| p.bound)
            && let Some(owner) = self.owner.upgrade()
        {
            owner.push(crate::schedule::Event::Detached(self.id, user));
        }
        if !self.options.audience.allows(user.player) {
            self.saved.remove(&user);
        }
        if self.viewers.is_empty() {
            self.display = Display::default();
        }
    }
}

#[derive(Default)]
pub(crate) struct Panels(Mutex<Grid>);
impl Panels {
    fn get(&self, id: WorldPanelId) -> Result<grid::Slot, Error> {
        lock(&self.0).get(id).ok_or(Error::Expired)
    }
    pub fn mount(
        &self,
        id: WorldPanelId,
        options: Options,
        frame: Arc<WorldPanelFrame<usize>>,
        owner: Weak<crate::schedule::Inbox>,
    ) -> Result<(), Error> {
        let world = options.world.upgrade().ok_or(Error::Expired)?;
        let plane = Plane::new(&options, frame.profile())?;
        let region = Region::new(world.uuid, plane, options.distance);
        let panel = Panel {
            movement: None,
            options,
            plane,
            frame,
            generation: 1,
            sequence: 1,
            personal: HashMap::new(),
            saved: HashMap::new(),
            owner,
            id,
            display: Display::default(),
            viewers: HashMap::new(),
        };
        lock(&self.0).insert(id, panel, region);
        Ok(())
    }
    pub fn update(
        &self,
        id: WorldPanelId,
        frame: Arc<WorldPanelFrame<usize>>,
        rebind: bool,
        index: &crate::GlyphIndex,
    ) -> Result<(), Error> {
        let slot = self.get(id)?;
        let mut panel = lock(&slot);
        let mut frame = frame;
        if panel.options.scope == forma_runtime::ScrollScope::Shared {
            viewer::carry_scroll(&mut frame, &panel.frame, index, panel.options.motion)?;
        }
        panel.publish(frame, rebind, index)
    }
    pub fn configure(&self, id: WorldPanelId, f: impl FnOnce(&mut Options)) -> Result<(), Error> {
        let slot = self.get(id)?;
        let panel = &mut *lock(&slot);
        let mut next = panel.options.clone();
        f(&mut next);
        let changed = next.position != panel.options.position
            || next.width != panel.options.width
            || next.yaw != panel.options.yaw
            || next.pitch != panel.options.pitch
            || next.facing != panel.options.facing;
        if changed {
            next.interpolation = 0;
        }
        self.apply_options(id, panel, next)?;
        if changed {
            self.stop_move(panel)
        }
        Ok(())
    }
    fn apply_options(
        &self,
        id: WorldPanelId,
        panel: &mut Panel,
        next: Options,
    ) -> Result<(), Error> {
        let world = next.world.upgrade().ok_or(Error::Expired)?;
        let plane = Plane::new(&next, panel.frame.profile())?;
        let old = &panel.options;
        let geometry = next.position != old.position
            || next.yaw != old.yaw
            || next.pitch != old.pitch
            || next.width != old.width;
        let display_changed = geometry
            || next.opacity != old.opacity
            || next.interpolation != old.interpolation
            || next.facing != old.facing
            || next.distance != old.distance;
        let interaction_changed =
            geometry || next.operators != old.operators || next.reach != old.reach;
        if geometry || next.distance != old.distance {
            lock(&self.0).relocate(id, Region::new(world.uuid, plane, next.distance))?;
        }
        if interaction_changed {
            panel.sequence += 1;
            panel.generation = panel.sequence;
            let generation = panel.generation;
            for p in panel.personal.values_mut() {
                p.generation = generation;
                p.display.reset_interactions();
            }
        }
        panel.plane = plane;
        panel.options = next;
        panel
            .saved
            .retain(|user, _| panel.options.audience.allows(user.player));
        // Revoke pairings before sending the new pose or view range.
        let lost: Vec<_> = panel
            .viewers
            .iter()
            .filter_map(|(&user, owner)| {
                let visible = owner
                    .upgrade()
                    .is_some_and(|player| panel.visible(&player, &player.world()));
                (!visible).then_some(user)
            })
            .collect();
        for user in lost {
            panel.detach(user);
        }
        if display_changed {
            for p in panel.personal.values_mut() {
                p.display.configure(&panel.options, plane);
            }
        }
        if interaction_changed {
            panel.display.reset_interactions();
        }
        if display_changed {
            panel.display.configure(&panel.options, plane);
        }
        Ok(())
    }
    pub fn active(&self, id: WorldPanelId) -> bool {
        self.get(id)
            .is_ok_and(|slot| !lock(&slot).viewers.is_empty())
    }
    pub fn generation(&self, id: WorldPanelId, player: &Player) -> Option<(u64, bool)> {
        let slot = self.get(id).ok()?;
        let panel = lock(&slot);
        let user = Connection::of(player).ok()?;
        panel.viewers.get(&user)?;
        (panel.visible(player, &player.world()) && panel.interaction_range(player).is_some()).then(
            || {
                (
                    panel.current(user).2,
                    panel.personal.get(&user).is_some_and(|p| p.bound),
                )
            },
        )
    }
    pub fn remove(&self, id: WorldPanelId) {
        let slot = lock(&self.0).remove(id);
        if let Some(slot) = slot {
            let mut panel = lock(&slot);
            panel.options.shown = false;
            panel.viewers.clear();
            panel.display = Display::default();
        }
    }
    pub fn forget(&self, user: Connection) {
        let slots = lock(&self.0).slots();
        for slot in slots {
            lock(&slot).saved.remove(&user);
        }
        self.suspend(user);
    }
    fn suspend(&self, user: Connection) {
        let mut removed = Vec::new();
        lock(&self.0).reconcile(user, &mut [], &mut removed);
        grid::detach(user, &mut removed);
    }
    pub fn shutdown(&self) {
        let grid = std::mem::take(&mut *lock(&self.0));
        drop(grid);
    }
}

impl Runtime {
    pub(crate) fn track_panels(&self, server: &Server) {
        self.panels.advance_panels(std::time::Instant::now(), |e| {
            report(&self.context, "panel motion", &e)
        });
        let expired = {
            let mut g = lock(&self.panels.0);
            if g.is_empty() {
                return;
            }
            g.expired()
        };
        for id in expired {
            self.panels.remove(id);
            self.retire_route(Key::WorldPanel(id));
        }
        let mut candidates = Vec::new();
        let mut visible = Vec::new();
        let mut removed = Vec::new();
        for player in server.get_all_players() {
            let Ok(user) = Connection::of(&player) else {
                continue;
            };
            if player.client.closed() || player.living_entity.is_dead_or_dying() {
                self.panels.suspend(user);
                continue;
            }
            let Some(ready) = self.packs.world_access(user) else {
                self.panels.suspend(user);
                continue;
            };
            let world = player.world();
            lock(&self.panels.0).candidates(world.uuid, player.eye_position(), &mut candidates);
            visible.clear();
            let mut offer = false;
            let allow_focus = ready
                && !candidates.is_empty()
                && player.has_client_loaded()
                && self.pages.with_frame(user, |_| Ok(())).is_err()
                && self.compositor.visible(user, crate::DuringScreen::Hide);
            let mut nearest: Option<(grid::Slot, u64, Aim)> = None;
            for (id, slot) in candidates.drain(..) {
                let mut panel = lock(&slot);
                if !panel.visible(&player, &world) {
                    continue;
                }
                if !ready {
                    offer = true;
                    break;
                }
                if let Err(error) = panel.advance_scroll(user, &self.index) {
                    crate::report(&self.context, "panel scroll", &error);
                }
                let was_active = !panel.viewers.is_empty();
                if !panel.viewers.contains_key(&user) {
                    if panel.options.personal {
                        panel.saved.entry(user).or_default();
                        self.resume(Key::WorldPanel(id));
                    } else {
                        match panel.restore(user, &self.index) {
                            Ok(true) => self.resume(Key::WorldPanel(id)),
                            Err(error) => {
                                report(&self.context, "restore world panel", &error);
                                continue;
                            }
                            Ok(false) => {}
                        }
                    }
                }
                let aim = match panel.track(&player, user, &self.compositor.ids, allow_focus) {
                    Ok(aim) => aim,
                    Err(error) => {
                        panel.detach(user);
                        report(&self.context, "world panel", &error);
                        continue;
                    }
                };
                if !was_active {
                    self.resume(Key::WorldPanel(id));
                }
                visible.push(id);
                if let Some(aim) = aim
                    && nearest
                        .as_ref()
                        .is_none_or(|(_, _, hit)| match (aim.target, hit.target) {
                            (Some(_), None) => true,
                            (None, Some(_)) => false,
                            _ => aim.distance < hit.distance,
                        })
                {
                    let generation = panel.current(user).2;
                    // Never hold two panel locks while resolving overlapping controls.
                    drop(panel);
                    if let Some((previous, _, _)) = nearest.replace((slot, generation, aim)) {
                        lock(&previous).blur(&player, user);
                    }
                } else {
                    panel.blur(&player, user);
                }
            }
            if let Some((slot, generation, aim)) = nearest
                && let Err(error) = lock(&slot).focus(&player, user, generation, aim, self)
            {
                report(&self.context, "world focus", &error);
            }
            if offer && let Err(error) = self.packs.offer(&player, user) {
                report(&self.context, "world resource pack", &error);
            }
            lock(&self.panels.0).reconcile(user, &mut visible, &mut removed);
            grid::detach(user, &mut removed);
        }
    }
    pub(crate) fn route_panel(
        &self,
        player: &Arc<Player>,
        entity_id: i32,
        button: forma_model::MouseButton,
        cancelled: &mut bool,
    ) -> Result<(), Error> {
        if entity_id >= 0 || !player.has_client_loaded() || player.living_entity.is_dead_or_dying()
        {
            return Ok(());
        }
        let user = Connection::of(player)?;
        if self.pages.with_frame(user, |_| Ok(())).is_ok()
            || !self.compositor.visible(user, crate::DuringScreen::Hide)
        {
            return Ok(());
        }
        let nearby = lock(&self.panels.0).nearby(user);
        for (id, slot) in nearby {
            let mut panel = lock(&slot);
            if !panel.viewers.contains_key(&user) || !panel.current(user).1.owns(player, entity_id)
            {
                continue;
            }
            *cancelled = true;
            if !self.packs.ready(user) || !panel.visible(player, &player.world()) {
                return Ok(());
            }
            let Some((_, hit)) = panel.interaction_range(player).and_then(|reach| {
                panel.plane.hit(player, reach, |x, y| {
                    panel.current(user).0.pick_for(x, y, button)
                })
            }) else {
                return Ok(());
            };
            if let Some(cue) = &hit.target.sound {
                player.play_custom_sound(
                    &cue.id,
                    pumpkin_data::sound::SoundCategory::Master,
                    &player.position(),
                    cue.volume_f32(),
                    cue.pitch_f32(),
                );
            }
            let input = forma_runtime::input::press(
                &hit,
                button,
                forma_model::Modifiers {
                    shift: player.living_entity.entity.is_sneaking(),
                },
            );
            let action = *hit.action;
            let target = hit.target.id.0;
            let generation = panel.current(user).2;
            // The Java interaction packet has no release. The next aim sample restores hover.
            let feedback = if panel.current(user).0.has_hover(target) {
                panel
                    .hint(user, target, true, self)
                    .and_then(|()| panel.pair(player, user, &self.compositor.ids, true))
            } else {
                Ok(())
            };
            drop(panel);
            self.dispatch(Interaction {
                player: Arc::downgrade(player),
                key: Key::WorldPanel(id),
                generation,
                event: crate::InteractionEvent::Action { input, action },
            })?;
            return feedback;
        }
        Ok(())
    }
}
