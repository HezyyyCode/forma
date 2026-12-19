//! Keyed virtual viewports share their immutable indexes across mounts.
mod keys;
mod rows;

use crate::{EngineError, Node, Size, Style};
use keys::RowKeys;
pub use rows::RowIndex;
use std::{borrow::Borrow, hash::Hash, sync::Arc};

/// The top visible row and its position within a scrolled document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrollAnchor<Key> {
    /// Stable identity of the first visible row.
    pub key: Key,
    /// Pixels already scrolled past within that row.
    pub offset: u16,
}

/// An indexed document shared between independent viewports.
pub struct VirtualList<Key> {
    keys: Arc<RowKeys<Key>>,
    rows: RowIndex,
}
impl<Key> Clone for VirtualList<Key> {
    fn clone(&self) -> Self {
        Self {
            keys: Arc::clone(&self.keys),
            rows: self.rows.clone(),
        }
    }
}
impl<Key: Eq + Hash> VirtualList<Key> {
    /// Index stable keys and positive row heights.
    ///
    /// # Errors
    /// Rejects duplicate keys or display names, empty names and zero heights.
    pub fn new(items: impl IntoIterator<Item = (Key, u16)>) -> Result<Self, EngineError>
    where
        Key: std::fmt::Display,
    {
        let (keys, heights): (Vec<_>, Vec<_>) = items.into_iter().unzip();
        if heights.contains(&0) {
            return Err(EngineError::Layout("zero row height".into()));
        }
        Ok(Self {
            keys: Arc::new(RowKeys::new(keys)?),
            rows: RowIndex::new(heights),
        })
    }
    /// Borrow keys in document order, including rows outside the visible window.
    pub fn keys(&self) -> &[Key] {
        &self.keys.values
    }
    /// Open an independent cursor over the shared index.
    ///
    /// # Errors
    /// Rejects zero height.
    pub fn window(&self, height: u16) -> Result<VirtualWindow<Key>, EngineError> {
        if height == 0 {
            return Err(EngineError::Layout("zero viewport height".into()));
        }
        Ok(VirtualWindow {
            keys: Arc::clone(&self.keys),
            rows: self.rows.clone(),
            scroll: 0,
            height,
        })
    }
    /// Change a row height without rebuilding the key index.
    ///
    /// # Errors
    /// Rejects zero heights and unknown keys.
    pub fn update(&mut self, key: &Key, height: u16) -> Result<(), EngineError> {
        let row = self
            .keys
            .position(key)
            .ok_or_else(|| EngineError::Layout("unknown list key".into()))?;
        if height == 0 {
            return Err(EngineError::Layout("zero row height".into()));
        }
        if self.rows.height(row) != Some(height) {
            self.rows.update(row, height);
        }
        Ok(())
    }
}
/// A lightweight local cursor over a shared virtual document.
pub struct VirtualWindow<Key> {
    keys: Arc<RowKeys<Key>>,
    rows: RowIndex,
    scroll: u64,
    height: u16,
}

impl<Key> Clone for VirtualWindow<Key> {
    fn clone(&self) -> Self {
        Self {
            keys: Arc::clone(&self.keys),
            rows: self.rows.clone(),
            scroll: self.scroll,
            height: self.height,
        }
    }
}

impl<Key: Eq + Hash> VirtualWindow<Key> {
    /// Resolve a target without constructing any row views.
    pub fn seek(&mut self, target: &crate::ScrollTarget) -> bool {
        use crate::ScrollTarget;
        let offset = match target {
            ScrollTarget::Pixels(p) => p[1],
            ScrollTarget::Start => 0,
            ScrollTarget::End => self.maximum(),
            ScrollTarget::Row(name, align) => {
                let Some(i) = self.keys.named(name) else {
                    return false;
                };
                align.offset(
                    self.rows.offset(i).unwrap_or_default(),
                    self.rows.offset(i + 1).unwrap_or_default(),
                    self.scroll,
                    self.height.into(),
                )
            }
            ScrollTarget::Node(..) => return false,
        };
        self.scroll_to(offset);
        true
    }
    /// Resolve coordinates and an anchor for use by a controlled component.
    pub fn position(&self) -> crate::ScrollPosition
    where
        Key: std::fmt::Display,
    {
        crate::ScrollPosition {
            offset: [0, self.scroll],
            anchor: self.anchor_ref().map(|a| ScrollAnchor {
                key: a.key.to_string(),
                offset: a.offset,
            }),
        }
    }
    /// Capture the current row and pixel offset for restoration across lists.
    pub fn anchor(&self) -> Option<ScrollAnchor<Key>>
    where
        Key: Clone,
    {
        self.anchor_ref().map(|anchor| ScrollAnchor {
            key: anchor.key.clone(),
            offset: anchor.offset,
        })
    }

    /// Borrow the first visible key without copying application data.
    pub fn anchor_ref(&self) -> Option<ScrollAnchor<&Key>> {
        let [row] = self.rows.upper_bounds([self.scroll]);
        Some(ScrollAnchor {
            key: self.keys.values.get(row)?,
            offset: (self.scroll - self.rows.offset(row)?) as u16,
        })
    }

    /// Set the pixel offset, clamping to the document extent.
    pub fn scroll_to(&mut self, offset: u64) {
        self.scroll = offset.min(self.maximum());
    }

    /// Return the height of a keyed row without creating its content.
    pub fn row_height(&self, key: &Key) -> Option<u16> {
        self.rows.height(self.keys.position(key)?)
    }

    /// Height of the visible region in logical pixels.
    pub fn viewport_height(&self) -> u16 {
        self.height
    }

    /// Distance in pixels from the document origin to the top of the viewport.
    pub fn scroll_offset(&self) -> u64 {
        self.scroll
    }

    /// Change only the local viewport. The height and key indexes remain shared.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Layout`] for a zero viewport height.
    pub fn resize(&mut self, height: u16) -> Result<(), EngineError> {
        if height == 0 {
            return Err(EngineError::Layout("zero viewport height".into()));
        }
        self.height = height;
        self.scroll_to(self.scroll);
        Ok(())
    }

    /// Look up a retained anchor without parsing user-defined display strings.
    pub fn restore_name(&mut self, name: &str, offset: u16) -> bool {
        let Some(row) = self.keys.named(name) else {
            return false;
        };
        self.reanchor(row, offset);
        true
    }

    /// Visible keys plus a bounded buffer. Offset is relative to the first built row.
    pub fn buffered_rows(&self, buffer: usize) -> (&[Key], i32) {
        let visible = self.rows.visible(self.scroll, self.height.into());
        let start = visible.start.saturating_sub(buffer);
        let end = visible
            .end
            .saturating_add(buffer)
            .min(self.keys.values.len());
        let amount = self.scroll - self.rows.offset(start).unwrap_or_default();
        (
            &self.keys.values[start..end],
            i32::try_from(amount).unwrap_or(i32::MAX),
        )
    }

    /// Borrow the keys of intersecting rows, excluding the buffer.
    pub fn visible_keys(&self) -> &[Key] {
        &self.keys.values[self.rows.visible(self.scroll, self.height.into())]
    }

    /// Whether the document contains this key anywhere.
    pub fn contains(&self, key: &Key) -> bool {
        self.keys.position(key).is_some()
    }

    /// Whether any part of the keyed row intersects the viewport.
    pub fn is_visible(&self, key: &Key) -> bool {
        self.keys.position(key).is_some_and(|row| {
            self.rows
                .visible(self.scroll, self.height.into())
                .contains(&row)
        })
    }

    /// Reveal an adjacent row with the smallest possible scroll. An oversized row
    /// enters at the edge nearest the previous focus.
    pub fn reveal_adjacent(&mut self, key: &Key, forward: bool) -> Option<&Key> {
        let current = self.keys.position(key)?;
        let row = if forward {
            current.checked_add(1)?
        } else {
            current.checked_sub(1)?
        };
        let top = self.rows.offset(row)?;
        let bottom = self.rows.offset(row + 1)?;
        let height = u64::from(self.height);
        let offset = if bottom - top > height {
            if forward { top } else { bottom - height }
        } else {
            self.scroll.clamp(bottom.saturating_sub(height), top)
        };
        self.scroll_to(offset);
        self.keys.values.get(row)
    }

    /// Whether scrolling in the requested direction can change the offset.
    pub fn can_scroll(&self, delta: i32) -> bool {
        (delta < 0 && self.scroll > 0) || (delta > 0 && self.scroll < self.maximum())
    }

    /// Logical document range, independent of the buffered window.
    pub fn scroll_extent(&self) -> crate::ScrollExtent {
        crate::ScrollExtent {
            offset: [0, self.scroll],
            maximum: [0, self.maximum()],
        }
    }

    fn maximum(&self) -> u64 {
        self.rows
            .offset(self.keys.values.len())
            .unwrap_or_default()
            .saturating_sub(self.height.into())
    }

    /// Restore an owned or borrowed anchor from another viewport.
    /// Leave this viewport unchanged if the key is absent.
    pub fn restore(&mut self, anchor: &ScrollAnchor<impl Borrow<Key>>) -> bool {
        let Some(row) = self.keys.position(anchor.key.borrow()) else {
            return false;
        };
        self.reanchor(row, anchor.offset);
        true
    }

    fn reanchor(&mut self, row: usize, offset: u16) {
        if let (Some(start), Some(height)) = (self.rows.offset(row), self.rows.height(row)) {
            self.scroll = (start + u64::from(offset.min(height - 1))).min(self.maximum());
        }
    }

    /// Change a row height and preserve the first visible row when possible.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Layout`] for an unknown key or zero height.
    pub fn update(&mut self, key: &Key, height: u16) -> Result<(), EngineError> {
        let row = self
            .keys
            .position(key)
            .ok_or_else(|| EngineError::Layout("unknown list key".into()))?;
        if height == 0 {
            return Err(EngineError::Layout("zero row height".into()));
        }
        if self.rows.height(row) == Some(height) {
            return Ok(());
        }
        let [first] = self.rows.upper_bounds([self.scroll]);
        let offset = self.scroll - self.rows.offset(first).unwrap_or_default();
        self.rows.update(row, height);
        self.reanchor(first, offset as u16);
        Ok(())
    }

    /// Scroll by a signed pixel distance and return the unconsumed remainder.
    pub fn scroll_by(&mut self, delta: i32) -> i32 {
        let previous = self.scroll;
        self.scroll = previous
            .saturating_add_signed(delta.into())
            .min(self.maximum());
        let consumed = previous.abs_diff(self.scroll) as i64 * i64::from(delta.signum());
        (i64::from(delta) - consumed) as i32
    }

    /// Build an owned node for just the rows intersecting the viewport.
    pub fn viewport<Action>(
        &self,
        name: impl Into<String>,
        mut build: impl FnMut(&Key) -> Node<Action>,
    ) -> Node<Action> {
        let visible = self.rows.visible(self.scroll, self.height.into());
        let start = self.rows.offset(visible.start).unwrap_or_default();
        let mut viewport = Node::new(name).styled(Style {
            height: Size::Px(self.height),
            scroll: [0, (self.scroll - start) as i32],
            ..Style::default()
        });
        viewport.children.reserve(visible.len());
        for row in visible {
            let height = self.rows.height(row).unwrap_or_default();
            let item = build(&self.keys.values[row]);
            viewport.children.push(
                Node::new(
                    crate::NodeId::new(&viewport.key)
                        .child(&item.key)
                        .to_string(),
                )
                .styled(Style {
                    height: Size::Px(height),
                    ..Style::default()
                })
                .child(item),
            );
        }
        viewport
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fmt, hash::Hasher};

    #[derive(Debug, PartialEq, Eq)]
    struct Key(u16, &'static str);
    impl Hash for Key {
        fn hash<H: Hasher>(&self, state: &mut H) {
            state.write_u8(1);
        }
    }
    impl fmt::Display for Key {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.1)
        }
    }

    #[test]
    fn non_clone_keys_survive_hash_collisions_and_utf8_anchor_restoration() {
        let rows = VirtualList::new([
            (Key(1, "一/%"), 10),
            (Key(2, "列表@二"), 25),
            (Key(3, "last"), 20),
        ])
        .unwrap()
        .window(20)
        .unwrap();
        let mut viewport = rows.clone();
        assert!(viewport.restore_name("列表@二", 4));
        assert_eq!(viewport.scroll_offset(), 14);
        let mut restored = rows.clone();
        assert!(restored.restore(&viewport.anchor_ref().unwrap()));
        assert_eq!(restored.scroll_offset(), 14);
        assert_eq!(viewport.anchor_ref().unwrap().key.0, 2);
        assert!(std::ptr::eq(
            viewport.anchor_ref().unwrap().key,
            &rows.visible_keys()[1]
        ));
        assert_eq!(viewport.row_height(&Key(1, "一/%")), Some(10));
        assert!(!viewport.restore_name("列表", 0));
        assert!(!viewport.contains(&Key(5, "missing")));
        viewport.update(&Key(1, "一/%"), 32).unwrap();
        assert_eq!(viewport.scroll_offset(), 36);
        assert_eq!(rows.scroll_offset(), 0);
        assert_eq!(rows.row_height(&Key(1, "一/%")), Some(10));
        assert_eq!(viewport.anchor_ref().unwrap().offset, 4);
    }

    #[test]
    fn typed_keys_and_display_names_must_both_be_unique() {
        assert!(VirtualList::new([(Key(1, "a"), 10), (Key(1, "a"), 12)]).is_err());
        assert!(VirtualList::new([(Key(1, "a"), 10), (Key(2, "a"), 12)]).is_err());
        assert!(VirtualList::new([(Key(0, ""), 10)]).is_err());
        let mut empty = VirtualList::<u8>::new([]).unwrap().window(20).unwrap();
        assert!(empty.anchor_ref().is_none());
        assert!(!empty.restore_name("anything", 0));
    }
}
