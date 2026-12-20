use super::{Glyphs, Pen, nine_slice::tiles};
use forma_assets::{Ink, SliceKey, SliceSource};
use forma_model::{EngineError, Rect};

use super::{nine_slice::tile, sampling::Axis};
use forma_model::{ImageSampling, PixelRef};
fn emit_rgba_tile(
    part: Rect,
    density: i32,
    sample: impl Fn(i32, i32) -> [u8; 4],
) -> Option<(Rect, Ink)> {
    let stride = part.width * density;
    let rows = part.height * density;
    let mut data = Vec::with_capacity((stride * rows * 4) as usize);
    let mut last = 0;
    for row in 0..rows {
        for col in 0..stride {
            let mut px = sample(part.left * density + col, part.top * density + row);
            if px[3] == 1 {
                px[3] = 2;
            }
            if px[3] != 0 {
                last = last.max(col + 1);
            }
            data.extend_from_slice(&px);
        }
    }
    if last == 0 {
        return None;
    }
    let mut part = part;
    part.width = (last + density - 1) / density;
    let used = (part.width * density * 4) as usize;
    let stride = (stride * 4) as usize;
    if used < stride {
        for row in 1..rows as usize {
            data.copy_within(row * stride..row * stride + used, row * used);
        }
        data.truncate(rows as usize * used);
    }
    let ink = if density == 1 {
        Ink::Rgba(data.into())
    } else {
        Ink::DenseRgba(data.into())
    };
    Some((part, ink))
}

impl Pen<'_, '_> {
    // Compile alternate frames against the same material and clip without
    // affecting current output, placement cursors or the visible glyph budget.
    pub(super) fn collect_frames(
        &mut self,
        sheet: &forma_model::PixelImage,
        bounds: Rect,
        visible: Rect,
        current: Rect,
        tint: u32,
    ) -> Result<(), EngineError> {
        let Glyphs::Collect(tx) = &mut self.atlas else {
            return Ok(());
        };
        if tx.index().resource(sheet.resource())?.strategy() == forma_assets::PixelStrategy::Runtime
        {
            return Ok(());
        }
        let profile = self.output.profile;
        let mut scratch = Pen::new(
            Glyphs::Collect(tx),
            profile,
            self.recipe.as_ref().map(|_| super::GlyphRecipe::default()),
        );
        scratch.material = self.material;
        scratch.flat_metrics = self.flat_metrics;
        scratch.retained = self.retained;
        scratch.output.anchor = self.output.anchor;
        for region in sheet
            .frames()
            .ok_or(EngineError::InvalidState("invalid sheet"))?
        {
            if region == current {
                continue;
            }
            let key =
                scratch.pixel_key(bounds, visible, sheet.resource(), region, sheet.sampling())?;
            if let Glyphs::Collect(tx) = &mut scratch.atlas
                && tx.recipe(&key).is_none()
            {
                tx.charge_frame(sheet.resource().name())?;
                scratch.pixels(
                    bounds,
                    visible,
                    sheet.resource(),
                    region,
                    sheet.sampling(),
                    tint,
                )?;
                scratch.output = super::Output::new(profile);
                scratch.output.anchor = self.output.anchor;
                if let Some(recipe) = &mut scratch.recipe {
                    recipe.0.clear();
                }
            }
            if (self.retained.is_some() || self.output.trace.is_some() || self.output.ordered)
                && let Glyphs::Collect(tx) = &mut scratch.atlas
            {
                tx.retain_recipe(&key)?;
            }
        }
        Ok(())
    }

    fn pixel_key(
        &self,
        bounds: Rect,
        visible: Rect,
        resource: &PixelRef,
        region: Rect,
        sampling: ImageSampling,
    ) -> Result<SliceKey, EngineError> {
        Ok(SliceKey::new(
            SliceSource::Pixels {
                resource: resource.clone(),
                region: [region.left, region.top, region.width, region.height],
                sampling,
            },
            bounds,
            visible,
            self.placement(visible.top)?,
        ))
    }

    pub(super) fn pixels(
        &mut self,
        bounds: Rect,
        visible: Rect,
        resource: &PixelRef,
        region: Rect,
        sampling: ImageSampling,
        tint: u32,
    ) -> Result<(), EngineError> {
        let target = self
            .material
            .map(forma_assets::SamplingTarget::Hud)
            .or_else(|| {
                self.flat_metrics.map(|metrics| match metrics {
                    super::FlatMetrics::Dialog => forma_assets::SamplingTarget::Dialog,
                    super::FlatMetrics::World => forma_assets::SamplingTarget::World,
                })
            });
        if let Some(target) = target {
            match &mut self.atlas {
                Glyphs::Collect(tx) if tx.index().resource(resource)?.retained() => {
                    tx.require_sampling(target)?
                }
                Glyphs::Read(index)
                    if index.runtime_image(resource).is_some()
                        && !index.supports_sampling(target) =>
                {
                    return Err(EngineError::MissingGlyph(format!(
                        "sampling target {target:?}"
                    )));
                }
                _ => {}
            }
        }
        let index = match &self.atlas {
            Glyphs::Read(i) => *i,
            Glyphs::Collect(t) => t.index(),
        };
        let [w, h] = index.resource(resource)?.size().map(i32::from);
        let full = Rect::new(0, 0, w, h);
        if full.intersect(region) != Some(region) {
            return Err(EngineError::Field("invalid image source".into()));
        }
        let tiled = sampling != ImageSampling::Scale;
        let border = sampling.insets();
        let key = self.pixel_key(bounds, visible, resource, region, sampling)?;
        if index.resource(resource)?.strategy() == forma_assets::PixelStrategy::Runtime {
            let data = index.resource(resource)?.clone();
            return self.sample_runtime(&data, &key, bounds, tint);
        }
        if self.replay(&key, bounds, tint)? {
            return Ok(());
        }
        let Glyphs::Collect(tx) = &self.atlas else {
            return Err(EngineError::InvalidState("missing image recipe"));
        };
        let density = i32::from(tx.index().resource(resource)?.density());
        let x = Axis::new(
            region.left,
            region.width,
            bounds.width,
            tiled.then_some((border.left, border.right)),
            density,
        )?;
        let y = Axis::new(
            region.top,
            region.height,
            bounds.height,
            tiled.then_some((border.top, border.bottom)),
            density,
        )?;
        self.capture = Some((bounds, Vec::new()));
        for part in tiles(visible, density) {
            let Glyphs::Collect(tx) = &self.atlas else {
                unreachable!()
            };
            let (stride, data) = match resource {
                PixelRef::Bitmap(i) => {
                    let (_, img) = tx.image(&i.name)?;
                    (usize::from(img.width), img.rgba.as_slice())
                }
                PixelRef::Mask(s) => {
                    let mask = tx.sprite(&s.name)?;
                    (usize::from(mask.width), mask.alpha.as_slice())
                }
            };
            let offset = |col: i32, row: i32| {
                let relative =
                    |n: i32, start: i32| i64::from(n) - i64::from(start) * i64::from(density);
                y.at(relative(row, bounds.top)) * stride + x.at(relative(col, bounds.left))
            };
            let result = match resource {
                PixelRef::Mask(_) => tile(part, density, |c, r| data[offset(c, r)]),
                PixelRef::Bitmap(_) => emit_rgba_tile(part, density, |c, r| {
                    let i = offset(c, r) * 4;
                    [data[i], data[i + 1], data[i + 2], data[i + 3]]
                }),
            };
            if let Some((rect, ink)) = result {
                self.stamp(rect, ink, tint)?
            }
        }
        self.record(key)
    }
}
