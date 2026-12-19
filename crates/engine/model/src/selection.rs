//! Stable selection independent of materialized rows or input devices.
use std::{collections::HashSet, hash::Hash};
/// Number of keys a selection may contain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    /// Select one key.
    Single,
    /// Toggle keys and extend ranges.
    Multiple,
}
/// A user gesture or application request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionChange<K> {
    /// Replace the selection and its range anchor.
    Select(K),
    /// Toggle a single key.
    Toggle(K),
    /// Select the inclusive interval from the last anchor.
    Extend(K),
    /// Remove all selected keys and the anchor.
    Clear,
}
/// Application-owned keyed selection. Use the complete document order for ranges.
#[derive(Debug, Clone)]
pub struct Selection<K> {
    mode: SelectionMode,
    keys: HashSet<K>,
    anchor: Option<K>,
}
impl<K: Eq + Hash + Clone> Selection<K> {
    /// Start with no selected rows.
    pub fn new(mode: SelectionMode) -> Self {
        Self {
            mode,
            keys: HashSet::new(),
            anchor: None,
        }
    }
    /// Whether this key should be marked selected.
    pub fn contains(&self, key: &K) -> bool {
        self.keys.contains(key)
    }
    /// Borrow selected keys in unspecified order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &K> {
        self.keys.iter()
    }
    /// Interpret a pointer or keyboard selection gesture.
    pub fn activate(&mut self, key: K, shift: bool, order: &[K]) {
        self.apply(
            match (self.mode, shift) {
                (SelectionMode::Single, _) => SelectionChange::Select(key),
                (_, true) => SelectionChange::Extend(key),
                _ => SelectionChange::Toggle(key),
            },
            order,
        );
    }
    /// Apply a change. A missing range anchor starts a new selection.
    pub fn apply(&mut self, change: SelectionChange<K>, order: &[K]) {
        let key = match change {
            SelectionChange::Clear => {
                self.keys.clear();
                self.anchor = None;
                return;
            }
            SelectionChange::Toggle(key) => {
                if self.keys.remove(&key) {
                    self.anchor = Some(key);
                    return;
                }
                if self.mode == SelectionMode::Multiple {
                    self.anchor = Some(key.clone());
                    self.keys.insert(key);
                    return;
                }
                key
            }
            SelectionChange::Extend(key) if self.mode == SelectionMode::Multiple => {
                if let Some(anchor) = &self.anchor
                    && let Some(a) = order.iter().position(|k| k == anchor)
                    && let Some(b) = order.iter().position(|k| k == &key)
                {
                    self.keys.clear();
                    self.keys.extend(order[a.min(b)..=a.max(b)].iter().cloned());
                    return;
                }
                key
            }
            SelectionChange::Select(key) | SelectionChange::Extend(key) => key,
        };
        self.keys.clear();
        self.anchor = Some(key.clone());
        self.keys.insert(key);
    }
    /// Drop deleted items without depending on the visible window.
    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        self.keys.retain(|k| keep(k));
        if self.anchor.as_ref().is_some_and(|a| !keep(a)) {
            self.anchor = None;
        }
    }
}
