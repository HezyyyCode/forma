//! Fixed-point vector graphics and their drawing commands.
mod paint;
mod path;

pub use paint::{Fill, FillRule, Gradient, GradientStop, LineCap, LineJoin, Stroke, VectorPaint};
pub use path::{Path, PathBuilder, PathCmd};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Fixed-point coordinate in 1/64 logical pixel units.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Fx(pub i32);

impl Fx {
    /// Number of fixed-point steps per logical unit.
    pub const SCALE: i32 = 64;
    /// The origin in fixed-point units.
    pub const ZERO: Self = Self(0);
    /// One whole logical unit.
    pub const ONE: Self = Self(Self::SCALE);

    /// Convert an integer with saturation at the storage limits.
    pub const fn from_i32(value: i32) -> Self {
        Self(value.saturating_mul(Self::SCALE))
    }

    /// Round to the nearest fixed-point step, mapping non-finite values to zero.
    pub fn from_f32(value: f32) -> Self {
        if !value.is_finite() {
            return Self::ZERO;
        }
        Self((value * 64.0).round().clamp(-1e9, 1e9) as i32)
    }

    /// Quantize a double-precision value, mapping non-finite values to zero.
    pub fn from_f64(value: f64) -> Self {
        if !value.is_finite() {
            return Self::ZERO;
        }
        Self((value * 64.0).round().clamp(-1e9, 1e9) as i32)
    }

    /// Convert to single-precision logical units.
    pub fn to_f32(self) -> f32 {
        self.0 as f32 / 64.0
    }

    /// Convert to double-precision logical units.
    pub fn to_f64(self) -> f64 {
        f64::from(self.0) / 64.0
    }
}

impl From<i32> for Fx {
    fn from(value: i32) -> Self {
        Self::from_i32(value)
    }
}

impl From<i16> for Fx {
    fn from(value: i16) -> Self {
        Self::from_i32(i32::from(value))
    }
}

impl std::ops::Add for Fx {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }
}

impl std::ops::Sub for Fx {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }
}

impl std::ops::Neg for Fx {
    type Output = Self;
    fn neg(self) -> Self {
        Self(self.0.saturating_neg())
    }
}

/// One operation in an ordered vector graphic.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VectorCommand {
    /// Paint the interior of a path.
    Fill {
        /// Outline that defines the interior.
        path: Arc<Path>,
        /// Paint and winding rule.
        fill: Fill,
    },
    /// Paint along a path.
    Stroke {
        /// Centerline of the stroke.
        path: Arc<Path>,
        /// Stroke paint, width, caps and joins.
        stroke: Stroke,
    },
    /// Restrict a group of commands to a path.
    Clip {
        /// Outline of the clipping region.
        path: Arc<Path>,
        /// Winding rule that determines the clip interior.
        rule: FillRule,
        /// Operations subject to this clip.
        commands: Vec<VectorCommand>,
    },
    /// Apply a local transform to a group of commands.
    Transform {
        /// Matrix mapping the group into its parent.
        transform: crate::Affine2,
        /// Operations in the group's local coordinates.
        commands: Vec<VectorCommand>,
    },
}

/// Resolution-independent runtime vector graphic.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VectorGraphic {
    /// Source rectangle in `[x, y, width, height]` order.
    pub view_box: [Fx; 4],
    /// Operations in paint order.
    pub commands: Vec<VectorCommand>,
}

impl VectorGraphic {
    /// Start an empty graphic with the given dimensions and a zero origin.
    pub fn new(width: f32, height: f32) -> Self {
        Self::with_view_box(0.0, 0.0, width, height)
    }

    /// Start an empty graphic with an explicit source rectangle.
    pub fn with_view_box(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            view_box: [x, y, width, height].map(Fx::from_f32),
            commands: Vec::new(),
        }
    }

    /// Append an operation and return the extended graphic.
    #[must_use]
    pub fn push(mut self, command: VectorCommand) -> Self {
        self.commands.push(command);
        self
    }

    /// Add a filled path.
    pub fn fill(&mut self, path: Arc<Path>, fill: Fill) {
        self.commands.push(VectorCommand::Fill { path, fill });
    }

    /// Add a stroked path.
    pub fn stroke(&mut self, path: Arc<Path>, stroke: Stroke) {
        self.commands.push(VectorCommand::Stroke { path, stroke });
    }

    /// Add a group of operations clipped to a path.
    pub fn clip(&mut self, path: Arc<Path>, rule: FillRule, commands: Vec<VectorCommand>) {
        self.commands.push(VectorCommand::Clip {
            path,
            rule,
            commands,
        });
    }

    /// Round each source dimension up to a whole unit, with a minimum of one.
    pub fn view_box_size(&self) -> [i32; 2] {
        [
            self.view_box[2].to_f64().ceil().max(1.0) as i32,
            self.view_box[3].to_f64().ceil().max(1.0) as i32,
        ]
    }

    /// Map the source view box to the fitted drawing bounds, including a nonzero origin.
    ///
    /// # Errors
    ///
    /// Rejects a composed matrix outside the limits of [`crate::Affine2`].
    pub fn view_box_transform(
        &self,
        bounds: crate::Rect,
    ) -> Result<crate::Affine2, crate::EngineError> {
        use crate::Affine2;
        let [x, y, width, height] = self.view_box.map(Fx::to_f64);
        let origin = Affine2::try_from([1.0, 0.0, 0.0, 1.0, -x, -y])?;
        let scale = Affine2::scale(
            f64::from(bounds.width) / width.max(1e-6),
            f64::from(bounds.height) / height.max(1e-6),
        )?;
        origin
            .then(scale)?
            .then(Affine2::translation(bounds.left, bounds.top))
    }

    /// Return a copy with paint opacity multiplied by the given alpha byte.
    #[must_use]
    pub fn with_opacity(&self, alpha: u8) -> Self {
        let mut result = self.clone();
        result.multiply_opacity(alpha);
        result
    }

    pub(crate) fn multiply_opacity(&mut self, alpha: u8) {
        if alpha != 255 {
            self.map_colors(|argb| {
                let opacity = ((argb >> 24) * u32::from(alpha) + 127) / 255;
                (opacity << 24) | (argb & 0x00ff_ffff)
            });
        }
    }

    /// Multiply each color channel, preserving coverage and gradient stops.
    pub fn multiply_tint(&mut self, tint: u32) {
        self.map_colors(|argb| {
            let mut result = argb & 0xff00_0000;
            for shift in [0, 8, 16] {
                let channel = (argb >> shift) & 255;
                let multiplier = (tint >> shift) & 255;
                result |= ((channel * multiplier + 127) / 255) << shift;
            }
            result
        });
    }

    fn map_colors(&mut self, map: impl Fn(u32) -> u32 + Copy) {
        fn apply(commands: &mut [VectorCommand], map: impl Fn(u32) -> u32 + Copy) {
            for command in commands {
                let paint = match command {
                    VectorCommand::Fill { fill, .. } => &mut fill.paint,
                    VectorCommand::Stroke { stroke, .. } => &mut stroke.paint,
                    VectorCommand::Clip { commands, .. }
                    | VectorCommand::Transform { commands, .. } => {
                        apply(commands, map);
                        continue;
                    }
                };
                paint.map_colors(map);
            }
        }
        apply(&mut self.commands, map);
    }
}
