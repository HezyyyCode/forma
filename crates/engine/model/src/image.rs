//! Image resource references, fitting and sampling.
use crate::Rect;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// Typed reference to a pre-embedded resource-pack bitmap.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ImageRef {
    /// Identifier used to look up the registered image.
    pub name: Cow<'static, str>,
    /// Source width in pixels.
    pub width: u16,
    /// Source height in pixels.
    pub height: u16,
}

impl ImageRef {
    /// Reference an image by a static name without allocating.
    pub const fn new(name: &'static str, width: u16, height: u16) -> Self {
        Self {
            name: Cow::Borrowed(name),
            width,
            height,
        }
    }

    /// Reference an image whose name is computed at runtime.
    pub fn owned(name: impl Into<String>, width: u16, height: u16) -> Self {
        Self {
            name: Cow::Owned(name.into()),
            width,
            height,
        }
    }
}

/// Placement policy when fitting an image or vector graphic inside a layout box.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum ImageFit {
    /// Stretch both dimensions to fill the destination.
    #[default]
    Fill,
    /// Preserve the aspect ratio and show the entire source.
    Contain,
    /// Preserve the aspect ratio and crop excess content to fill the box.
    Cover,
    /// Keep the source at its natural size.
    None,
}

impl ImageFit {
    /// Compute the fitted target rectangle within `bounds` for intrinsic `(width, height)`.
    pub fn resolve(self, bounds: Rect, width: i32, height: i32) -> Rect {
        if width <= 0 || height <= 0 || bounds.width <= 0 || bounds.height <= 0 {
            return bounds;
        }
        match self {
            Self::Fill => bounds,
            Self::None => Rect::new(
                bounds.left + (bounds.width - width) / 2,
                bounds.top + (bounds.height - height) / 2,
                width,
                height,
            ),
            Self::Contain | Self::Cover => {
                let scale_x = f64::from(bounds.width) / f64::from(width);
                let scale_y = f64::from(bounds.height) / f64::from(height);
                let scale = match self {
                    Self::Contain => scale_x.min(scale_y),
                    Self::Cover => scale_x.max(scale_y),
                    _ => 1.0,
                };
                let target_w = (f64::from(width) * scale).round().max(1.0) as i32;
                let target_h = (f64::from(height) * scale).round().max(1.0) as i32;
                Rect::new(
                    bounds.left + (bounds.width - target_w) / 2,
                    bounds.top + (bounds.height - target_h) / 2,
                    target_w,
                    target_h,
                )
            }
        }
    }
}

/// Source crop and tint applied when drawing a pre-embedded bitmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ImageStyle {
    /// Optional crop in source pixels.
    pub source: Option<Rect>,
    /// RGB multiplier applied to the image.
    pub tint: u32,
}

impl Default for ImageStyle {
    fn default() -> Self {
        Self {
            source: None,
            tint: 0x00ff_ffff,
        }
    }
}

impl ImageStyle {
    /// Restrict sampling to the given source rectangle.
    #[must_use]
    pub const fn source(mut self, crop: Rect) -> Self {
        self.source = Some(crop);
        self
    }

    /// Apply an RGB multiplier to sampled pixels.
    #[must_use]
    pub const fn tint(mut self, rgb: u32) -> Self {
        self.tint = rgb & 0x00ff_ffff;
        self
    }
}
