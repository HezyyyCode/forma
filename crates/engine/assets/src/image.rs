use crate::{DENSITY, Mask};
use forma_model::EngineError;

/// Straight-alpha RGBA8 bitmap for pre-embedded resource pack images.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Pixel width of the source bitmap.
    pub width: u16,
    /// Pixel height of the source bitmap.
    pub height: u16,
    /// Tightly packed red, green, blue and alpha samples in row-major order.
    pub rgba: Vec<u8>,
}

impl Image {
    /// Validate owned RGBA8 data and normalize reserved alpha values.
    ///
    /// # Errors
    ///
    /// Rejects zero dimensions, size overflow or a mismatched buffer length.
    pub fn from_rgba(width: u16, height: u16, mut rgba: Vec<u8>) -> Result<Self, EngineError> {
        let expected = usize::from(width)
            .checked_mul(usize::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| EngineError::Layout("image dimensions overflow".into()))?;
        if width == 0 || height == 0 || rgba.len() != expected {
            return Err(EngineError::Layout("invalid RGBA image dimensions".into()));
        }
        sanitize_alpha(&mut rgba);
        Ok(Self {
            width,
            height,
            rgba,
        })
    }

    /// Decode the first PNG frame to normalized RGBA8 pixels.
    ///
    /// # Errors
    ///
    /// Reports invalid PNG data, unsupported formats and unrepresentable dimensions.
    #[cfg(all(feature = "pack", not(target_arch = "wasm32")))]
    pub fn from_png(bytes: &[u8]) -> Result<Self, EngineError> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder
            .read_info()
            .map_err(|error| EngineError::Layout(format!("invalid PNG header: {error}")))?;
        let buf_len = reader
            .output_buffer_size()
            .ok_or_else(|| EngineError::Layout("PNG buffer size overflow".into()))?;
        let mut raw = vec![0; buf_len];
        let info = reader
            .next_frame(&mut raw)
            .map_err(|error| EngineError::Layout(format!("invalid PNG image data: {error}")))?;
        let width = u16::try_from(info.width)
            .map_err(|_| EngineError::Layout("PNG width exceeds 65535".into()))?;
        let height = u16::try_from(info.height)
            .map_err(|_| EngineError::Layout("PNG height exceeds 65535".into()))?;
        let pixels = &raw[..info.buffer_size()];
        let count = usize::from(width) * usize::from(height);
        let mut rgba = Vec::with_capacity(count * 4);
        match info.color_type {
            png::ColorType::Rgba => rgba.extend_from_slice(pixels),
            png::ColorType::Rgb => {
                for rgb in pixels.as_chunks::<3>().0 {
                    rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for ga in pixels.as_chunks::<2>().0 {
                    rgba.extend_from_slice(&[ga[0], ga[0], ga[0], ga[1]]);
                }
            }
            png::ColorType::Grayscale => {
                for &g in pixels {
                    rgba.extend_from_slice(&[g, g, g, 255]);
                }
            }
            png::ColorType::Indexed => {
                return Err(EngineError::Layout(
                    "unexpected indexed PNG after EXPAND".into(),
                ));
            }
        }
        Self::from_rgba(width, height, rgba)
    }

    /// Return a copy with the mask applied to each pixel's alpha channel.
    ///
    /// # Errors
    ///
    /// Rejects mismatched image and mask dimensions or invalid output data.
    pub fn masked(&self, mask: &Mask) -> Result<Self, EngineError> {
        if self.width == 0
            || self.height == 0
            || mask.alpha.len() != usize::from(self.width) * usize::from(self.height)
            || mask.alpha.len().checked_mul(4) != Some(self.rgba.len())
            || self.width != mask.width
            || self.height != mask.height
        {
            return Err(EngineError::Layout(
                "image mask dimensions do not match image".into(),
            ));
        }
        let mut rgba = self.rgba.clone();
        for (pixel, &alpha) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(&mask.alpha) {
            pixel[3] = ((u16::from(pixel[3]) * u16::from(alpha) + 127) / 255) as u8;
        }
        sanitize_alpha(&mut rgba);
        Ok(Self {
            width: self.width,
            height: self.height,
            rgba,
        })
    }
}

/// Reserve `alpha == 1` exclusively for vector carrier signature detection in `text.fsh`.
pub(crate) fn sanitize_alpha(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        if pixel[3] == 1 {
            pixel[3] = 2;
        }
    }
}

pub(crate) fn reduce_rgba(width: u16, height: u16, rgba: &[u8]) -> Vec<u8> {
    let scale = usize::from(DENSITY);
    let src_w = usize::from(width);
    let dst_w = src_w / scale;
    let dst_h = usize::from(height) / scale;
    let mut out = Vec::with_capacity(dst_w * dst_h * 4);
    for row_block in 0..dst_h {
        for col_block in 0..dst_w {
            let mut sum = [0_u32; 4];
            let mut alpha_sum = 0_u32;
            for dy in 0..scale {
                for dx in 0..scale {
                    let y = row_block * scale + dy;
                    let x = col_block * scale + dx;
                    let idx = (y * src_w + x) * 4;
                    let a = u32::from(rgba[idx + 3]);
                    alpha_sum += a;
                    sum[0] += u32::from(rgba[idx]) * a;
                    sum[1] += u32::from(rgba[idx + 1]) * a;
                    sum[2] += u32::from(rgba[idx + 2]) * a;
                    sum[3] += a;
                }
            }
            let samples = (scale * scale) as u32;
            let a = ((sum[3] + samples / 2) / samples) as u8;
            let [r, g, b] = std::num::NonZeroU32::new(alpha_sum).map_or([0, 0, 0], |nz| {
                [
                    ((sum[0] + nz.get() / 2) / nz) as u8,
                    ((sum[1] + nz.get() / 2) / nz) as u8,
                    ((sum[2] + nz.get() / 2) / nz) as u8,
                ]
            });
            out.extend_from_slice(&[r, g, b, if a == 1 { 2 } else { a }]);
        }
    }
    out
}

/// Source artwork with its immutable packing policy.
#[derive(Clone, Debug)]
#[must_use]
pub struct PixelRegistration<T> {
    pub(crate) data: T,
    pub(crate) density: u16,
    pub(crate) strategy: crate::PixelStrategy,
}
impl<T> From<T> for PixelRegistration<T> {
    fn from(data: T) -> Self {
        Self::new(data)
    }
}
impl<T> PixelRegistration<T> {
    /// Use standard density and precompile declared geometry.
    pub fn new(data: T) -> Self {
        Self {
            data,
            density: 1,
            strategy: Default::default(),
        }
    }
    /// Supply three physical samples per logical unit along each axis.
    pub fn dense(mut self) -> Self {
        self.density = DENSITY;
        self
    }
    /// Select the sampling strategy for this registration.
    pub fn strategy(mut self, strategy: crate::PixelStrategy) -> Self {
        self.strategy = strategy;
        self
    }
    /// Compute logical dimensions.
    /// # Errors
    /// Rejects incomplete cells or empty artwork.
    pub(crate) fn dimensions(&self, w: u16, h: u16) -> Result<[u16; 2], EngineError> {
        if w == 0 || h == 0 || !w.is_multiple_of(self.density) || !h.is_multiple_of(self.density) {
            return Err(EngineError::Field("invalid pixel dimensions".into()));
        }
        Ok([w / self.density, h / self.density])
    }
}
impl PixelRegistration<Image> {
    /// Check dimensions against a typed declaration.
    /// # Errors
    /// Rejects inconsistent physical dimensions.
    pub fn check(&self, target: &forma_model::ImageRef) -> Result<(), EngineError> {
        if self.dimensions(self.data.width, self.data.height)? != [target.width, target.height] {
            return Err(EngineError::Layout(format!(
                "incorrect dimensions for {}",
                target.name
            )));
        }
        Ok(())
    }
}

/// Register by name, or require a match with a typed declaration.
pub enum PixelTarget<R> {
    /// Infer logical dimensions from the source.
    Name(String),
    /// Check the name and logical dimensions of a declaration.
    Reference(R),
}
impl<R> From<String> for PixelTarget<R> {
    fn from(name: String) -> Self {
        Self::Name(name)
    }
}
impl<R> From<&str> for PixelTarget<R> {
    fn from(name: &str) -> Self {
        Self::Name(name.to_owned())
    }
}
impl<R: Clone> From<&R> for PixelTarget<R> {
    fn from(reference: &R) -> Self {
        Self::Reference(reference.clone())
    }
}
impl<R: Into<forma_model::PixelRef>> PixelTarget<R> {
    pub(crate) fn resolve(self, size: [u16; 2]) -> Result<String, EngineError> {
        match self {
            Self::Name(name) => Ok(name),
            Self::Reference(reference) => {
                let r = reference.into();
                if size != r.size() {
                    return Err(EngineError::Layout(format!(
                        "incorrect dimensions for {}",
                        r.name()
                    )));
                }
                Ok(r.name().to_owned())
            }
        }
    }
}
