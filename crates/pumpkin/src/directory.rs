//! Bounded lookup of immutable values still held by live mounts and surfaces.
//! A fingerprint chooses a small bucket. Only the caller can decide equality.
use crate::lock;
use rustc_hash::FxHashMap;
use std::sync::{Arc, Mutex, Weak};

const WAYS: usize = 4;
const SHARDS: usize = 16;
type Shard<T> = Mutex<FxHashMap<usize, Vec<Weak<T>>>>;

pub(crate) struct Directory<T, const BUCKETS: usize> {
    shards: [Shard<T>; SHARDS],
}

impl<T, const BUCKETS: usize> Default for Directory<T, BUCKETS> {
    fn default() -> Self {
        Self {
            shards: Default::default(),
        }
    }
}

impl<T, const BUCKETS: usize> Directory<T, BUCKETS> {
    pub(crate) fn get(&self, fingerprint: usize, matches: impl Fn(&T) -> bool) -> Option<Arc<T>> {
        let id = fingerprint % BUCKETS;
        lock(&self.shards[id % SHARDS])
            .get(&id)?
            .iter()
            .rev()
            .filter_map(Weak::upgrade)
            .find(|entry| matches(entry))
    }

    // The candidate is built outside the lock. Recheck inside so concurrent
    // publishers always agree on which live value to use.
    pub(crate) fn intern(
        &self,
        fingerprint: usize,
        candidate: T,
        same: impl Fn(&T, &T) -> bool,
    ) -> Arc<T> {
        let id = fingerprint % BUCKETS;
        let mut map = lock(&self.shards[id % SHARDS]);
        let bucket = map.entry(id).or_default();
        bucket.retain(|weak| weak.strong_count() > 0);
        for entry in bucket.iter().rev().filter_map(Weak::upgrade) {
            if same(&entry, &candidate) {
                return entry;
            }
        }
        let entry = Arc::new(candidate);
        if bucket.len() == WAYS {
            bucket.remove(0);
        }
        bucket.push(Arc::downgrade(&entry));
        entry
    }

    pub(crate) fn clear(&self) {
        for shard in &self.shards {
            lock(shard).clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collisions_and_eviction_preserve_live_values_and_release_unused_ones() {
        let directory = Directory::<usize, 1>::default();
        let share = |n| directory.intern(0, n, usize::eq);
        let entries: Vec<_> = (0..=WAYS).map(share).collect();
        assert_eq!(*entries[0], 0);
        assert!(directory.get(0, |v| *v == 0).is_none());
        assert!(Arc::ptr_eq(&entries[1], &share(1)));
        drop(entries);
        assert!(directory.get(0, |_| true).is_none());
    }
}
