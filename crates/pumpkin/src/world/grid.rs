//! The index only protects membership. Chunk access, encoding, packet submission
//! and ray picking never hold the grid lock.
use super::{Panel, Plane, Point};
use crate::{Connection, Error, WorldPanelId, lock};
use pumpkin::world::World;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) type Slot = Arc<Mutex<Panel>>;
type Cell = (Uuid, i32, i32);
fn cell(pos: f64) -> i32 {
    (pos / 32.).floor() as i32
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Region {
    world: Uuid,
    bounds: [i32; 4],
}
impl Region {
    pub fn new(world: Uuid, plane: Plane, distance: f64) -> Self {
        let radius = distance + plane.radius();
        let p = plane.origin;
        Self {
            world,
            bounds: [
                cell(p.x - radius),
                cell(p.x + radius),
                cell(p.z - radius),
                cell(p.z + radius),
            ],
        }
    }
    fn cells(self) -> impl Iterator<Item = Cell> {
        let [left, right, top, bottom] = self.bounds;
        (left..=right).flat_map(move |x| (top..=bottom).map(move |z| (self.world, x, z)))
    }
}
struct Entry {
    slot: Slot,
    world: Weak<World>,
    region: Region,
}

#[derive(Default)]
pub(super) struct Grid {
    pub(super) moving: HashSet<WorldPanelId>,
    panels: HashMap<WorldPanelId, Entry>,
    cells: HashMap<Cell, HashSet<WorldPanelId>>,
    nearby: HashMap<Connection, Vec<WorldPanelId>>,
    sweep: Option<Instant>,
}
impl Grid {
    pub fn slots(&self) -> Vec<Slot> {
        self.panels.values().map(|e| Arc::clone(&e.slot)).collect()
    }
    pub fn is_empty(&self) -> bool {
        self.panels.is_empty()
    }
    pub fn expired(&mut self) -> Vec<WorldPanelId> {
        let now = Instant::now();
        if self
            .sweep
            .is_some_and(|last| now.saturating_duration_since(last) < Duration::from_secs(1))
        {
            return Vec::new();
        }
        self.sweep = Some(now);
        self.panels
            .iter()
            .filter_map(|(&id, p)| (p.world.strong_count() == 0).then_some(id))
            .collect()
    }
    fn unindex(&mut self, id: WorldPanelId, region: Region) {
        for cell in region.cells() {
            if let Some(ids) = self.cells.get_mut(&cell) {
                ids.remove(&id);
                if ids.is_empty() {
                    self.cells.remove(&cell);
                }
            }
        }
    }
    fn index(&mut self, id: WorldPanelId, region: Region) {
        for cell in region.cells() {
            self.cells.entry(cell).or_default().insert(id);
        }
    }
    pub fn insert(&mut self, id: WorldPanelId, panel: Panel, region: Region) {
        let world = Weak::clone(&panel.options.world);
        self.panels.insert(
            id,
            Entry {
                slot: Arc::new(Mutex::new(panel)),
                world,
                region,
            },
        );
        self.index(id, region);
    }
    pub fn relocate(&mut self, id: WorldPanelId, region: Region) -> Result<(), Error> {
        let entry = self.panels.get_mut(&id).ok_or(Error::Expired)?;
        if entry.region != region {
            let old = std::mem::replace(&mut entry.region, region);
            self.unindex(id, old);
            self.index(id, region);
        }
        Ok(())
    }
    pub fn remove(&mut self, id: WorldPanelId) -> Option<Slot> {
        self.moving.remove(&id);
        let entry = self.panels.remove(&id)?;
        self.unindex(id, entry.region);
        if self.panels.is_empty() {
            self.nearby.clear();
        }
        Some(entry.slot)
    }
    pub fn get(&self, id: WorldPanelId) -> Option<Slot> {
        self.panels.get(&id).map(|entry| Arc::clone(&entry.slot))
    }
    pub fn candidates(&self, world: Uuid, eye: Point, out: &mut Vec<(WorldPanelId, Slot)>) {
        let cell = (world, cell(eye.x), cell(eye.z));
        for &id in self.cells.get(&cell).into_iter().flatten() {
            if let Some(slot) = self.get(id) {
                out.push((id, slot));
            }
        }
    }
    pub fn nearby(&self, user: Connection) -> Vec<(WorldPanelId, Slot)> {
        self.nearby
            .get(&user)
            .into_iter()
            .flatten()
            .filter_map(|&id| self.get(id).map(|slot| (id, slot)))
            .collect()
    }
    pub fn reconcile(
        &mut self,
        user: Connection,
        visible: &mut [WorldPanelId],
        removed: &mut Vec<Slot>,
    ) {
        visible.sort_unstable();
        if self.nearby.get(&user).is_some_and(|prior| prior == visible) {
            return;
        }
        let mut previous = self.nearby.remove(&user).unwrap_or_default();
        for id in previous.drain(..) {
            if visible.binary_search(&id).is_err()
                && let Some(slot) = self.get(id)
            {
                removed.push(slot);
            }
        }
        if !visible.is_empty() {
            previous.extend_from_slice(visible);
            self.nearby.insert(user, previous);
        }
    }
}
pub(super) fn detach(user: Connection, removed: &mut Vec<Slot>) {
    for slot in removed.drain(..) {
        lock(&slot).detach(user);
    }
}
