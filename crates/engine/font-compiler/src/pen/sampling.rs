//! Missing recipes may be synthesized only from explicitly retained artwork.
use super::Pen;
use forma_assets::{Ink, SliceKey, SliceSource};
use forma_model::{EngineError, Rect};

/// Physical coordinates relative to the destination. Compress borders in logical
/// units first so that 1x and dense sources use the same corner boundaries.
pub(super) struct Axis {
    origin: i64,
    source: i64,
    target: i64,
    borders: Option<[i64; 4]>,
}
impl Axis {
    pub(super) fn new(
        origin: i32,
        source: i32,
        target: i32,
        borders: Option<(u16, u16)>,
        density: i32,
    ) -> Result<Self, EngineError> {
        let d = i64::from(density);
        let (source, target) = (i64::from(source), i64::from(target));
        if origin < 0
            || source <= 0
            || target <= 0
            || borders.is_some_and(|(l, r)| i64::from(l) + i64::from(r) >= source)
        {
            return Err(EngineError::Field("invalid image region".into()));
        }
        let borders = borders.map(|(a, b)| {
            let (a, b) = (i64::from(a), i64::from(b));
            let (l, r) = if target < a + b {
                let left = (target * a + (a + b) / 2) / (a + b);
                (left, target - left)
            } else {
                (a, b)
            };
            [a * d, b * d, l * d, r * d]
        });
        Ok(Self {
            origin: i64::from(origin) * d,
            source: source * d,
            target: target * d,
            borders,
        })
    }
    pub(super) fn at(&self, x: i64) -> usize {
        let offset = match self.borders {
            None => x * self.source / self.target,
            Some([a, _, l, _]) if x < l => x * a / l,
            Some([_, b, _, r]) if x >= self.target - r => {
                self.source - b + (x - (self.target - r)) * b / r
            }
            Some([a, b, l, _]) => a + (x - l) % (self.source - a - b),
        };
        (self.origin + offset) as usize
    }
}
impl Pen<'_, '_> {
    pub(super) fn sample_runtime(
        &mut self,
        image: &forma_assets::RuntimeImage,
        key: &SliceKey,
        bounds: Rect,
        tint: u32,
    ) -> Result<(), EngineError> {
        let missing = || EngineError::MissingGlyph(format!("slice {key:?}"));
        let SliceSource::Pixels {
            sampling,
            region: [x, y, width, height],
            ..
        } = &key.source
        else {
            return Err(missing());
        };
        let [x, y, width, height] = [*x, *y, *width, *height];

        let [w, h] = image.size().map(i32::from);
        if x.saturating_add(width) > w || y.saturating_add(height) > h {
            return Err(EngineError::Field("runtime crop outside image".into()));
        }
        let tiled = *sampling != forma_model::ImageSampling::Scale;
        let forma_model::Insets {
            left: l,
            top: t,
            right: r,
            bottom: b,
        } = sampling.insets();
        let d = i32::from(image.density());
        let horizontal = Axis::new(x, width, bounds.width, tiled.then_some((l, r)), d)?;
        let vertical = Axis::new(y, height, bounds.height, tiled.then_some((t, b)), d)?;
        let [left, top, cols, rows] = key.clip;
        let step = self.output.image_step;
        if step > 1 {
            self.output.stream.downsample = Some(step as u8);
        }
        let mut pending = std::collections::BTreeMap::<(i32, i32, u32, u8), Rect>::new();
        let mut next = std::collections::BTreeMap::new();
        for y0 in (top..top + rows).step_by(step as usize) {
            let end = (y0 + step).min(top + rows);
            let row = (y0 + end) / 2;
            let pixel = |col: i32| -> Result<_, EngineError> {
                let mut sum = [0u32; 4];
                for j in 0..d {
                    let sy = vertical.at(i64::from(row) * i64::from(d) + i64::from(j));
                    for i in 0..d {
                        let sx = horizontal.at(i64::from(col) * i64::from(d) + i64::from(i));
                        let [r, g, b, a] = image.pixel(sx, sy).ok_or_else(missing)?.map(u32::from);
                        sum[0] += r * a;
                        sum[1] += g * a;
                        sum[2] += b * a;
                        sum[3] += a;
                    }
                }
                let weight = sum[3].max(1);
                let samples = (d * d) as u32;
                let alpha = ((sum[3] + samples / 2) / samples) as u8;
                let [red, green, blue, _] = sum.map(|c| ((c + weight / 2) / weight) as u8);
                let channel =
                    |c: u8, shift: u32| (u32::from(c) * ((tint >> shift) & 255) + 127) / 255;
                let rgb = channel(red, 16) << 16 | channel(green, 8) << 8 | channel(blue, 0);
                let coverage = coverage(alpha);
                Ok((rgb, coverage))
            };
            let mut col = left;
            while col < left + cols {
                let start = col;
                let sample = |at: i32| pixel(at + (left + cols - at).min(step) / 2);
                let (rgb, alpha) = sample(col)?;
                col = (col + step).min(left + cols);
                while col < left + cols && sample(col)? == (rgb, alpha) {
                    col = (col + step).min(left + cols);
                }
                if alpha == 0 {
                    continue;
                }
                let key = (start, col, rgb, alpha);
                let mut rect = pending.remove(&key).unwrap_or_else(|| {
                    Rect::new(bounds.left + start, bounds.top + y0, col - start, 0)
                });
                rect.height += end - y0;
                next.insert(key, rect);
            }
            for ((_, _, rgb, alpha), rect) in pending.iter() {
                self.sample_rect(*rect, *rgb, *alpha)?;
            }
            pending.clear();
            std::mem::swap(&mut pending, &mut next);
        }
        for ((_, _, rgb, alpha), rect) in pending {
            self.sample_rect(rect, rgb, alpha)?;
        }
        Ok(())
    }
    fn sample_rect(&mut self, rect: Rect, rgb: u32, alpha: u8) -> Result<(), EngineError> {
        if self.material.is_some() {
            return self.tiles(rect, rgb, alpha);
        }
        for top in rect.top..rect.bottom() {
            self.row_strip(
                Rect {
                    top,
                    height: 1,
                    ..rect
                },
                rgb,
                alpha,
            )?;
        }
        Ok(())
    }
    pub(super) fn row_strip(&mut self, rect: Rect, rgb: u32, alpha: u8) -> Result<(), EngineError> {
        super::tile_rect(rect, |rect| {
            let stride = i32::from(
                self.flat_metrics
                    .ok_or(EngineError::InvalidState("flat sampling without metrics"))?
                    .stride(),
            );
            let glyph = forma_assets::Glyph {
                width: rect.width as u16,
                height: 1,
                ink: if alpha == 255 {
                    Ink::Solid
                } else {
                    Ink::Coverage(alpha)
                },
                placement: forma_assets::GlyphPlacement::Flat((rect.top % stride) as u16),
            };
            let index = match &self.atlas {
                super::Glyphs::Collect(tx) => tx.index(),
                super::Glyphs::Read(i) => *i,
            };
            let (code, advance) = index.measure(&glyph)?;
            let kind = super::StampKind::Char(code);
            let font = forma_assets::RunFont::Ui;
            if let Some(trace) = &mut self.output.trace {
                trace.push(super::Stamp {
                    hide_unsupported: false,
                    anchor: self.output.anchor,
                    left: rect.left,
                    top: rect.top,
                    kind: kind.clone(),
                    advance,
                    color: rgb,
                    font,
                    style: Default::default(),
                });
            }
            self.output.profile.check_budget(
                "flat image glyphs",
                self.output.flat_rows.len() + 1,
                self.output.profile.budget.glyphs,
            )?;
            self.output.flat_rows.push(super::FlatRow {
                row: rect.top / stride,
                left: rect.left,
                right: rect.right(),
                top: rect.top,
                bottom: rect.bottom(),
                kind,
                advance,
                color: rgb,
                font,
                style: Default::default(),
            });
            Ok(())
        })
    }

    // Absolute glyphs normally precede line breaks. Promote only glyphs
    // that must paint over content already bound to a later client row.
    pub(super) fn place_glyph(
        &mut self,
        left: i32,
        top: i32,
        code: char,
        advance: i32,
        color: u32,
    ) -> Result<(), EngineError> {
        if self.output.ordered {
            let index = match &mut self.atlas {
                super::Glyphs::Collect(tx) => {
                    tx.retain_sample(code)?;
                    tx.index()
                }
                super::Glyphs::Read(i) => *i,
            };
            let sample = index.sample(code)?;
            let area = Rect::new(left, top, sample.width.into(), sample.height.into());
            if sample.solid {
                self.output.flat_rows.retain(|r| {
                    !(left <= r.left
                        && top <= r.top
                        && area.right() >= r.right
                        && area.bottom() >= r.bottom)
                });
            }
            if self.output.flat_rows.iter().any(|r| {
                left < r.right && area.right() > r.left && top < r.bottom && area.bottom() > r.top
            }) {
                let sample = sample.clone();
                use forma_assets::SamplePixels;
                let pixel = |x: i32, y: i32| -> Result<_, EngineError> {
                    let n = ((y - top) * area.width + x - left) as usize;
                    if sample.solid {
                        return Ok((color, 255));
                    }
                    if let Some(a) = sample.uniform {
                        return Ok((color, a));
                    }
                    let (rgb, a) = match sample.pixels.as_ref().ok_or(EngineError::Unavailable(
                        "missing dialog composition sample",
                    ))? {
                        SamplePixels::Alpha(v) => (color, v[n]),
                        SamplePixels::Rgba(v) => {
                            let c = |i: usize, shift: u32| {
                                ((u32::from(v[n * 4 + i]) * ((color >> shift) & 255) + 127) / 255)
                                    << shift
                            };
                            (c(0, 16) | c(1, 8) | c(2, 0), v[n * 4 + 3])
                        }
                    };
                    Ok((rgb, coverage(a)))
                };
                for y in top..area.bottom() {
                    let mut x = left;
                    while x < area.right() {
                        let start = x;
                        let (rgb, a) = pixel(x, y)?;
                        x += 1;
                        while x < area.right() && pixel(x, y)? == (rgb, a) {
                            x += 1
                        }
                        if a != 0 {
                            self.row_strip(Rect::new(start, y, x - start, 1), rgb, a)?;
                        }
                    }
                }
                return Ok(());
            }
        }
        self.output
            .place(&mut self.recipe, left, top, code, advance, color)
    }
}
fn coverage(alpha: u8) -> u8 {
    match alpha {
        0..=31 => 0,
        32..=95 => 64,
        96..=159 => 128,
        160..=223 => 192,
        _ => 255,
    }
}
