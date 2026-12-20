use super::{Glyphs, Pen};
use forma_assets::{Ink, SliceKey, SlicePart};
use forma_model::{EngineError, Rect};

pub(super) fn tiles(visible: Rect, density: i32) -> impl Iterator<Item = Rect> {
    let side = 256 / density;
    (visible.top..visible.bottom())
        .step_by(side as usize)
        .flat_map(move |top| {
            (visible.left..visible.right())
                .step_by(side as usize)
                .map(move |left| {
                    Rect::new(
                        left,
                        top,
                        (visible.right() - left).min(side),
                        (visible.bottom() - top).min(side),
                    )
                })
        })
}

pub(super) fn tile(
    mut bounds: Rect,
    density: i32,
    sample: impl Fn(i32, i32) -> u8,
) -> Option<(Rect, Ink)> {
    let stride = bounds.width * density;
    let rows = bounds.height * density;
    let mut data = Vec::with_capacity((stride * rows) as usize);
    let mut last = 0;
    let mut opaque = true;
    for row in 0..rows {
        for column in 0..stride {
            let value = sample(bounds.left * density + column, bounds.top * density + row);
            if value != 0 {
                last = last.max(column + 1);
            }
            opaque &= value == 255;
            data.push(value);
        }
    }
    if last == 0 {
        return None;
    }
    if opaque {
        return Some((bounds, Ink::Solid));
    }
    bounds.width = (last + density - 1) / density;
    let used = bounds.width * density;
    if used < stride {
        for row in 1..rows {
            let start = row * stride;
            data.copy_within(
                start as usize..(start + used) as usize,
                (row * used) as usize,
            );
        }
        data.truncate((used * rows) as usize);
    }
    let ink = if density == 1 {
        Ink::Mask(data.into())
    } else {
        Ink::Dense(data.into())
    };
    Some((bounds, ink))
}

impl Pen<'_, '_> {
    pub(super) fn replay(
        &mut self,
        key: &SliceKey,
        bounds: Rect,
        color: u32,
    ) -> Result<bool, EngineError> {
        let recipe = match &self.atlas {
            Glyphs::Read(index) => match index.recipe(key) {
                Some(recipe) => Some(recipe),
                None => {
                    let forma_assets::SliceSource::Pixels { resource, .. } = &key.source else {
                        return Err(EngineError::MissingGlyph(format!("slice {key:?}")));
                    };
                    let image = index
                        .runtime_image(resource)
                        .ok_or_else(|| EngineError::MissingGlyph(format!("slice {key:?}")))?;
                    self.sample_runtime(image, key, bounds, color)?;
                    return Ok(true);
                }
            },
            Glyphs::Collect(transaction) => transaction.recipe(key),
        };
        if let Some(recipe) = recipe {
            if !self.output.ordered {
                for &SlicePart(x, y, c, a) in recipe {
                    self.output.place(
                        &mut self.recipe,
                        bounds.left + x,
                        bounds.top + y,
                        c,
                        a,
                        color,
                    )?;
                }
                return Ok(true);
            }
            let parts = recipe.to_vec();
            for SlicePart(offset, row, code, advance) in parts {
                self.place_glyph(bounds.left + offset, bounds.top + row, code, advance, color)?;
            }
            return Ok(true);
        }
        Ok(false)
    }
    pub(super) fn record(&mut self, key: SliceKey) -> Result<(), EngineError> {
        if let (Glyphs::Collect(transaction), Some((_, parts))) =
            (&mut self.atlas, self.capture.take())
        {
            transaction.record(key, parts)?;
        }
        Ok(())
    }
}
impl Pen<'_, '_> {
    pub(super) fn rounded_fill(
        &mut self,
        bounds: Rect,
        radius: u16,
        color: u32,
    ) -> Result<(), EngineError> {
        let edge = i32::from(radius);
        for right in [false, true] {
            let left = if right {
                bounds.right() - edge
            } else {
                bounds.left
            };
            self.stamp(
                Rect::new(left, bounds.top, edge, bounds.height),
                Ink::RoundEdge { right },
                color,
            )?;
        }
        self.fill(
            Rect::new(
                bounds.left + edge,
                bounds.top,
                bounds.width - 2 * edge,
                bounds.height,
            ),
            color,
        )
    }
}
