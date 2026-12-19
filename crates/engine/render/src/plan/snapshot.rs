//! Copy-on-write storage for retained layer states and paint fragments.
use std::{
    ops::{Index, IndexMut},
    sync::Arc,
};

// Keep a single edit local, even when the control has anchored descendants
// at the other end of the paint order.
const PAGE: usize = 32;

#[derive(Debug, Clone)]
pub(crate) struct Snapshot<T> {
    pages: Arc<[Arc<[T]>]>,
}

impl<T> From<Vec<T>> for Snapshot<T> {
    fn from(items: Vec<T>) -> Self {
        let mut items = items.into_iter();
        let pages = (0..items.len().div_ceil(PAGE))
            .map(|_| items.by_ref().take(PAGE).collect())
            .collect();
        Self { pages }
    }
}

impl<T> Snapshot<T> {
    pub fn len(&self) -> usize {
        self.pages
            .split_last()
            .map_or(0, |(last, full)| full.len() * PAGE + last.len())
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.pages.iter().flat_map(|page| page.iter())
    }
}

impl<T> Index<usize> for Snapshot<T> {
    type Output = T;

    fn index(&self, index: usize) -> &T {
        &self.pages[index / PAGE][index % PAGE]
    }
}

impl<T: Clone> IndexMut<usize> for Snapshot<T> {
    fn index_mut(&mut self, index: usize) -> &mut T {
        let page = &mut Arc::make_mut(&mut self.pages)[index / PAGE];
        &mut Arc::make_mut(page)[index % PAGE]
    }
}
