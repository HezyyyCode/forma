use forma_model::Rect;
#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
use std::fmt::Write;

/// Union of antialiased rounded rectangles in logical HUD coordinates.
#[derive(Debug, Default, Clone, PartialEq)]
#[must_use]
pub struct Mask(Vec<(Rect, f32)>);

impl Mask {
    /// A single region.
    pub fn rounded_rect(rect: Rect, radius: f32) -> Self {
        Self(vec![(rect, radius)])
    }

    /// Add another region to the same mask.
    pub fn union(mut self, rect: Rect, radius: f32) -> Self {
        self.0.push((rect, radius));
        self
    }

    #[cfg(all(feature = "build", not(target_arch = "wasm32")))]
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.0.is_empty() {
            return Err("empty region mask".into());
        }
        for &(rect, radius) in &self.0 {
            if rect.width <= 0 || rect.height <= 0 || !radius.is_finite() || radius < 0. {
                return Err("invalid mask geometry".into());
            }
        }
        Ok(())
    }

    #[cfg(all(feature = "build", not(target_arch = "wasm32")))]
    pub(super) fn glsl(&self) -> String {
        let mut code = String::from("float regionDistance(vec2 p) {\n    float d = 1e20;\n");
        for &(rect, radius) in &self.0 {
            let w = rect.width as f32 * 0.5;
            let h = rect.height as f32 * 0.5;
            let r = radius.min(w.min(h));
            let x = rect.left as f32 + w;
            let y = rect.top as f32 + h;
            let _ = writeln!(
                code,
                "    {{ vec2 q = abs(p - vec2({x:?}, {y:?})) - vec2({w:?}, {h:?}) + {r:?};
        d = min(d, length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - {r:?}); }}"
            );
        }
        code.push_str("    return d;\n}\n");
        code
    }
}

/// A two-pass Gaussian approximation using five bilinear taps per axis.
#[derive(Debug, Clone, Copy, PartialEq)]
#[must_use]
pub struct Blur {
    pub(super) radius: f32,
    pub(super) size: Option<[u16; 2]>,
}

impl Blur {
    /// Radius in target pixels. A zero radius is elided.
    pub fn new(radius: f32) -> Self {
        Self { radius, size: None }
    }

    /// Use fixed-size intermediate textures.
    pub fn resolution(mut self, width: u16, height: u16) -> Self {
        self.size = Some([width, height]);
        self
    }
}

/// An affine transform over RGBA. The fifth column contains offsets in normalized units.
#[derive(Debug, Clone, Copy, PartialEq)]
#[must_use]
pub struct ColorMatrix(pub [[f32; 5]; 4]);

impl ColorMatrix {
    /// Preserve the input channels.
    pub const fn identity() -> Self {
        Self([
            [1., 0., 0., 0., 0.],
            [0., 1., 0., 0., 0.],
            [0., 0., 1., 0., 0.],
            [0., 0., 0., 1., 0.],
        ])
    }

    /// Apply `next` after this transform.
    pub fn then(self, next: Self) -> Self {
        Self(std::array::from_fn(|row| {
            std::array::from_fn(|col| {
                let offset = if col == 4 { next.0[row][4] } else { 0. };
                (0..4).fold(offset, |v, i| v + next.0[row][i] * self.0[i][col])
            })
        }))
    }

    /// Scale RGB channels.
    pub fn brightness(self, factor: f32) -> Self {
        let mut m = Self::identity();
        for (i, row) in m.0[..3].iter_mut().enumerate() {
            row[i] = factor;
        }
        self.then(m)
    }

    /// Interpolate from grayscale (0) to original color (1), or oversaturate.
    pub fn saturation(self, factor: f32) -> Self {
        let mut m = Self::identity();
        for (i, row) in m.0[..3].iter_mut().enumerate() {
            for (j, luma) in [0.2126, 0.7152, 0.0722].into_iter().enumerate() {
                row[j] = (1. - factor) * luma;
            }
            row[i] += factor;
        }
        self.then(m)
    }
}
