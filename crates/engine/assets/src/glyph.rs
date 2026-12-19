use crate::{DENSITY, GlyphPlacement};
use forma_model::EngineError;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Source pixels or procedural coverage for a glyph bitmap.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Ink {
    /// Fully covered rectangular area.
    Solid,
    /// Constant alpha byte throughout the rectangle.
    Coverage(u8),
    /// Nearly transparent spacer used for a dialog interaction region.
    Hit,
    /// High-density alpha samples.
    Dense(Arc<[u8]>),
    /// Procedurally generated rounded edge.
    RoundEdge {
        /// Mirror the mask to draw the right-hand edge.
        right: bool,
    },
    /// Named sprite in the atlas.
    Sprite(String),
    /// Alpha bytes at logical resolution.
    Mask(Arc<[u8]>),
    /// Straight-alpha RGBA bytes at logical resolution.
    Rgba(Arc<[u8]>),
    /// Straight-alpha RGBA bytes at high density.
    DenseRgba(Arc<[u8]>),
}

impl Ink {
    /// Whether the glyph stores its own RGB channels.
    pub const fn is_rgba(&self) -> bool {
        matches!(self, Self::Rgba(_) | Self::DenseRgba(_))
    }
}

/// An atlas entry with logical dimensions and a placement rule.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Glyph {
    /// Bitmap or coverage source.
    pub ink: Ink,
    /// Logical width used for layout and sampling.
    pub width: u16,
    /// Logical height before font-provider padding.
    pub height: u16,
    /// Vertical placement or HUD material selection.
    pub placement: GlyphPlacement,
}

impl Glyph {
    pub(super) fn advance(&self) -> Option<i32> {
        if self.ink == Ink::Hit {
            return Some(i32::from(self.width));
        }
        if let Ink::Dense(alpha) = &self.ink {
            let stride = usize::from(self.width * DENSITY);
            let last = alpha
                .chunks_exact(stride)
                .filter_map(|row| row.iter().rposition(|value| *value != 0))
                .max()?;
            return Some(((last + 1 + usize::from(DENSITY / 2)) / usize::from(DENSITY)) as i32 + 1);
        }
        if let Ink::DenseRgba(rgba) = &self.ink {
            let stride = usize::from(self.width * DENSITY) * 4;
            let last = rgba
                .chunks_exact(stride)
                .filter_map(|row| row.as_chunks::<4>().0.iter().rposition(|px| px[3] != 0))
                .max()?;
            return Some(((last + 1 + usize::from(DENSITY / 2)) / usize::from(DENSITY)) as i32 + 1);
        }
        Some(i32::from(self.width) + 1)
    }
    /// Compute the bitmap font ascent for this placement.
    pub fn ascent(&self) -> i32 {
        self.placement.ascent()
    }
    /// Return the logical texture height including required ascent padding.
    pub fn texture_height(&self) -> u16 {
        match self.placement {
            GlyphPlacement::Flat(top) => self.height.max(7_u16.saturating_sub(top)),
            GlyphPlacement::Hud(_) => self.height,
        }
    }
}

/// A row-major bitmap with one coverage byte per pixel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    /// Number of samples per row.
    pub width: u16,
    /// Number of rows.
    pub height: u16,
    /// Coverage bytes from transparent to fully covered.
    pub alpha: Vec<u8>,
}

impl Mask {
    /// Create a square rounded mask with side length `2 * radius + 1`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Layout`] for a radius greater than 127.
    pub fn rounded(radius: u8) -> Result<Self, EngineError> {
        if radius > 127 {
            return Err(EngineError::Layout("rounded mask exceeds 256px".into()));
        }
        let side = 2 * u16::from(radius) + 1;
        let mut alpha = Vec::with_capacity(usize::from(side).pow(2));
        let radius = i32::from(radius);
        for row in 0..i32::from(side) {
            for column in 0..i32::from(side) {
                let horizontal = (2 * (column - radius).abs() - 1).max(0);
                let vertical = (2 * (row - radius).abs() - 1).max(0);
                alpha.push(coverage(horizontal, vertical, radius));
            }
        }
        Ok(Self {
            width: side,
            height: side,
            alpha,
        })
    }
}

fn coverage(horizontal: i32, vertical: i32, radius: i32) -> u8 {
    let distance = ((horizontal.pow(2) + vertical.pow(2)) as f32).sqrt();
    ((2 * radius + 1) as f32 - distance).mul_add(127.5, 0.5) as u8
}

pub(super) fn round_edge(width: u16, height: u16, right: bool) -> Vec<u8> {
    let width = i32::from(width);
    let height = i32::from(height);
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for row in 0..height {
        let vertical = (2 * width - 1 - 2 * row.min(height - row - 1)).max(0);
        for column in 0..width {
            let horizontal = if right { column } else { width - column - 1 };
            pixels.push(coverage(2 * horizontal + 1, vertical, width));
        }
    }
    pixels
}

pub(super) fn reduce<T>(width: u16, pixels: &[T], alpha_of: impl Fn(&T) -> u8) -> Vec<u8> {
    let stride = usize::from(width);
    let scale = usize::from(DENSITY);
    let mut alpha = Vec::with_capacity(pixels.len() / (scale * scale));
    for rows in pixels.chunks_exact(stride * scale) {
        for left in (0..stride).step_by(scale) {
            let sum: usize = rows
                .chunks_exact(stride)
                .flat_map(|row| &row[left..left + scale])
                .map(|value| usize::from(alpha_of(value)))
                .sum();
            alpha.push(((sum + scale * scale / 2) / (scale * scale)) as u8);
        }
    }
    alpha
}
