//! Fills, gradients and stroke parameters shared by vector commands.
use super::Fx;
use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
/// How a path's contours determine its interior.
pub enum FillRule {
    /// Fill where the signed winding count is nonzero.
    #[default]
    NonZero,
    /// Fill where a ray crosses an odd number of edges.
    EvenOdd,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
/// Shape drawn at an open stroke endpoint.
pub enum LineCap {
    /// End exactly at the endpoint.
    #[default]
    Butt,
    /// Cap the endpoint with a semicircle.
    Round,
    /// Extend the line by half its width.
    Square,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
/// How two stroke segments meet.
pub enum LineJoin {
    /// Extend their edges to an intersection subject to a miter limit.
    #[default]
    Miter,
    /// Join their edges with an arc.
    Round,
    /// Connect the outer edges with a straight segment.
    Bevel,
}

/// Color stop along a gradient, with normalized offset `0..=65535` and ARGB32 color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GradientStop {
    /// Normalized distance represented from 0 to 65,535.
    pub offset: u16,
    /// Packed `0xAARRGGBB` value at this stop.
    pub color: u32,
}

impl GradientStop {
    /// Place an ARGB color at a position clamped to the unit interval.
    pub fn new(offset: f32, argb: u32) -> Self {
        Self {
            offset: (offset.clamp(0.0, 1.0) * 65535.0).round() as u16,
            color: argb,
        }
    }

    /// Place an opaque RGB color at a normalized position.
    pub fn rgb(offset: f32, rgb: u32) -> Self {
        Self::new(offset, 0xff00_0000 | (rgb & 0x00ff_ffff))
    }
}

/// Band-approximated vector gradient in local graphic coordinates.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Gradient {
    /// Interpolate along a straight axis.
    Linear {
        /// Point corresponding to offset zero.
        start: [Fx; 2],
        /// Point corresponding to offset one.
        end: [Fx; 2],
        /// Colors along the gradient axis.
        stops: Vec<GradientStop>,
        /// Number of discrete color bands.
        bands: u8,
    },
    /// Interpolate outward from a center.
    Radial {
        /// Point corresponding to offset zero.
        center: [Fx; 2],
        /// Distance corresponding to offset one.
        radius: Fx,
        /// Colors in order of distance from the center.
        stops: Vec<GradientStop>,
        /// Number of concentric color bands.
        bands: u8,
    },
}

impl Gradient {
    /// Create a linear gradient with 16 bands.
    pub fn linear(start: [f32; 2], end: [f32; 2], stops: Vec<GradientStop>) -> Self {
        Self::Linear {
            start: start.map(Fx::from_f32),
            end: end.map(Fx::from_f32),
            stops,
            bands: 16,
        }
    }

    /// Create a radial gradient with 16 bands.
    pub fn radial(center: [f32; 2], radius: f32, stops: Vec<GradientStop>) -> Self {
        Self::Radial {
            center: center.map(Fx::from_f32),
            radius: Fx::from_f32(radius),
            stops,
            bands: 16,
        }
    }

    /// Set the number of color bands, clamped to 2–64.
    #[must_use]
    pub fn bands(mut self, count: u8) -> Self {
        let count = count.clamp(2, 64);
        match &mut self {
            Self::Linear { bands, .. } | Self::Radial { bands, .. } => *bands = count,
        }
        self
    }
}

/// Vector paint source (ARGB32 solid color or gradient).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VectorPaint {
    /// Use a packed `0xAARRGGBB` color.
    Solid(u32),
    /// Sample a linear or radial color ramp.
    Gradient(Gradient),
}

impl VectorPaint {
    /// Apply a mapping to each ARGB color, preserving gradient positions and geometry.
    pub fn map_colors(&mut self, mut map: impl FnMut(u32) -> u32) {
        match self {
            Self::Solid(color) => *color = map(*color),
            Self::Gradient(Gradient::Linear { stops, .. } | Gradient::Radial { stops, .. }) => {
                for stop in stops {
                    stop.color = map(stop.color);
                }
            }
        }
    }

    /// Use an opaque RGB color.
    pub const fn rgb(rgb: u32) -> Self {
        Self::Solid(0xff00_0000 | (rgb & 0x00ff_ffff))
    }

    /// Combine packed RGB with an alpha byte.
    pub fn rgba(rgb: u32, alpha: u8) -> Self {
        Self::Solid((u32::from(alpha) << 24) | (rgb & 0x00ff_ffff))
    }

    /// Use a color that already includes alpha.
    pub const fn argb(argb: u32) -> Self {
        Self::Solid(argb)
    }
}

/// Interior paint and winding rule for a vector path.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Fill {
    /// Color or gradient applied inside the path.
    pub paint: VectorPaint,
    /// Rule for classifying nested and overlapping contours.
    pub rule: FillRule,
}

impl Fill {
    /// Fill with opaque RGB using nonzero winding.
    pub const fn solid(rgb: u32) -> Self {
        Self {
            paint: VectorPaint::rgb(rgb),
            rule: FillRule::NonZero,
        }
    }

    /// Fill with RGB and an explicit alpha byte.
    pub fn alpha(rgb: u32, alpha: u8) -> Self {
        Self {
            paint: VectorPaint::rgba(rgb, alpha),
            rule: FillRule::NonZero,
        }
    }

    /// Fill with a packed ARGB color.
    pub const fn argb(argb: u32) -> Self {
        Self {
            paint: VectorPaint::argb(argb),
            rule: FillRule::NonZero,
        }
    }

    /// Fill with a gradient using nonzero winding.
    pub const fn gradient(gradient: Gradient) -> Self {
        Self {
            paint: VectorPaint::Gradient(gradient),
            rule: FillRule::NonZero,
        }
    }

    /// Select how overlapping contours contribute to the interior.
    #[must_use]
    pub const fn rule(mut self, rule: FillRule) -> Self {
        self.rule = rule;
        self
    }
}

/// Paint and geometry used to outline a vector path.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Stroke {
    /// Color or gradient applied to the stroke.
    pub paint: VectorPaint,
    /// Thickness in path coordinates.
    pub width: Fx,
    /// Shape at each open endpoint.
    pub cap: LineCap,
    /// Connection between adjacent segments.
    pub join: LineJoin,
    /// Maximum miter ratio before a sharp join is shortened.
    pub miter_limit: Fx,
    /// Alternating painted and unpainted lengths along the path.
    pub dash: Vec<Fx>,
}

impl Stroke {
    /// Create an opaque stroke of the requested width.
    pub fn new(width: f32, rgb: u32) -> Self {
        Self::with_paint(width, VectorPaint::rgb(rgb))
    }

    /// Create a stroke with separate RGB and alpha values.
    pub fn alpha(width: f32, rgb: u32, alpha: u8) -> Self {
        Self::with_paint(width, VectorPaint::rgba(rgb, alpha))
    }

    /// Create a stroke from packed ARGB.
    pub fn argb(width: f32, argb: u32) -> Self {
        Self::with_paint(width, VectorPaint::argb(argb))
    }

    /// Create a solid or gradient stroke, clamping negative widths to zero.
    pub fn with_paint(width: f32, paint: VectorPaint) -> Self {
        Self {
            paint,
            width: Fx::from_f32(width.max(0.0)),
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: Fx::from_i32(4),
            dash: Vec::new(),
        }
    }

    /// Set the treatment of open endpoints.
    #[must_use]
    pub const fn cap(mut self, cap: LineCap) -> Self {
        self.cap = cap;
        self
    }

    /// Choose how consecutive segments meet.
    #[must_use]
    pub const fn join(mut self, join: LineJoin) -> Self {
        self.join = join;
        self
    }

    /// Set the miter ratio limit to at least one.
    #[must_use]
    pub fn miter_limit(mut self, limit: f32) -> Self {
        self.miter_limit = Fx::from_f32(limit.max(1.0));
        self
    }

    /// Replace the dash pattern with alternating stroke and gap lengths.
    #[must_use]
    pub fn dash(mut self, pattern: &[f32]) -> Self {
        self.dash = pattern.iter().copied().map(Fx::from_f32).collect();
        self
    }
}
