use super::{Glyphs, Pen};
use forma_assets::{Ink, Mask, SliceKey, SlicePart};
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
                "nine-slice borders exceed source or target".into(),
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

fn uniform(mask: &Mask, horizontal: Axis, vertical: Axis) -> Option<u8> {
    let stride = usize::from(mask.width);
    let start = vertical.source as usize * stride + horizontal.source as usize;
    let value = mask.alpha[start];
    if !matches!(value, 0 | 255) {
        return None;
    }
    mask.alpha[start..]
        .chunks(stride)
        .take(vertical.period as usize)
        .all(|row| {
            row[..horizontal.period as usize]
                .iter()
                .all(|pixel| *pixel == value)
        })
        .then_some(value)
}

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
            Glyphs::Read(index) => Some(
                index
                    .recipe(key)
                    .ok_or_else(|| EngineError::MissingGlyph(format!("slice {key:?}")))?,
            ),
            Glyphs::Collect(transaction) => transaction.recipe(key),
        };
        if let Some(recipe) = recipe {
            for SlicePart(offset, row, code, advance) in recipe.iter().copied() {
                self.output.place(
                    &mut self.recipe,
                    bounds.left + offset,
                    bounds.top + row,
                    code,
                    advance,
                    color,
                )?;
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
    pub(super) fn nine_slice(
        &mut self,
        bounds: Rect,
        visible: Rect,
        sprite: &str,
        border: Insets,
        color: u32,
    ) -> Result<(), EngineError> {
        let rounded = match &self.atlas {
            Glyphs::Collect(transaction) => transaction.rounded(sprite, border.left),
            Glyphs::Read(index) => index.rounded(sprite, border.left),
        };
        if bounds == visible
            && bounds.height <= 256
            && border.left != 0
            && border == Insets::all(border.left)
            && rounded
            && bounds.width >= i32::from(border.left) * 2
            && bounds.height >= i32::from(border.left) * 2
        {
            return self.rounded_fill(bounds, border.left, color);
        }
        let key = SliceKey::new(
            sprite.into(),
            border,
            bounds,
            visible,
            self.placement(visible.top)?,
        );
        if self.replay(&key, bounds, color)? {
            return Ok(());
        }
        let Glyphs::Collect(transaction) = &self.atlas else {
            return Err(EngineError::InvalidState(
                "slice compilation requires an atlas",
            ));
        };
        let dense = transaction.texture_source(sprite).is_some();
        let source = transaction.sprite(sprite)?;
        let columns = Axis::split(
            source.width,
            bounds.left,
            bounds.width,
            border.left,
            border.right,
        )?;
        let rows = Axis::split(
            source.height,
            bounds.top,
            bounds.height,
            border.top,
            border.bottom,
        )?;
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
                if !dense {
                    match uniform(self.source(sprite, false)?, horizontal, vertical) {
                        Some(0) => continue,
                        Some(255) => {
                            self.fill(clipped, color)?;
                            continue;
                        }
                        _ => {}
                    }
                }
                let density = if dense {
                    i32::from(forma_assets::DENSITY)
                } else {
                    1
                };
                for part in tiles(clipped, density) {
                    let mask = self.source(sprite, dense)?;
                    let sample = |column: i32, row: i32| {
                        let horizontal = horizontal.sample(column / density) * density as usize
                            + (column % density) as usize;
                        let vertical = vertical.sample(row / density) * density as usize
                            + (row % density) as usize;
                        mask.alpha[vertical * usize::from(mask.width) + horizontal]
                    };
                    if let Some((rect, ink)) = tile(part, density, sample) {
                        self.stamp(rect, ink, color)?;
                    }
                }
            }
        }
        self.record(key)
    }
    fn source(&self, name: &str, dense: bool) -> Result<&Mask, EngineError> {
        match &self.atlas {
            Glyphs::Collect(transaction) if dense => transaction
                .texture_source(name)
                .ok_or_else(|| EngineError::MissingGlyph(name.into())),
            Glyphs::Collect(transaction) => transaction.sprite(name),
            Glyphs::Read(_) => Err(EngineError::InvalidState(
                "sprite source unavailable during replay",
            )),
        }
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
