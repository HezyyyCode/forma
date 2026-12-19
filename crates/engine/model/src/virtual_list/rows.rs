//! Fenwick tree for pixel offsets and visible row ranges.
use std::{ops::Range, sync::Arc};

// One shared viewport update copies the page table and only the pages
// touched by the Fenwick update, even when the list has millions of rows.
const PAGE: usize = 256;

/// A copy-on-write index of cumulative row heights for pixel-based lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowIndex {
    pages: Arc<[Arc<[u64]>]>,
    len: usize,
}

impl RowIndex {
    /// Build the index from row heights in document order.
    pub fn new(heights: impl IntoIterator<Item = u16>) -> Self {
        let mut sums: Vec<_> = std::iter::once(0)
            .chain(heights.into_iter().map(u64::from))
            .collect();
        for index in 1..sums.len() {
            let parent = index + index.isolate_lowest_one();
            if parent < sums.len() {
                sums[parent] += sums[index];
            }
        }
        Self {
            len: sums.len(),
            pages: sums.chunks(PAGE).map(Arc::from).collect(),
        }
    }

    fn sum(&self, index: usize) -> u64 {
        self.pages[index / PAGE][index % PAGE]
    }

    pub(super) fn upper_bounds<const COUNT: usize>(&self, offsets: [u64; COUNT]) -> [usize; COUNT] {
        let mut step = self.len.next_power_of_two() >> 1;
        let mut indices = [0; COUNT];
        let mut sums = [0; COUNT];
        while step > 0 {
            for bound in 0..COUNT {
                let next = indices[bound] + step;
                if next < self.len && sums[bound] + self.sum(next) <= offsets[bound] {
                    sums[bound] += self.sum(next);
                    indices[bound] = next;
                }
            }
            step >>= 1;
        }
        indices
    }

    /// Return the half-open row range intersecting a pixel interval.
    pub fn visible(&self, scroll: u64, height: u32) -> Range<usize> {
        if height == 0 {
            let [first] = self.upper_bounds([scroll]);
            first..first
        } else {
            let [first, last] =
                self.upper_bounds([scroll, scroll.saturating_add(u64::from(height - 1))]);
            first..(last + 1).min(self.len - 1)
        }
    }

    /// Return the vertical position before a row, including the end of the document.
    pub fn offset(&self, mut row: usize) -> Option<u64> {
        if row >= self.len {
            return None;
        }
        let mut total = 0;
        while row > 0 {
            total += self.sum(row);
            row &= row - 1;
        }
        Some(total)
    }

    /// Look up one row's height, returning `None` outside the document.
    pub fn height(&self, row: usize) -> Option<u16> {
        if row >= self.len - 1 {
            return None;
        }
        let index = row + 1;
        let parent = index & (index - 1);
        let mut value = self.sum(index);
        let mut child = row;
        while child > parent {
            value -= self.sum(child);
            child &= child - 1;
        }
        Some(value as u16)
    }

    /// Replace one height and return its previous value if the row exists.
    pub fn update(&mut self, row: usize, height: u16) -> Option<u16> {
        let previous = self.height(row)?;
        if previous == height {
            return Some(previous);
        }
        let pages = Arc::make_mut(&mut self.pages);
        let mut index = row + 1;
        while index < self.len {
            let value = &mut Arc::make_mut(&mut pages[index / PAGE])[index % PAGE];
            *value = *value - u64::from(previous) + u64::from(height);
            index += index.isolate_lowest_one();
        }
        Some(previous)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_updates_keep_other_pages_and_snapshots_intact() {
        let mut heights: Vec<u16> = (0..(PAGE * 8 + 3)).map(|i| 1 + (i % 29) as u16).collect();
        let original = RowIndex::new(heights.iter().copied());
        let mut edited = original.clone();
        assert_eq!(edited.update(0, heights[0]), Some(heights[0]));
        assert!(Arc::ptr_eq(&edited.pages, &original.pages));
        assert_eq!(edited.update(0, 53), Some(heights[0]));
        heights[0] = 53;
        assert!(Arc::ptr_eq(&edited.pages[3], &original.pages[3]));
        assert!(!Arc::ptr_eq(&edited.pages[0], &original.pages[0]));
        for row in [
            PAGE - 1,
            PAGE,
            PAGE * 2 - 1,
            PAGE * 6 + 2,
            heights.len() - 1,
        ] {
            assert_eq!(edited.update(row, 7), Some(heights[row]));
            heights[row] = 7;
        }
        let mut offset = 0;
        for (row, &height) in heights.iter().enumerate() {
            assert_eq!(original.height(row), Some(1 + (row % 29) as u16));
            assert_eq!(edited.height(row), Some(height));
            assert_eq!(edited.offset(row), Some(offset));
            assert_eq!(edited.visible(offset, u32::from(height)), row..row + 1);
            offset += u64::from(height);
        }
        assert_eq!(edited.offset(heights.len()), Some(offset));
        assert_eq!(edited.visible(offset, 10), heights.len()..heights.len());
        assert_eq!(edited.update(heights.len(), 10), None);
        assert_eq!(edited.height(usize::MAX), None);
    }
}
