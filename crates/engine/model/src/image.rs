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
    /// Fit without enlarging.
    ScaleDown,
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
            Self::Contain | Self::Cover | Self::ScaleDown => {
                let scale_x = f64::from(bounds.width) / f64::from(width);
                let scale_y = f64::from(bounds.height) / f64::from(height);
                let scale = match self {
                    Self::ScaleDown => scale_x.min(scale_y).min(1.),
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
    /// Alignment in the content box.
    pub anchor: crate::Anchor,
    /// Optional crop in source pixels.
    pub source: Option<Rect>,
    /// RGB multiplier applied to the image.
    pub tint: u32,
}

impl Default for ImageStyle {
    fn default() -> Self {
        Self {
            anchor: Default::default(),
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

use crate::{ImageSource, NativeAsset, Paint, VectorGraphic};
use std::sync::Arc;

/// Pack-owned artwork used when a surface cannot draw the requested native image.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ImageFallback {
    /// Registered bitmap.
    Bitmap(ImageRef),
    /// Shared paths.
    Vector(Arc<VectorGraphic>),
}
impl From<ImageRef> for ImageFallback {
    fn from(value: ImageRef) -> Self {
        Self::Bitmap(value)
    }
}
impl From<Arc<VectorGraphic>> for ImageFallback {
    fn from(value: Arc<VectorGraphic>) -> Self {
        Self::Vector(value)
    }
}

/// Reusable image declaration shared by views and the painter.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[must_use]
pub struct ImageSpec {
    /// Source artwork.
    pub source: ImageSource,
    /// Sampling and alignment.
    pub style: ImageStyle,
    /// Placement inside the content box.
    pub fit: ImageFit,
}
impl ImageSpec {
    /// Center the whole source in the available space.
    pub fn new(source: impl Into<ImageSource>) -> Self {
        Self {
            source: source.into(),
            style: ImageStyle::default(),
            fit: ImageFit::Contain,
        }
    }
    /// Prefer a live object and use the supplied artwork when its geometry is unsupported.
    pub fn native(asset: NativeAsset, fallback: impl Into<ImageFallback>) -> Self {
        Self::new(ImageSource::Native {
            asset,
            fallback: Some(fallback.into()),
        })
    }
    /// Set the scaling rule.
    pub fn fit(mut self, value: ImageFit) -> Self {
        self.fit = value;
        self
    }
    /// Align the fitted image.
    pub fn anchor(mut self, value: crate::Anchor) -> Self {
        self.style.anchor = value;
        self
    }
    /// Set the tint.
    pub fn tint(mut self, value: u32) -> Self {
        self.style = self.style.tint(value);
        self
    }
    /// Convert into a paint command.
    pub fn paint(self) -> Paint {
        Paint::Image {
            source: self.source,
            style: self.style,
            fit: self.fit,
        }
    }
}
impl<T: Into<ImageSource>> From<T> for ImageSpec {
    fn from(t: T) -> Self {
        Self::new(t)
    }
}
impl From<ImageRef> for ImageSource {
    fn from(t: ImageRef) -> Self {
        Self::Static(t)
    }
}
impl From<NativeAsset> for ImageSource {
    fn from(t: NativeAsset) -> Self {
        Self::Native {
            asset: t,
            fallback: None,
        }
    }
}
impl From<Arc<VectorGraphic>> for ImageSource {
    fn from(t: Arc<VectorGraphic>) -> Self {
        Self::Vector(t)
    }
}
impl ImageStyle {
    /// Place the source relative to its alignment point.
    pub fn place(self, fit: ImageFit, b: Rect, w: i32, h: i32) -> Rect {
        let mut target = fit.resolve(b, w, h);
        let [x, y] = self.anchor.axes();
        target.left = b.left + (b.width - target.width) * (x + 1) / 2;
        target.top = b.top + (b.height - target.height) * (y + 1) / 2;
        target
    }
}

impl ImageFallback {
    /// Resolve to pack-owned content without changing the layout box.
    pub fn source(&self) -> ImageSource {
        match self {
            Self::Bitmap(image) => ImageSource::Static(image.clone()),
            Self::Vector(graphic) => ImageSource::Vector(Arc::clone(graphic)),
        }
    }
}
