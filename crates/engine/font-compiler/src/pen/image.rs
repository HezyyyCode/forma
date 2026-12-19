use super::{Glyphs, Pen, nine_slice::tiles};
use forma_assets::{Ink, SliceKey, SliceSource};
use forma_model::{EngineError, Insets, Rect};

#[derive(Clone, Copy)]
struct Axis {
    source: i32,
    period: i32,
    start: i32,
    length: i32,
}

impl Axis {
    fn split(
        source: u16,
        start: i32,
        length: i32,
        leading: u16,
        trailing: u16,
    ) -> Result<[Self; 3], EngineError> {
        let source = i32::from(source);
        let leading = i32::from(leading);
        let trailing = i32::from(trailing);
        let fixed = leading + trailing;
        if source <= fixed || length < fixed {
            return Err(EngineError::Layout(
                "image nine-slice borders exceed source or target".into(),
            ));
        }
        Ok([
            Self {
                source: 0,
                period: leading,
                start,
                length: leading,
            },
            Self {
                source: leading,
                period: source - fixed,
                start: start + leading,
                length: length - fixed,
            },
            Self {
                source: source - trailing,
                period: trailing,
                start: start + length - trailing,
                length: trailing,
            },
        ])
    }

    fn sample(self, position: i32) -> usize {
        (self.source + (position - self.start) % self.period) as usize
    }
}

fn emit_rgba_tile(
    part: Rect,
    density: i32,
    sample: impl Fn(i32, i32) -> [u8; 4],
) -> Option<(Rect, Ink)> {
    let stride = part.width * density;
    let rows = part.height * density;
    let mut data = Vec::with_capacity((stride * rows * 4) as usize);
    let mut non_empty = false;
    let mut right_has_ink = false;
    let right_start = (part.width - 1) * density;
    for row in 0..rows {
        for col in 0..stride {
            let mut px = sample(part.left * density + col, part.top * density + row);
            if px[3] == 1 {
                px[3] = 2;
            }
            if px[3] != 0 {
                non_empty = true;
                if col >= right_start {
                    right_has_ink = true;
                }
            }
            data.extend_from_slice(&px);
        }
    }
    if !non_empty {
        return None;
    }
    if !right_has_ink {
        // Keep a nearly invisible anchor pixel in the rightmost column so Minecraft
        // advances by the full logical tile width without visual artifact.
        let top_right = ((stride - 1) * 4) as usize;
        data[top_right..top_right + 4].copy_from_slice(&[0, 0, 0, 2]);
    }
    let ink = if density == 1 {
        Ink::Rgba(data.into())
    } else {
        Ink::DenseRgba(data.into())
    };
    Some((part, ink))
}

impl Pen<'_, '_> {
    pub(super) fn image(
        &mut self,
        bounds: Rect,
        visible: Rect,
        name: &str,
        source: Option<Rect>,
        tint: u32,
    ) -> Result<(), EngineError> {
        let key = SliceKey::new(
            SliceSource::Image {
                name: name.to_owned(),
                source: source.map(|r| [r.left, r.top, r.width, r.height]),
            },
            Insets::default(),
            bounds,
            visible,
            self.placement(visible.top)?,
        );
        self.stamp_image_with_key(key, bounds, visible, name, source, tint)
    }

    fn stamp_image_with_key(
        &mut self,
        key: SliceKey,
        bounds: Rect,
        visible: Rect,
        name: &str,
        source: Option<Rect>,
        tint: u32,
    ) -> Result<(), EngineError> {
        if self.replay(&key, bounds, tint)? {
            return Ok(());
        }
        let Glyphs::Collect(transaction) = &self.atlas else {
            return Err(EngineError::InvalidState(
                "image compilation requires an atlas",
            ));
        };
        let (density_u16, image) = transaction.image(name)?;
        let density = i32::from(density_u16);
        let logical_w = i32::from(image.width) / density;
        let logical_h = i32::from(image.height) / density;
        let crop = source.unwrap_or_else(|| Rect::new(0, 0, logical_w, logical_h));
        if crop.left < 0
            || crop.top < 0
            || crop.width <= 0
            || crop.height <= 0
            || crop.right() > logical_w
            || crop.bottom() > logical_h
        {
            return Err(EngineError::Layout(format!(
                "invalid image source crop for {name}"
            )));
        }
        let img_w = usize::from(image.width);
        let src_left = crop.left * density;
        let src_top = crop.top * density;
        let src_w = crop.width * density;
        let src_h = crop.height * density;
        let dst_left = bounds.left * density;
        let dst_top = bounds.top * density;
        let dst_w = (bounds.width * density).max(1);
        let dst_h = (bounds.height * density).max(1);
        let exact = src_w == dst_w && src_h == dst_h;
        let rgba = image.rgba.clone();

        self.capture = Some((bounds, Vec::new()));
        for part in tiles(visible, density) {
            let sample = |col: i32, row: i32| -> [u8; 4] {
                let lx = col - dst_left;
                let ly = row - dst_top;
                let (sx, sy) = if exact {
                    (src_left + lx, src_top + ly)
                } else {
                    (
                        src_left + ((i64::from(lx) * i64::from(src_w)) / i64::from(dst_w)) as i32,
                        src_top + ((i64::from(ly) * i64::from(src_h)) / i64::from(dst_h)) as i32,
                    )
                };
                let sx = sx.clamp(src_left, src_left + src_w - 1) as usize;
                let sy = sy.clamp(src_top, src_top + src_h - 1) as usize;
                let idx = (sy * img_w + sx) * 4;
                [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
            };
            if let Some((rect, ink)) = emit_rgba_tile(part, density, sample) {
                self.stamp(rect, ink, tint)?;
            }
        }
        self.record(key)
    }

    pub(super) fn image_nine_slice(
        &mut self,
        bounds: Rect,
        visible: Rect,
        name: &str,
        border: Insets,
        tint: u32,
    ) -> Result<(), EngineError> {
        let key = SliceKey::new(
            SliceSource::Image {
                name: name.to_owned(),
                source: None,
            },
            border,
            bounds,
            visible,
            self.placement(visible.top)?,
        );
        if self.replay(&key, bounds, tint)? {
            return Ok(());
        }
        let Glyphs::Collect(transaction) = &self.atlas else {
            return Err(EngineError::InvalidState(
                "image nine-slice compilation requires an atlas",
            ));
        };
        let (density_u16, image) = transaction.image(name)?;
        let density = i32::from(density_u16);
        let logical_w = image.width / density_u16;
        let logical_h = image.height / density_u16;
        let columns = Axis::split(
            logical_w,
            bounds.left,
            bounds.width,
            border.left,
            border.right,
        )?;
        let rows = Axis::split(
            logical_h,
            bounds.top,
            bounds.height,
            border.top,
            border.bottom,
        )?;
        let img_w = usize::from(image.width);
        let rgba = image.rgba.clone();
        self.capture = Some((bounds, Vec::new()));
        for vertical in rows {
            for horizontal in columns {
                let patch = Rect::new(
                    horizontal.start,
                    vertical.start,
                    horizontal.length,
                    vertical.length,
                );
                let Some(clipped) = patch.intersect(visible) else {
                    continue;
                };
                for part in tiles(clipped, density) {
                    let sample = |col: i32, row: i32| -> [u8; 4] {
                        let sx = horizontal.sample(col / density) * density as usize
                            + (col % density) as usize;
                        let sy = vertical.sample(row / density) * density as usize
                            + (row % density) as usize;
                        let idx = (sy * img_w + sx) * 4;
                        [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
                    };
                    if let Some((rect, ink)) = emit_rgba_tile(part, density, sample) {
                        self.stamp(rect, ink, tint)?;
                    }
                }
            }
        }
        self.record(key)
    }
}
