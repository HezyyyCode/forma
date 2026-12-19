//! Spacing, sizing and placement, including scroll-linked geometry.

use super::Node;
use crate::{Gap, Insets, Overflow, Position, ScrollAxis, Size};
use serde::{Deserialize, Serialize};

/// How a linked thumb uses the space allocated along one axis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThumbAxis {
    /// Keep the allocated size and position.
    #[default]
    Fixed,
    /// Keep the allocated size and move by at most this many pixels.
    Travel(u16),
    /// Treat the allocated size as a track and scale the thumb to the visible fraction.
    Proportional {
        /// Minimum thumb length, capped by the track.
        min: u16,
        /// Optional maximum thumb length.
        max: Option<u16>,
    },
}

impl ThumbAxis {
    /// Proportional sizing with a minimum length in logical pixels.
    pub const fn proportional(min: u16) -> Self {
        Self::Proportional { min, max: None }
    }

    /// Resolve the drawn length and available movement in pixels.
    pub fn geometry(self, allocated: u16, visible: u64, maximum: u64) -> (u16, u16) {
        match self {
            Self::Fixed => (allocated, 0),
            Self::Travel(pixels) => (allocated, pixels),
            Self::Proportional { min, max } => {
                let page = u128::from(visible.max(1));
                let natural = u128::from(allocated) * page / (page + u128::from(maximum));
                let min = min.min(allocated);
                let max = max.unwrap_or(allocated).clamp(min, allocated);
                let length = (natural as u16).clamp(min, max);
                (length, allocated - length)
            }
        }
    }
}

/// A scroll-linked drawing. Both axes are independent, including on minimaps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollThumb {
    /// Path of the scroll region that drives the thumb.
    pub viewport: String,
    /// Horizontal and vertical sizing and travel rules.
    pub axes: [ThumbAxis; 2],
}

/// A controller bound to a viewport. The same sizing rule drives painting and input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrollTrack {
    /// Full viewport path.
    pub viewport: crate::NodeId,
    /// Axis controlled by this track.
    pub axis: crate::Axis,
    /// Rule used by the thumb along the track.
    pub thumb: ThumbAxis,
}

impl<A> Node<A> {
    /// Choose the layout used to arrange this view’s children.
    pub fn layout(mut self, layout: crate::Layout) -> Self {
        self.style.layout = layout;
        self
    }

    /// Set inner spacing with a uniform pixel value or explicit [`Insets`].
    pub fn padding(mut self, insets: impl Into<Insets>) -> Self {
        self.style.padding = insets.into();
        self
    }

    /// Set horizontal and vertical padding independently.
    pub fn padding_xy(self, horizontal: u16, vertical: u16) -> Self {
        self.padding(Insets::xy(horizontal, vertical))
    }

    /// Set outer spacing with a uniform pixel value or explicit [`Insets`].
    pub fn margin(mut self, insets: impl Into<Insets>) -> Self {
        self.style.margin = insets.into();
        self
    }

    /// Space children uniformly in pixels or pass a [`Gap`] for independent axes.
    pub fn gap(mut self, gap: impl Into<Gap>) -> Self {
        self.style.gap = gap.into();
        self
    }

    /// Set the width in logical pixels or use a layout constraint such as [`Size::Fr`].
    pub fn width(mut self, width: impl Into<Size>) -> Self {
        self.style.width = width.into();
        self
    }

    /// Set the height in logical pixels or use a layout constraint such as [`Size::Percent`].
    pub fn height(mut self, height: impl Into<Size>) -> Self {
        self.style.height = height.into();
        self
    }

    /// Set both dimensions, mixing logical pixels and layout constraints as needed.
    pub fn size(self, width: impl Into<Size>, height: impl Into<Size>) -> Self {
        self.width(width).height(height)
    }

    /// Set the flex weight for distributing extra space along the main axis.
    pub fn grow(mut self, weight: u16) -> Self {
        self.style.constraints.grow = weight;
        self
    }

    /// Set the flex shrink weight. Zero preserves the requested size.
    pub fn shrink(mut self, weight: u16) -> Self {
        self.style.constraints.shrink = weight;
        self
    }

    /// Set the placement rule in the parent layout.
    pub fn position(mut self, position: Position) -> Self {
        self.style.position = position;
        self
    }

    /// Place this view at an absolute offset in its parent's scrolling content.
    pub fn at(self, x: i16, y: i16) -> Self {
        self.position(Position::Absolute(x, y))
    }

    /// Set cross-axis alignment in a flex layout or horizontal alignment in a stack.
    pub fn align(mut self, align: crate::Align) -> Self {
        self.style.align = align;
        self
    }

    /// Set main-axis alignment in a flex layout or vertical alignment in a stack.
    pub fn justify(mut self, justify: crate::Align) -> Self {
        self.style.justify = justify;
        self
    }

    /// Choose how content extending beyond the inner bounds is handled.
    pub fn overflow(mut self, overflow: Overflow) -> Self {
        self.style.overflow = overflow;
        self
    }

    /// Clip and scroll children along the chosen axes on a canvas or fixed world panel.
    pub fn scrollable(mut self, axis: ScrollAxis) -> Self {
        self.style.overflow = Overflow::Scroll(axis);
        self.dynamic()
    }

    /// Set the initial content offset in logical pixels. Scrollable axes clamp it to their extent.
    pub fn scroll_offset(mut self, x: i32, y: i32) -> Self {
        self.style.scroll = [x, y];
        self
    }

    /// Link a drawing to a viewport. Rules are ordered horizontally, then vertically.
    pub fn scroll_thumb(mut self, viewport: impl Into<String>, axes: [ThumbAxis; 2]) -> Self {
        self.scroll_mut().thumb = Some(ScrollThumb {
            viewport: viewport.into(),
            axes,
        });
        self.dynamic()
    }
}

impl<A> Node<A> {
    /// Set how the viewport follows wheel and keyboard input.
    pub fn scroll_behavior(mut self, behavior: crate::ScrollBehavior) -> Self {
        self.scroll_mut().behavior = Some(behavior);
        self
    }
}
