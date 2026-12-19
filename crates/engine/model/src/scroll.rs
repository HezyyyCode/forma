//! Logical targets are resolved against the current document, never a stale frame.
use crate::{NodeId, ScrollPosition};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Display,
};

/// Placement of a row or control in its viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAlign {
    /// Leading edge.
    Start,
    /// Center of the visible area.
    Center,
    /// Trailing edge.
    End,
    /// Move only far enough to reveal the target.
    Nearest,
}
impl ScrollAlign {
    /// Resolve a half-open document interval.
    pub fn offset(self, start: u64, end: u64, current: u64, size: u64) -> u64 {
        let last = end.saturating_sub(size);
        match self {
            Self::Start => start,
            Self::Center => {
                ((u128::from(start) + u128::from(end)).saturating_sub(size.into()) / 2) as u64
            }
            Self::End => last,
            Self::Nearest => current.clamp(start.min(last), start.max(last)),
        }
    }
}
/// Destination of a programmatic scroll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScrollTarget {
    /// Absolute document coordinates.
    Pixels([u64; 2]),
    /// Beginning of the document.
    Start,
    /// End of the document.
    End,
    /// Stable virtual row name.
    Row(String, ScrollAlign),
    /// Qualified child path.
    Node(NodeId, ScrollAlign),
}
impl From<[u64; 2]> for ScrollTarget {
    fn from(p: [u64; 2]) -> Self {
        Self::Pixels(p)
    }
}
impl ScrollTarget {
    /// Locate a keyed virtual row.
    pub fn row(key: impl Display, align: ScrollAlign) -> Self {
        Self::Row(key.to_string(), align)
    }
    /// Reveal a child in an ordinary container.
    pub fn node(key: &NodeId, align: ScrollAlign) -> Self {
        Self::Node(key.clone(), align)
    }
}
/// Automatic behavior on document growth.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScrollFollow {
    /// Preserve the current position.
    #[default]
    None,
    /// Stay at the end when already there.
    End,
}
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScrollOp {
    To(ScrollTarget),
    By([i32; 2]),
}
/// Single direction of a linked scrollbar or indicator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Left to right.
    Horizontal,
    /// Top to bottom.
    Vertical,
}
impl Axis {
    /// Index in a horizontal, vertical coordinate pair.
    pub const fn index(self) -> usize {
        match self {
            Self::Horizontal => 0,
            Self::Vertical => 1,
        }
    }
}
/// Published geometry and routing for one document with linked scrollbars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollMetrics {
    /// Current document position and limits.
    pub extent: crate::ScrollExtent,
    /// Width and height of the visible area.
    pub visible: [i32; 2],
    /// Active responsive document binding.
    pub route: usize,
    /// Offset at pointer capture. Replaced on every drag start, local to this mount.
    pub drag_origin: Option<[u64; 2]>,
}
/// Published coordinates and queued requests for one presentation.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Viewports {
    #[doc(hidden)]
    pub bars: BTreeMap<NodeId, ScrollMetrics>,
    positions: BTreeMap<NodeId, ScrollPosition>,
    #[doc(hidden)]
    pub commands: BTreeMap<NodeId, Vec<(u64, ScrollOp)>>,
    #[doc(hidden)]
    pub at_end: BTreeSet<NodeId>,
}
impl Viewports {
    /// Empty viewport state.
    pub fn new() -> Self {
        Self::default()
    }
    /// Supply a resolved position.
    pub fn insert(&mut self, key: NodeId, position: ScrollPosition) {
        self.positions.insert(key, position);
    }
    #[doc(hidden)]
    pub fn remove(&mut self, key: &NodeId) {
        self.positions.remove(key);
        self.at_end.remove(key);
    }
    #[doc(hidden)]
    pub fn get_mut(&mut self, key: &str) -> Option<&mut ScrollPosition> {
        self.positions.get_mut(key)
    }
}
impl std::ops::Deref for Viewports {
    type Target = BTreeMap<NodeId, ScrollPosition>;
    fn deref(&self) -> &Self::Target {
        &self.positions
    }
}
