//! Image resource references, fitting and sampling.
use crate::{NativeAsset, Paint, Rect, VectorGraphic};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, sync::Arc, time::Duration};

/// Artwork source for [`Paint::Image`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ImageSource {
    /// Live Minecraft object.
    Native(NativeAsset),
    /// Shared vector artwork.
    Vector(Arc<VectorGraphic>),
    /// Registered color or mask artwork.
    Pixels(PixelImage),
}

/// A registered bitmap or alpha mask in logical units.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PixelRef {
    /// RGBA bitmap.
    Bitmap(ImageRef),
    /// Tintable alpha mask.
    Mask(SpriteRef),
}
impl PixelRef {
    /// Registration name within this resource kind.
    pub fn name(&self) -> &str {
        match self {
            Self::Bitmap(i) => &i.name,
            Self::Mask(s) => &s.name,
        }
    }
    /// Logical dimensions of the complete resource.
    pub fn size(&self) -> [u16; 2] {
        match self {
            Self::Bitmap(i) => [i.width, i.height],
            Self::Mask(s) => [s.width, s.height],
        }
    }
}
impl From<ImageRef> for PixelRef {
    fn from(i: ImageRef) -> Self {
        Self::Bitmap(i)
    }
}
impl From<SpriteRef> for PixelRef {
    fn from(i: SpriteRef) -> Self {
        Self::Mask(i)
    }
}
impl From<&ImageRef> for PixelRef {
    fn from(i: &ImageRef) -> Self {
        i.clone().into()
    }
}
impl From<&SpriteRef> for PixelRef {
    fn from(i: &SpriteRef) -> Self {
        i.clone().into()
    }
}
impl From<&PixelRef> for PixelRef {
    fn from(i: &PixelRef) -> Self {
        i.clone()
    }
}

/// Row-major atlas. Select one cell or a playback rate before drawing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PixelSheet {
    resource: PixelRef,
    size: [u16; 2],
}
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    size: [u16; 2],
    mode: CellMode,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum CellMode {
    Fixed(usize),
    Travel {
        #[serde(skip)]
        sampled: usize,
    },
    Playing {
        fps: std::num::NonZeroU16,
        #[serde(skip)]
        sampled: usize,
    },
}
impl Selection {
    fn current(&self) -> usize {
        match self.mode {
            CellMode::Fixed(n)
            | CellMode::Travel { sampled: n }
            | CellMode::Playing { sampled: n, .. } => n,
        }
    }
    fn playing(&self) -> bool {
        matches!(self.mode, CellMode::Playing { .. })
    }
}
impl PixelSheet {
    /// Describe equal-sized cells.
    pub fn new(resource: impl Into<PixelRef>, cols: u16, rows: u16) -> Self {
        Self {
            resource: resource.into(),
            size: [cols, rows],
        }
    }
    /// Select a zero-based cell.
    /// # Errors
    /// Rejects invalid grids and out-of-range cells.
    pub fn frame(&self, index: usize) -> Result<PixelImage, crate::EngineError> {
        let mut p = PixelImage::new(self.resource.clone());
        p.sheet = Some(Selection {
            size: self.size,
            mode: CellMode::Fixed(index),
        });
        p.region()
            .ok_or_else(|| crate::EngineError::Field("invalid sheet or frame".into()))?;
        Ok(p)
    }
    /// Use as a moving layer's background. Frame zero is the resting image,
    /// the last frame is shown in transit. No playback clock runs at rest.
    /// # Errors
    /// Rejects invalid grids and sheets with fewer than two frames.
    pub fn travel(&self) -> Result<PixelImage, crate::EngineError> {
        let mut image = self.frame(1)?;
        if let Some(sheet) = &mut image.sheet {
            sheet.mode = CellMode::Travel { sampled: 0 };
        }
        Ok(image)
    }

    /// Start cyclic playback.
    /// # Errors
    /// Requires multiple cells and a positive rate.
    pub fn play(&self, fps: u16) -> Result<PixelImage, crate::EngineError> {
        let mut p = self.frame(0)?;
        if let Some(s) = &mut p.sheet {
            s.mode = CellMode::Playing {
                fps: std::num::NonZeroU16::new(fps)
                    .ok_or_else(|| crate::EngineError::Field("zero playback rate".into()))?,
                sampled: 0,
            };
        }
        if p.animation().is_none() {
            return Err(crate::EngineError::Field(
                "invalid playback rate or frame count".into(),
            ));
        }
        Ok(p)
    }
}
/// Pixel operations are applied in sheet, crop, mapping order.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[must_use]
pub struct PixelImage {
    resource: PixelRef,
    sheet: Option<Selection>,
    crop: Option<Rect>,
    sampling: ImageSampling,
}
impl PixelImage {
    /// Use the full bitmap or mask.
    pub fn new(source: impl Into<PixelRef>) -> Self {
        Self {
            resource: source.into(),
            sheet: None,
            crop: None,
            sampling: ImageSampling::Scale,
        }
    }
    /// Select a rectangle relative to each cell.
    pub fn crop(mut self, region: Rect) -> Self {
        self.crop = Some(region);
        self
    }
    /// Repeat the selected region.
    pub fn tiled(mut self) -> Self {
        self.sampling = ImageSampling::Tile;
        self
    }
    /// Repeat edges and center, preserving corners where possible.
    pub fn nine_slice(mut self, insets: crate::Insets) -> Self {
        self.sampling = ImageSampling::NineSlice(insets);
        self
    }
    /// Registered resource before cropping.
    pub fn resource(&self) -> &PixelRef {
        &self.resource
    }
    /// Mapping inside the fitted rectangle.
    pub fn sampling(&self) -> ImageSampling {
        self.sampling
    }
    /// Validated absolute source rectangles, in playback order.
    pub fn frames(&self) -> Option<impl ExactSizeIterator<Item = Rect> + use<>> {
        let [cols, rows] = self.sheet.as_ref().map_or([1, 1], |s| s.size);
        let [w, h] = self.resource.size();
        if cols == 0 || rows == 0 || w % cols != 0 || h % rows != 0 {
            return None;
        }
        let (w, h) = (i32::from(w / cols), i32::from(h / rows));
        let cell = Rect::new(0, 0, w, h);
        let r = self.crop.unwrap_or(cell);
        if cell.intersect(r) != Some(r) {
            return None;
        }
        if let ImageSampling::NineSlice(b) = self.sampling
            && (b.horizontal() >= r.width || b.vertical() >= r.height)
        {
            return None;
        }
        let count = usize::from(cols) * usize::from(rows);
        let cols = usize::from(cols);
        Some((0..count).map(move |n| {
            Rect::new(
                (n % cols) as i32 * w + r.left,
                (n / cols) as i32 * h + r.top,
                r.width,
                r.height,
            )
        }))
    }
}
impl From<PixelImage> for ImageSource {
    fn from(p: PixelImage) -> Self {
        Self::Pixels(p)
    }
}
impl From<PixelRef> for ImageSource {
    fn from(p: PixelRef) -> Self {
        PixelImage::new(p).into()
    }
}
impl ImageSource {
    /// Pixel declaration for bitmap and mask sources.
    pub fn pixels(&self) -> Option<&PixelImage> {
        match self {
            Self::Pixels(p) => Some(p),
            _ => None,
        }
    }
    pub(crate) fn freeze(&mut self) {
        if let Self::Pixels(p) = self
            && let Some(s) = &mut p.sheet
            && !matches!(s.mode, CellMode::Fixed(_))
        {
            s.mode = CellMode::Fixed(0);
        }
    }
    /// Active rate and frame count.
    pub fn animation(&self) -> Option<Playback> {
        self.pixels()?.animation()
    }
    pub(crate) fn sample(&mut self, elapsed: Duration) {
        if let Self::Pixels(p) = self
            && let Some((n, _)) = p.sample_at(elapsed)
            && let Some(s) = &mut p.sheet
            && let CellMode::Playing { sampled, .. } = &mut s.mode
        {
            *sampled = n;
        }
    }
}
impl PixelImage {
    /// Whether a movement transition selects this image's cell.
    pub fn follows_travel(&self) -> bool {
        self.sheet
            .as_ref()
            .is_some_and(|s| matches!(s.mode, CellMode::Travel { .. }))
    }

    /// Currently selected source rectangle.
    pub fn region(&self) -> Option<Rect> {
        self.frames()?
            .nth(self.sheet.as_ref().map_or(0, |s| s.current()))
    }
    /// Active playback rate and length.
    pub fn animation(&self) -> Option<Playback> {
        let CellMode::Playing { fps, .. } = self.sheet.as_ref()?.mode else {
            return None;
        };
        let fps = fps.get();
        let n = self.frames()?.len();
        (n > 1).then_some(Playback { fps, count: n })
    }
    /// Cell and delay until the next change.
    pub fn sample_at(&self, time: Duration) -> Option<(usize, Duration)> {
        Some(self.animation()?.sample(time))
    }
}

/// Validated animation timing shared by the host and renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Playback {
    fps: u16,
    count: usize,
}
impl Playback {
    /// Return the current cell and delay until the next cell.
    pub fn sample(self, time: Duration) -> (usize, Duration) {
        let fps = u128::from(self.fps);
        let phase = time.as_nanos() * fps;
        (
            (phase / 1_000_000_000 % self.count as u128) as usize,
            Duration::from_nanos((1_000_000_000 - phase % 1_000_000_000).div_ceil(fps) as u64),
        )
    }
}

/// Typed reference to a pre-embedded resource-pack bitmap.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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

/// How pixels are sampled inside the fitted rectangle.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord,
)]
pub enum ImageSampling {
    /// Resize the source region.
    #[default]
    Scale,
    /// Repeat at intrinsic size.
    Tile,
    /// Preserve corners and tile remaining regions.
    NineSlice(crate::Insets),
}
impl ImageSampling {
    /// Preserved borders in source coordinates.
    pub fn insets(self) -> crate::Insets {
        if let Self::NineSlice(b) = self {
            b
        } else {
            crate::Insets::ZERO
        }
    }
}
/// Response to an unsupported image operation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnsupportedPolicy {
    /// Report the incompatible request.
    #[default]
    Error,
    /// Omit the image without changing layout.
    Hide,
    /// Relax decorative color and pulse effects only.
    IgnoreEffects,
}
/// Placement policy when fitting an image or vector graphic inside a layout box.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum ImageFit {
    /// Stretch both dimensions to fill the destination.
    Fill,
    /// Fit without enlarging.
    ScaleDown,
    /// Preserve the aspect ratio and show the entire source.
    #[default]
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
                bounds.left.saturating_add((bounds.width - width) / 2),
                bounds.top.saturating_add((bounds.height - height) / 2),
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
                    bounds.left.saturating_add((bounds.width - target_w) / 2),
                    bounds.top.saturating_add((bounds.height - target_h) / 2),
                    target_w,
                    target_h,
                )
            }
        }
    }
}

/// Reusable image declaration shared by views and the painter.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[must_use]
#[serde(deny_unknown_fields)]
pub struct ImageSpec {
    /// Source artwork.
    pub(crate) source: ImageSource,
    /// Alignment within the box.
    pub(crate) anchor: crate::Anchor,
    /// Unsupported operation policy.
    pub(crate) unsupported: UnsupportedPolicy,
    /// RGB multiplier.
    pub(crate) tint: u32,
    /// Placement inside the content box.
    pub(crate) fit: ImageFit,
}
impl ImageSpec {
    /// Select a cell for the current lift, from rest (0) to fully raised (1).
    pub fn sample_travel(&mut self, weight: f64) {
        if let ImageSource::Pixels(p) = &mut self.source
            && let Some(Selection {
                size: [cols, rows],
                mode: CellMode::Travel { sampled: index },
            }) = &mut p.sheet
        {
            let last = (usize::from(*cols) * usize::from(*rows)).saturating_sub(1);
            *index = (weight.clamp(0., 1.) * last as f64).round() as usize;
        }
    }

    /// Selected artwork and pixel operations.
    pub fn source(&self) -> &ImageSource {
        &self.source
    }
    /// Image alignment.
    pub fn alignment(&self) -> crate::Anchor {
        self.anchor
    }
    /// RGB multiplier.
    pub fn tint_rgb(&self) -> u32 {
        self.tint
    }
    /// Scaling mode.
    pub fn fitting(&self) -> ImageFit {
        self.fit
    }
    /// Policy applied to unsupported operations.
    pub fn unsupported_policy(&self) -> UnsupportedPolicy {
        self.unsupported
    }
    pub(crate) fn reduce_motion(&mut self) {
        self.source.freeze();
    }

    /// Center the whole source in the available space.
    pub fn new(source: impl Into<ImageSource>) -> Self {
        let source = source.into();
        let fit = if source
            .pixels()
            .is_some_and(|p| p.sampling() != ImageSampling::Scale)
        {
            ImageFit::Fill
        } else {
            ImageFit::Contain
        };
        Self {
            source,
            anchor: Default::default(),
            unsupported: Default::default(),
            tint: 0xffffff,
            fit,
        }
    }
    /// Select how to handle unsupported rendering features.
    pub fn on_unsupported(mut self, policy: UnsupportedPolicy) -> Self {
        self.unsupported = policy;
        self
    }
    /// Set the scaling rule.
    pub fn fit(mut self, value: ImageFit) -> Self {
        self.fit = value;
        self
    }
    /// Align the fitted image.
    pub fn anchor(mut self, value: crate::Anchor) -> Self {
        self.anchor = value;
        self
    }
    /// Set the tint.
    pub fn tint(mut self, value: u32) -> Self {
        self.tint = value & 0xffffff;
        self
    }
    /// Intrinsic size of the selected region.
    pub fn natural_size(&self) -> [i32; 2] {
        self.source.natural_size()
    }
    /// Check artwork before layout can discard zero-sized content.
    ///
    /// # Errors
    /// Rejects invalid dimensions, source regions, borders and frame indices.
    pub fn validate(&self) -> Result<(), crate::EngineError> {
        self.source.validate()
    }
    /// Convert into a paint command.
    pub fn paint(self) -> Paint {
        Paint::Image(self)
    }
}
impl ImageSource {
    /// Validate source geometry.
    /// # Errors
    /// Rejects invalid sampling or geometry.
    pub fn validate(&self) -> Result<(), crate::EngineError> {
        let valid = if let Some(p) = self.pixels() {
            p.region().is_some()
                && !p
                    .sheet
                    .as_ref()
                    .is_some_and(|s| s.playing() && p.animation().is_none())
        } else {
            self.natural_size().iter().all(|&n| n > 0)
        };
        if !valid {
            return Err(crate::EngineError::Field(
                "invalid image dimensions, grid, crop, borders or frame".into(),
            ));
        }
        Ok(())
    }
}
impl<T: Into<ImageSource>> From<T> for ImageSpec {
    fn from(t: T) -> Self {
        Self::new(t)
    }
}
impl From<&ImageRef> for ImageSource {
    fn from(value: &ImageRef) -> Self {
        value.clone().into()
    }
}
impl From<ImageRef> for ImageSource {
    fn from(t: ImageRef) -> Self {
        PixelImage::new(t).into()
    }
}
impl From<NativeAsset> for ImageSource {
    fn from(t: NativeAsset) -> Self {
        Self::Native(t)
    }
}
impl From<Arc<VectorGraphic>> for ImageSource {
    fn from(t: Arc<VectorGraphic>) -> Self {
        Self::Vector(t)
    }
}
impl ImageSpec {
    /// Fit and align in logical coordinates.
    /// # Errors
    /// Reports coordinates outside the supported range.
    pub fn place(&self, b: Rect) -> Result<Rect, crate::EngineError> {
        let [w, h] = self.natural_size();
        if self.fit == ImageFit::Cover
            && (i64::from(b.width) * i64::from(h) > i64::from(i32::MAX) * i64::from(w)
                || i64::from(b.height) * i64::from(w) > i64::from(i32::MAX) * i64::from(h))
        {
            return Err(crate::EngineError::Field("image extent overflow".into()));
        }
        let mut r = self.fit.resolve(b, w, h);
        let [x, y] = self.anchor.axes();
        let offset = |o: i32, a: i32, z: i32, k: i32| {
            i32::try_from(i64::from(o) + (i64::from(a) - i64::from(z)) * i64::from(k + 1) / 2)
                .map_err(|_| crate::EngineError::Field("image position overflow".into()))
        };
        r.left = offset(b.left, b.width, r.width, x)?;
        r.top = offset(b.top, b.height, r.height, y)?;
        Ok(r)
    }
}

/// Registered alpha mask with intrinsic logical dimensions.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpriteRef {
    /// Registered mask name.
    pub name: String,
    /// Logical width.
    pub width: u16,
    /// Logical height.
    pub height: u16,
}
impl SpriteRef {
    /// Reference a named mask at its registered size.
    pub fn new(name: impl Into<String>, width: u16, height: u16) -> Self {
        Self {
            name: name.into(),
            width,
            height,
        }
    }
}
impl From<&SpriteRef> for ImageSource {
    fn from(value: &SpriteRef) -> Self {
        value.clone().into()
    }
}
impl From<SpriteRef> for ImageSource {
    fn from(sprite: SpriteRef) -> Self {
        PixelImage::new(sprite).into()
    }
}
impl ImageSource {
    /// Natural dimensions in logical pixels, independent of renderer and scale.
    pub fn natural_size(&self) -> [i32; 2] {
        if let Some(p) = self.pixels() {
            return p
                .frames()
                .and_then(|mut f| f.next())
                .map_or([0; 2], |r| [r.width, r.height]);
        }
        if let Self::Vector(g) = self {
            g.view_box_size()
        } else {
            [NativeAsset::SIDE; 2]
        }
    }
}

/// Read-only registration checks for layout and rendering.
pub trait PixelCatalog {
    /// Verify a typed resource reference.
    /// # Errors
    /// Rejects missing resources or mismatched dimensions.
    fn check_pixel(&self, resource: &PixelRef) -> Result<(), crate::EngineError>;
}
impl ImageSource {
    /// Validate the source and any bound pixel registration.
    /// # Errors
    /// Rejects invalid geometry or an unknown resource.
    pub fn check(&self, catalog: Option<&dyn PixelCatalog>) -> Result<(), crate::EngineError> {
        self.validate()?;
        if let (Some(c), Some(p)) = (catalog, self.pixels()) {
            c.check_pixel(p.resource())?;
        }
        Ok(())
    }
}
impl<A> crate::Node<A> {
    /// Check every image declaration before selecting visible branches.
    /// # Errors
    /// Reports invalid sources, including inactive states and hover content.
    pub fn check_images(
        &self,
        catalog: Option<&dyn PixelCatalog>,
    ) -> Result<(), crate::EngineError> {
        for source in self.image_sources() {
            source.check(catalog)?;
        }
        if let Some(skin) = &self.skin {
            for mask in [1, 2, 4] {
                let patch = skin.patch(mask);
                if let Some(crate::BackgroundPatch::Replace(crate::FillValue::Paint(
                    crate::Background::Image(spec),
                ))) = patch.background
                {
                    spec.source.check(catalog)?;
                }
                match patch.image {
                    Some(crate::ImagePatch::Replace(spec)) => spec.source.check(catalog)?,
                    Some(crate::ImagePatch::Source(src)) => src.check(catalog)?,
                    None => {}
                }
            }
        }
        for child in self
            .children
            .iter()
            .chain(self.variants.iter().map(|(_, v)| v))
        {
            child.check_images(catalog)?;
        }
        if let Some(tip) = &self.tooltip {
            tip.check_images(catalog)?;
        }
        Ok(())
    }
}
