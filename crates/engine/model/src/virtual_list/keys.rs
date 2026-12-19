//! Unique typed keys and display names, each stored once in row order.

use crate::EngineError;
use hashbrown::{HashTable, hash_table::Entry};
use std::{
    fmt::{Display, Write},
    hash::{BuildHasher, Hash, RandomState},
};

pub(super) struct RowKeys<K> {
    pub(super) values: Box<[K]>,
    names: Box<str>,
    offsets: Box<[usize]>,
    by_key: HashTable<u32>,
    by_name: HashTable<u32>,
    hash: RandomState,
}

// Store row numbers in both tables. Equality always checks the original value,
// including when different application keys produce the same hash.
fn unique_index<'a, T: Hash + Eq + ?Sized + 'a>(
    count: usize,
    hash: &RandomState,
    at: impl Fn(usize) -> &'a T,
) -> Option<HashTable<u32>> {
    let mut table = HashTable::<u32>::with_capacity(count);
    for row in 0..count {
        let key = at(row);
        let Entry::Vacant(slot) = table.entry(
            hash.hash_one(key),
            |&i| at(i as usize) == key,
            |&i| hash.hash_one(at(i as usize)),
        ) else {
            return None;
        };
        slot.insert(row as u32);
    }
    Some(table)
}

impl<K: Eq + Hash> RowKeys<K> {
    pub(super) fn new(values: Vec<K>) -> Result<Self, EngineError>
    where
        K: Display,
    {
        let hash = RandomState::new();
        let count = values.len();
        // The two open-addressed tables store only compact row numbers.
        if u32::try_from(count).is_err() {
            return Err(EngineError::Layout(
                "list exceeds the 32-bit row index".into(),
            ));
        }
        let by_key = unique_index(count, &hash, |i| &values[i]).ok_or_else(|| {
            EngineError::Layout("list requires unique keys and positive heights".into())
        })?;
        let invalid_name =
            || EngineError::Layout("row keys must have unique, non-empty names".into());
        let mut names = String::with_capacity(count);
        let mut offsets = Vec::with_capacity(count + 1);
        offsets.push(0);
        for key in &values {
            let start = names.len();
            write!(names, "{key}").map_err(|_| invalid_name())?;
            if names.len() == start {
                return Err(invalid_name());
            }
            offsets.push(names.len());
        }
        let by_name = unique_index(count, &hash, |i| &names[offsets[i]..offsets[i + 1]])
            .ok_or_else(invalid_name)?;
        Ok(Self {
            values: values.into_boxed_slice(),
            names: names.into_boxed_str(),
            offsets: offsets.into_boxed_slice(),
            by_key,
            by_name,
            hash,
        })
    }

    pub(super) fn position(&self, key: &K) -> Option<usize> {
        self.by_key
            .find(self.hash.hash_one(key), |&row| {
                &self.values[row as usize] == key
            })
            .map(|&i| i as usize)
    }

    pub(super) fn named(&self, name: &str) -> Option<usize> {
        self.by_name
            .find(self.hash.hash_one(name), |&row| {
                let row = row as usize;
                &self.names[self.offsets[row]..self.offsets[row + 1]] == name
            })
            .map(|&i| i as usize)
    }
}
