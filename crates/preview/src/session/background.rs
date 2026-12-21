//! Parked connections and their deadlines have one owner. Neither an idle
//! connection nor a visual animation participates in the foreground clock.
use super::Connection;
use crate::{PreviewApp, PreviewContext, PreviewEnvironment, PreviewState};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

pub(super) struct Background<A: PreviewApp> {
    players: BTreeMap<usize, Connection<A>>,
    deadlines: BTreeSet<(Duration, usize)>,
    observers: BTreeSet<usize>,
}

impl<A: PreviewApp> Background<A> {
    pub(super) fn new() -> Self {
        Self {
            players: BTreeMap::new(),
            deadlines: BTreeSet::new(),
            observers: BTreeSet::new(),
        }
    }

    pub(super) fn first_slot(&self) -> Option<usize> {
        self.players.keys().next().copied()
    }
    pub(super) fn next_due(&self) -> Option<Duration> {
        self.deadlines.first().map(|&(due, _)| due)
    }

    pub(super) fn remove(&mut self, slot: usize) -> Option<Connection<A>> {
        let mut player = self.players.remove(&slot)?;
        self.observers.remove(&slot);
        if let Some(deadline) = player.deadline.take() {
            self.deadlines.remove(&(deadline, slot));
        }
        Some(player)
    }

    pub(super) fn insert(
        &mut self,
        slot: usize,
        player: Connection<A>,
        shared: &A::Shared,
        now: Duration,
    ) {
        self.players.insert(slot, player);
        self.schedule(slot, shared, now);
    }

    fn schedule(&mut self, slot: usize, shared: &A::Shared, now: Duration) {
        let Some(player) = self.players.get_mut(&slot) else {
            return;
        };
        let observed = Cell::new(false);
        let timing = player.local.timing(PreviewContext {
            observed: Some(&observed),
            now,
            ..player.context(shared)
        });
        if observed.get() {
            self.observers.insert(slot);
        } else {
            self.observers.remove(&slot);
        }
        if let Some(old) = player.deadline.take() {
            self.deadlines.remove(&(old, slot));
        }
        if let Some(due) = timing.local_deadline {
            player.deadline = Some(due);
            self.deadlines.insert((due, slot));
        }
    }

    pub(super) fn shared_changed(&mut self, shared: &A::Shared, now: Duration) {
        for slot in std::mem::take(&mut self.observers) {
            self.schedule(slot, shared, now);
        }
    }

    pub(super) fn set_environment(
        &mut self,
        environment: PreviewEnvironment,
        shared: &A::Shared,
        now: Duration,
    ) {
        for player in self.players.values_mut() {
            player.local.set_environment(environment);
        }
        for slot in self.players.keys().copied().collect::<Vec<_>>() {
            self.schedule(slot, shared, now);
        }
    }

    pub(super) fn advance(&mut self, now: Duration, shared: &mut A::Shared) -> bool {
        // Reschedule after the batch so a zero-delay task runs at most once per step.
        let mut due = Vec::new();
        let mut changed = false;
        while let Some(&(when, slot)) = self.deadlines.first() {
            if when > now {
                break;
            }
            self.deadlines.pop_first();
            let Some(player) = self.players.get_mut(&slot) else {
                continue;
            };
            let window = player.window();
            player.resume(shared, now);
            changed |= player.advance(now, shared);
            if player.window() != window {
                player.frame = None;
            }
            changed |= player.suspend(shared);
            due.push(slot);
        }
        if changed {
            for slot in &due {
                self.observers.remove(slot);
            }
            self.shared_changed(shared, now);
        }
        for slot in due {
            self.schedule(slot, shared, now);
        }
        changed
    }
}
