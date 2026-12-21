use crate::{Corners, Font, Gap, Gradient, Insets, Rgba, ZLayer};
use serde::{Deserialize, Serialize};

/// How layout determines a dimension or grid track.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Size {
    /// Let the parent layout and natural content size determine the length.
    #[default]
    Auto,
    /// Use a fixed number of logical pixels.
    Px(u16),
    /// Take a percentage of the available length.
    Percent(u8),
    /// Hundredths of a percent of the allocated length, rounded to a pixel.
    BasisPoints(u16),
    /// Claim a weighted share of remaining space.
    Fr(u16),
    /// Measure using the smallest intrinsic content size.
    MinContent,
    /// Measure using the preferred intrinsic content size.
    MaxContent,
    /// Cap the natural content size at the given pixel length.
    Fit(u16),
    /// Combine a lower bound with a fixed, flexible or intrinsic upper limit.
    MinMax {
        /// Minimum length in pixels.
        min: u16,
        /// How the track can grow beyond the minimum.
        max: TrackLimit,
    },
}

impl From<u16> for Size {
    fn from(pixels: u16) -> Self {
        Self::Px(pixels)
    }
}

/// Upper sizing rule for a [`Size::MinMax`] track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackLimit {
    /// Limit the track to this many pixels.
    Px(u16),
    /// Distribute free space using this weight.
    Fr(u16),
    /// Grow to the preferred content size.
    MaxContent,
}

/// A rectangular span in a [`Layout::Template`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GridArea {
    /// Zero-based starting column.
    pub column: u16,
    /// Zero-based starting row.
    pub row: u16,
    /// Number of columns occupied.
    pub columns: u16,
    /// Number of rows occupied.
    pub rows: u16,
}

/// Arrangement of a node's in-flow children.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    /// Place children along the horizontal axis.
    Row,
    /// Place children along the vertical axis.
    #[default]
    Column,
    /// Wrap children onto additional lines.
    Flow,
    /// Place children in a common area, allowing overlap.
    Stack,
    /// Arrange children in the specified column tracks.
    Grid(Vec<Size>),
    /// Assign named children to explicit grid areas.
    Template {
        /// Track sizes in column order.
        columns: Vec<Size>,
        /// Child keys mapped to occupied cells.
        areas: std::collections::BTreeMap<String, GridArea>,
    },
    /// Fit as many columns as possible with the given minimum width.
    AutoGrid(u16),
    /// Look up a host-registered layout by name.
    Custom(String),
}

/// How a container distributes free space or aligns its children.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    /// Expand eligible children to fill available space.
    #[default]
    Stretch,
    /// Pack toward the start of the axis.
    Start,
    /// Center within the available space.
    Center,
    /// Pack toward the end of the axis.
    End,
    /// Distribute surplus space between adjacent children.
    SpaceBetween,
    /// Line up text baselines.
    Baseline,
}

/// Preferred placement relative to an anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    /// Above the target.
    Top,
    /// Below the target.
    Bottom,
    /// Before the target in inline order.
    Start,
    /// After the target in inline order.
    End,
    /// To the left of the target.
    Left,
    /// To the right of the target.
    Right,
}

/// Reference bounds used when placing an anchored child.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Boundary {
    /// Constrain placement to the parent.
    Parent,
    /// Allow placement across the full canvas.
    Canvas,
}

/// How a child obtains its origin and participates in layout.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Position {
    /// Use the slot assigned by the parent.
    #[default]
    Flow,
    /// Offset the assigned slot without moving siblings.
    Relative(i16, i16),
    /// Place at a parent-relative offset outside normal flow.
    Absolute(i16, i16),
    /// Keep a parent-relative position when the parent scrolls.
    Fixed(i16, i16),
    /// Pin the child at the specified top inset while scrolling.
    StickyTop(u16),
    /// Occupy the measured box of a direct, in-flow sibling. This node
    /// takes no space and follows scrolling along with the sibling.
    Cover {
        /// Qualified key of a flow or relatively positioned sibling.
        target: String,
    },
    /// Place the child relative to another node.
    Anchor {
        /// Key of the reference node.
        target: String,
        /// Preferred edge of the reference node.
        side: Side,
        /// Separation from the target in pixels.
        gap: u16,
        /// Region within which placement is resolved.
        boundary: Boundary,
    },
}

/// Directions in which a viewport can scroll.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScrollAxis {
    /// Allow changes to the vertical offset.
    #[default]
    Vertical,
    /// Allow changes to the horizontal offset.
    Horizontal,
    /// Allow movement along both axes.
    Both,
}

/// How a container handles children beyond its bounds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Overflow {
    /// Allow content to extend beyond the box.
    Visible,
    /// Clip children to the box.
    #[default]
    Clip,
    /// Clip content and move it along the selected axes.
    Scroll(ScrollAxis),
}

/// Paint drawn behind a node's content.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Background {
    /// Fill with a single color and opacity.
    Solid(Rgba),
    /// Interpolate between color stops.
    Gradient(Gradient),
    /// Fit artwork into the box independently of content measurement.
    Image(crate::ImageSpec),
}

impl Background {
    /// Create an opaque background from packed RGB.
    pub const fn solid(rgb: u32) -> Self {
        Self::Solid(Rgba::rgb(rgb))
    }

    /// Create a background from packed RGB and an alpha byte.
    pub const fn rgba(rgb: u32, alpha: u8) -> Self {
        Self::Solid(Rgba::rgba(rgb, alpha))
    }

    /// Replace solid RGB or image tint while leaving gradients unchanged.
    pub fn tint(&mut self, rgb: u32) {
        let rgb = rgb & 0xff_ffff;
        match self {
            Self::Solid(c) => *c = Rgba::rgba(rgb, c.alpha()),
            Self::Image(spec) => spec.tint = rgb,

            Self::Gradient(_) => {}
        }
    }
}

/// A uniform outline around a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Border {
    /// Thickness in logical pixels.
    pub width: u16,
    /// Outline color including opacity.
    pub color: Rgba,
}

/// A colored silhouette offset from the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Shadow {
    /// Horizontal and vertical displacement in logical pixels.
    pub offset: [i16; 2],
    /// Shadow color including opacity.
    pub color: Rgba,
}

/// Limits and flex weights applied when allocating a child.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Constraints {
    /// Smallest permitted width in pixels.
    pub min_width: u16,
    /// Optional upper bound on width in pixels.
    pub max_width: Option<u16>,
    /// Smallest permitted height in pixels.
    pub min_height: u16,
    /// Optional upper bound on height in pixels.
    pub max_height: Option<u16>,
    /// Width and height proportions, both nonzero.
    pub aspect_ratio: Option<(u16, u16)>,
    /// Relative weight for distributing extra space.
    pub grow: u16,
    /// Relative weight for absorbing a space deficit.
    pub shrink: u16,
}

/// Decoration applied to a node's box.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    /// Projection of the background alone, independent of child layout.
    pub background_viewport: crate::ViewportFit,
    /// Optional fill painted beneath the content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
    /// Radius at each corner of the box.
    pub corners: Corners,
    /// Optional outline around the box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    /// Optional silhouette behind the box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
}

/// Layout, appearance and typography for one [`crate::Node`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Style {
    /// Alignment supplied by overlay placement.
    pub viewport_anchor: crate::Anchor,
    /// Arrangement of the node's children.
    pub layout: Layout,
    /// Requested horizontal size.
    pub width: Size,
    /// Requested vertical size.
    pub height: Size,
    /// Size limits, aspect ratio and flex weights.
    pub constraints: Constraints,
    /// Space outside the decorated box.
    pub margin: Insets,
    /// Space between the box edge and its content.
    pub padding: Insets,
    /// Separation between neighboring children.
    pub gap: Gap,
    /// Alignment across the layout's main direction.
    pub align: Align,
    /// Distribution along the layout's main direction.
    pub justify: Align,
    /// Placement within or relative to the parent.
    pub position: Position,
    /// Policy for content outside the box.
    pub overflow: Overflow,
    /// Requested horizontal and vertical scroll offsets in logical pixels.
    pub scroll: [i32; 2],
    /// Ordering offset within a stacking band.
    pub layer: i16,
    /// Explicit stacking band, if set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub z_layer: Option<ZLayer>,
    /// Number of grid columns occupied.
    pub span: u16,
    /// Number of grid rows occupied.
    pub row_span: u16,
    /// Fill, border, corner and shadow settings.
    pub appearance: Appearance,
    /// Optional inline direction override, inherited when composed.
    pub direction: Option<crate::LayoutDirection>,
    /// Text defaults used when a run has no override.
    pub typography: Typography,
}

impl Style {
    /// The allocated content area after logical padding and inline direction.
    pub fn content_rect(&self, bounds: crate::Rect) -> crate::Rect {
        let leading = if self.direction.is_some_and(crate::LayoutDirection::is_rtl) {
            self.padding.right
        } else {
            self.padding.left
        };
        crate::Rect::new(
            bounds.left + i32::from(leading),
            bounds.top + i32::from(self.padding.top),
            (bounds.width - self.padding.horizontal()).max(0),
            (bounds.height - self.padding.vertical()).max(0),
        )
    }

    /// Whether this node occupies space in the parent's normal layout.
    pub fn in_flow(&self) -> bool {
        matches!(
            self.position,
            Position::Flow | Position::Relative(..) | Position::StickyTop(_)
        )
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
/// Horizontal placement of text within a line.
pub enum TextAlign {
    /// Align with the leading edge.
    #[default]
    Start,
    /// Center each line.
    Center,
    /// Align with the trailing edge.
    End,
    /// Distribute whitespace to fill the line.
    Justify,
}

/// Font, metrics and decoration defaults for a paragraph.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Typography {
    /// Client font or baked font selection.
    pub font: Font,
    /// Requested font size in logical pixels.
    pub size: u16,
    /// Vertical advance between lines in logical pixels.
    pub line_height: u16,
    /// Numeric font weight, with 400 as the default.
    pub weight: u16,
    /// Request slanted glyphs.
    pub italic: bool,
    /// Draw a line below the text.
    pub underline: bool,
    /// Draw a line through the text.
    pub strikethrough: bool,
    /// Extra spacing between glyphs in logical pixels.
    pub tracking: i16,
    /// Base direction override. By default the shaping engine detects the text direction.
    pub direction: Option<crate::LayoutDirection>,
    /// Horizontal alignment of each line.
    pub align: TextAlign,
    /// Optional limit on the number of displayed lines.
    pub max_lines: Option<u16>,
}

impl Default for Typography {
    fn default() -> Self {
        Self {
            font: Font::default(),
            size: 15,
            line_height: 20,
            weight: 400,
            italic: false,
            underline: false,
            strikethrough: false,
            tracking: 0,
            direction: None,
            align: TextAlign::Start,
            max_lines: None,
        }
    }
}
