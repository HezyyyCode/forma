use super::{EngineError, Rect};
use serde::{Deserialize, Serialize};

/// A validated two-dimensional affine transformation.
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "[f64; 6]")]
pub struct Affine2([f64; 6]);

impl Eq for Affine2 {}
impl std::hash::Hash for Affine2 {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        for n in self.0 {
            (if n == 0.0 { 0 } else { n.to_bits() }).hash(state);
        }
    }
}

impl Default for Affine2 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl TryFrom<[f64; 6]> for Affine2 {
    type Error = EngineError;

    fn try_from(values: [f64; 6]) -> Result<Self, EngineError> {
        if values
            .iter()
            .all(|value| value.is_finite() && value.abs() <= 1e12)
        {
            Ok(Self(values))
        } else {
            Err(EngineError::Layout("invalid affine transform".into()))
        }
    }
}

impl Affine2 {
    /// Leave every point unchanged.
    pub const IDENTITY: Self = Self([1., 0., 0., 1., 0., 0.]);

    /// Shift points by a whole number of pixels.
    pub fn translation(left: i32, top: i32) -> Self {
        Self([1., 0., 0., 1., left.into(), top.into()])
    }

    /// Scale each axis independently about the origin.
    ///
    /// # Errors
    ///
    /// Rejects non-finite factors and magnitudes above `1e12`.
    pub fn scale(horizontal: f64, vertical: f64) -> Result<Self, EngineError> {
        Self::try_from([horizontal, 0., 0., vertical, 0., 0.])
    }

    /// Rotate about the origin by an angle in radians.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Layout`] for a non-finite angle.
    pub fn rotation(radians: f64) -> Result<Self, EngineError> {
        let (sin, cos) = radians.sin_cos();
        Self::try_from([cos, sin, -sin, cos, 0., 0.])
    }

    /// Return the matrix in `[xx, yx, xy, yy, left, top]` order.
    pub const fn coefficients(self) -> [f64; 6] {
        self.0
    }
    /// Transform a horizontal and vertical coordinate pair.
    pub fn map(self, [horizontal, vertical]: [f64; 2]) -> [f64; 2] {
        let [xx, yx, xy, yy, left, top] = self.0;
        [
            xx * horizontal + xy * vertical + left,
            yx * horizontal + yy * vertical + top,
        ]
    }

    /// Apply this transform first and `outer` second.
    ///
    /// # Errors
    ///
    /// Rejects non-finite coefficients and magnitudes above `1e12`.
    pub fn then(self, outer: Self) -> Result<Self, EngineError> {
        let [xx, yx, xy, yy, left, top] = self.0;
        let [sx, ry, rx, sy, ..] = outer.0;
        let [left, top] = outer.map([left, top]);
        Self::try_from([
            sx * xx + rx * yx,
            ry * xx + sy * yx,
            sx * xy + rx * yy,
            ry * xy + sy * yy,
            left,
            top,
        ])
    }

    /// Return the inverse when the matrix is sufficiently nonsingular and representable.
    pub fn inverse(self) -> Option<Self> {
        let [xx, yx, xy, yy, left, top] = self.0;
        let det = xx * yy - xy * yx;
        if det.abs() < 1e-12 {
            return None;
        }
        Self::try_from([
            yy / det,
            -yx / det,
            -xy / det,
            xx / det,
            (xy * top - yy * left) / det,
            (yx * left - xx * top) / det,
        ])
        .ok()
    }

    /// Extract the displacement only for a pure integer translation.
    pub fn offset(self) -> Option<[i32; 2]> {
        let [xx, yx, xy, yy, left, top] = self.0;
        let offset = [left as i32, top as i32];
        ([xx, yx, xy, yy] == [1., 0., 0., 1.] && offset.map(f64::from) == [left, top])
            .then_some(offset)
    }

    /// Enclose the transformed corners in an axis-aligned pixel rectangle.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Layout`] for coordinates outside the scene limit of ±1 billion.
    pub fn bounds(self, rect: Rect) -> Result<Rect, EngineError> {
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for left in [rect.left, rect.right()] {
            for top in [rect.top, rect.bottom()] {
                let point = self.map([left.into(), top.into()]);
                for axis in 0..2 {
                    if point[axis].abs() > 1e9 {
                        return Err(EngineError::Layout("transform exceeds scene limits".into()));
                    }
                    min[axis] = min[axis].min(point[axis]);
                    max[axis] = max[axis].max(point[axis]);
                }
            }
        }
        let [left, top] = min.map(|value| (value + 1e-8).floor() as i32);
        let [right, bottom] = max.map(|value| (value - 1e-8).ceil() as i32);
        Ok(Rect::new(left, top, right - left, bottom - top))
    }
}

/// Visual changes applied after the node receives layout bounds.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    /// Transform around the chosen pivot.
    pub transform: Affine2,
    /// Round pure translations to logical pixels when composing this layer.
    /// The stored transform and animation samples retain their full precision.
    pub snap_translation: bool,
    /// Local pivot in pixels, defaulting to the center of the box.
    pub pivot: Option<[i32; 2]>,
    /// Opacity from 0 (transparent) to 255 (opaque).
    pub opacity: u8,
    /// Whether to show the layer while retaining its layout.
    pub visible: bool,
    /// Exclude this layer and its descendants from interaction and focus.
    pub draw_only: bool,
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            transform: Affine2::IDENTITY,
            snap_translation: false,
            pivot: None,
            opacity: 255,
            visible: true,
            draw_only: false,
        }
    }
}

impl Layer {
    /// Compose the transform around the pivot in scene coordinates.
    ///
    /// # Errors
    ///
    /// Rejects composed coefficients outside the limits of [`Affine2`].
    pub fn matrix(self, rect: Rect) -> Result<Affine2, EngineError> {
        if let [1., 0., 0., 1., x, y] = self.transform.0 {
            return Ok(if self.snap_translation {
                // Snap the displayed origin. Opposite relative offsets must
                // agree when retargeting exactly halfway between pixels.
                let snap = |origin: i32, delta: f64| {
                    (f64::from(origin) + delta).round() - f64::from(origin)
                };
                Affine2([1., 0., 0., 1., snap(rect.left, x), snap(rect.top, y)])
            } else {
                self.transform
            });
        }
        let [horizontal, vertical] = self
            .pivot
            .map(|point| point.map(f64::from))
            .unwrap_or_else(|| [f64::from(rect.width) / 2., f64::from(rect.height) / 2.]);
        let left = horizontal + f64::from(rect.left);
        let top = vertical + f64::from(rect.top);
        Affine2([1., 0., 0., 1., -left, -top])
            .then(self.transform)?
            .then(Affine2([1., 0., 0., 1., left, top]))
    }
}
