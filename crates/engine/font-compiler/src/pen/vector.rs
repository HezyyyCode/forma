use super::{FlatRow, Glyphs, Pen, StampKind, tile_rect};
use crate::GlyphStyle;
use forma_assets::{
    CarrierFont, CarrierSurface, Glyph, GlyphPlacement, Ink, MaterialId, RunFont,
    positioning::flat_carrier_slot,
};
use forma_model::{
    Affine2, EngineError, FillRule, Fx, Path, Rect, VectorCommand, VectorGraphic, VectorPaint,
};
use forma_vector::{
    CellOp, VectorConfig, classify, encode_char, eval_half_plane, opacity_from_level,
    quantize_opacity,
};
use std::{cell::RefCell, collections::VecDeque, rc::Rc, sync::Arc};

// A solid fill's RGB never changes coverage. Keep geometry and alpha in the
// key, then apply the requested color when emitting cells for either surface.
#[derive(PartialEq, Eq)]
struct FillKey {
    view_box: [Fx; 4],
    path: Arc<Path>,
    rule: FillRule,
    alpha: u8,
    bounds: Rect,
    clip: Rect,
}

struct Cells {
    ops: Rc<Vec<CellOp>>,
    tint: Option<u32>,
}

impl Cells {
    fn iter(&self) -> impl Iterator<Item = CellOp> {
        self.ops.iter().cloned().map(|mut op| {
            if let Some(color) = self.tint {
                let (CellOp::Solid { rgb, .. } | CellOp::Edge { rgb, .. }) = &mut op;
                *rgb = color;
            }
            op
        })
    }
}

struct CachedFill {
    key: FillKey,
    ops: Rc<Vec<CellOp>>,
}

thread_local! {
    static FILLS: RefCell<VecDeque<CachedFill>> = const { RefCell::new(VecDeque::new()) };
}

fn cells(graphic: &VectorGraphic, bounds: Rect, clip: Rect, transform: Affine2) -> Cells {
    let classify = || {
        Rc::new(classify(
            graphic,
            bounds,
            clip,
            transform,
            VectorConfig::default(),
        ))
    };
    let uncached = || Cells {
        ops: classify(),
        tint: None,
    };
    let [VectorCommand::Fill { path, fill }] = &graphic.commands[..] else {
        return uncached();
    };
    let VectorPaint::Solid(argb) = fill.paint else {
        return uncached();
    };
    if transform != Affine2::IDENTITY || path.0.len() > 32 {
        return uncached();
    }
    let key = FillKey {
        view_box: graphic.view_box,
        path: Arc::clone(path),
        rule: fill.rule,
        alpha: (argb >> 24) as u8,
        bounds,
        clip,
    };
    let tint = Some(argb & 0x00ff_ffff);
    let hit = FILLS.with_borrow(|cache| {
        cache
            .iter()
            .rev()
            .find(|entry| entry.key == key)
            .map(|entry| Rc::clone(&entry.ops))
    });
    let ops = hit.unwrap_or_else(|| {
        let ops = classify();
        if ops.capacity() <= 1024 {
            FILLS.with_borrow_mut(|cache| {
                if cache.len() >= 128 {
                    cache.pop_front();
                }
                cache.push_back(CachedFill {
                    key,
                    ops: Rc::clone(&ops),
                });
            });
        }
        ops
    });
    Cells { ops, tint }
}

impl Pen<'_, '_> {
    pub(super) fn prepare_vector_tiles(&mut self, tag: MaterialId) -> Result<(), EngineError> {
        if let Glyphs::Collect(atlas) = &mut self.atlas
            && !self.prepared_vectors.contains(&tag)
        {
            atlas.require_tiles(GlyphPlacement::Hud(tag), forma_assets::TileSet::Full)?;
            self.prepared_vectors.push(tag);
        }
        Ok(())
    }

    pub(super) fn draw_vector(
        &mut self,
        graphic: &VectorGraphic,
        bounds: Rect,
        clip: Rect,
        extra_transform: Affine2,
    ) -> Result<(), EngineError> {
        let ops = cells(graphic, bounds, clip, extra_transform);
        if let Some(metrics) = self.flat_metrics {
            self.emit_flat_vector(&ops, clip, metrics.stride())
        } else {
            let mat = match self.material {
                Some(id) => id,
                None => match &mut self.atlas {
                    Glyphs::Collect(tx) => tx.material(Default::default())?,
                    Glyphs::Read(index) => index.material(Default::default())?,
                },
            };
            if matches!(self.atlas, Glyphs::Collect(_)) {
                self.prepare_vector_tiles(mat)?;
            }
            self.emit_hud_vector(&ops, mat)
        }
    }

    fn emit_hud_vector(&mut self, ops: &Cells, mat: MaterialId) -> Result<(), EngineError> {
        for op in ops.iter() {
            match op {
                CellOp::Solid { rect, alpha, rgb } => {
                    let ink = if alpha == 255 {
                        Ink::Solid
                    } else {
                        Ink::Coverage(alpha)
                    };
                    tile_rect(rect, |tile| {
                        let glyph = Glyph {
                            ink: ink.clone(),
                            width: u16::try_from(tile.width)
                                .map_err(|_| EngineError::Layout("width".into()))?,
                            height: u16::try_from(tile.height)
                                .map_err(|_| EngineError::Layout("height".into()))?,
                            placement: GlyphPlacement::Hud(mat),
                        };
                        let (code, advance) = match &mut self.atlas {
                            Glyphs::Collect(transaction) => transaction.intern_measured(glyph)?,
                            Glyphs::Read(index) => index.measure(&glyph)?,
                        };
                        self.output
                            .place(&mut self.recipe, tile.left, tile.top, code, advance, rgb)
                    })?;
                }
                CellOp::Edge {
                    rect,
                    size,
                    template,
                    opacity_level,
                    rgb,
                } => {
                    let code = encode_char(template, opacity_level);
                    let font = RunFont::Carrier(CarrierFont {
                        surface: CarrierSurface::Hud,
                        size,
                        variant: mat.raw(),
                    });
                    let advance = i32::from(size) + 1;
                    self.output.place_styled(
                        &mut self.recipe,
                        rect.left,
                        rect.top,
                        StampKind::Char(code),
                        advance,
                        rgb,
                        font,
                        GlyphStyle::default(),
                    )?;
                }
            }
        }
        Ok(())
    }

    fn emit_flat_vector(
        &mut self,
        ops: &Cells,
        clip: Rect,
        stride: u16,
    ) -> Result<(), EngineError> {
        let max_width = i32::from(self.output.profile.width);
        let s_i32 = i32::from(stride);
        for op in ops.iter() {
            match op {
                CellOp::Solid { rect, alpha, rgb } => {
                    let ink = if alpha == 255 {
                        Ink::Solid
                    } else {
                        Ink::Coverage(alpha)
                    };
                    tile_rect(rect, |tile| {
                        if tile.top < 0 {
                            return Ok(());
                        }
                        let row = tile.top / s_i32;
                        let offset = (tile.top % s_i32) as u16;
                        let glyph = Glyph {
                            ink: ink.clone(),
                            width: u16::try_from(tile.width)
                                .map_err(|_| EngineError::Layout("width".into()))?,
                            height: u16::try_from(tile.height)
                                .map_err(|_| EngineError::Layout("height".into()))?,
                            placement: GlyphPlacement::Flat(offset),
                        };
                        let (code, advance) = match &mut self.atlas {
                            Glyphs::Collect(transaction) => transaction.intern_measured(glyph)?,
                            Glyphs::Read(index) => index.measure(&glyph)?,
                        };
                        self.output.vector_row(FlatRow {
                            row,
                            left: tile.left,
                            right: tile.right(),
                            top: tile.top,
                            bottom: tile.bottom(),
                            kind: StampKind::Char(code),
                            advance,
                            color: rgb,
                            font: RunFont::Ui,
                            style: GlyphStyle::default(),
                        });
                        Ok(())
                    })?;
                }
                CellOp::Edge {
                    rect,
                    size,
                    template,
                    opacity_level,
                    rgb,
                } => {
                    if rect.left >= 0
                        && rect.left + i32::from(size) <= max_width
                        && let Some((row, variant)) = flat_carrier_slot(rect.top, size, stride)
                    {
                        let code = encode_char(template, opacity_level);
                        let font = RunFont::Carrier(CarrierFont {
                            surface: CarrierSurface::Flat,
                            size,
                            variant,
                        });
                        self.output.vector_row(FlatRow {
                            row,
                            left: rect.left,
                            right: rect.right(),
                            top: rect.top,
                            bottom: rect.bottom(),
                            kind: StampKind::Char(code),
                            advance: i32::from(size) + 1,
                            color: rgb,
                            font,
                            style: GlyphStyle::default(),
                        });
                        continue;
                    }
                    // Fallback for top-row cells where Minecraft font ascent would exceed height.
                    let base_op = u16::from(opacity_from_level(opacity_level));
                    let sf = f32::from(size);
                    for dy in 0..i32::from(size) {
                        for dx in 0..i32::from(size) {
                            let px = rect.left + dx;
                            let py = rect.top + dy;
                            if py < 0 || !clip.contains(f64::from(px) + 0.5, f64::from(py) + 0.5) {
                                continue;
                            }
                            let mut inside = 0_u16;
                            for sy in [0.25_f32, 0.75] {
                                for sx in [0.25_f32, 0.75] {
                                    let nx = (dx as f32 + sx) / sf;
                                    let ny = (dy as f32 + sy) / sf;
                                    if eval_half_plane(template, [nx, ny]) <= 0.0 {
                                        inside += 1;
                                    }
                                }
                            }
                            if inside == 0 {
                                continue;
                            }
                            let eff = ((base_op * inside + 2) / 4) as u8;
                            if eff < 32 {
                                continue;
                            }
                            let alpha = opacity_from_level(quantize_opacity(eff));
                            let ink = if alpha == 255 {
                                Ink::Solid
                            } else {
                                Ink::Coverage(alpha)
                            };
                            let row = py / s_i32;
                            let offset = (py % s_i32) as u16;
                            let glyph = Glyph {
                                ink,
                                width: 1,
                                height: 1,
                                placement: GlyphPlacement::Flat(offset),
                            };
                            let (code, advance) = match &mut self.atlas {
                                Glyphs::Collect(transaction) => {
                                    transaction.intern_measured(glyph)?
                                }
                                Glyphs::Read(index) => index.measure(&glyph)?,
                            };
                            self.output.vector_row(FlatRow {
                                row,
                                left: px,
                                right: px + 1,
                                top: py,
                                bottom: py + 1,
                                kind: StampKind::Char(code),
                                advance,
                                color: rgb,
                                font: RunFont::Ui,
                                style: GlyphStyle::default(),
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

impl super::Output<'_> {
    fn vector_row(&mut self, row: FlatRow) {
        if let Some(trace) = &mut self.trace {
            trace.push(super::Stamp {
                hide_unsupported: false,
                anchor: self.anchor,
                left: row.left,
                top: row.top,
                kind: row.kind.clone(),
                advance: row.advance,
                color: row.color,
                font: row.font,
                style: row.style,
            });
        }
        self.flat_rows.push(row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_model::{Corners, Fill};

    #[test]
    fn solid_fill_reuses_coverage_without_leaking_color_alpha_or_clip() {
        let bounds = Rect::new(0, 0, 48, 24);
        let path = Arc::new(Path::rounded_rect(bounds, Corners::uniform(7)));
        let sample = |color, alpha, clip| {
            let mut graphic = VectorGraphic::new(48., 24.);
            graphic.fill(Arc::clone(&path), Fill::alpha(color, alpha));
            let batch = cells(&graphic, bounds, clip, Affine2::IDENTITY);
            assert_eq!(
                batch.iter().collect::<Vec<_>>(),
                classify(
                    &graphic,
                    bounds,
                    clip,
                    Affine2::IDENTITY,
                    VectorConfig::default()
                )
            );
            batch.ops
        };
        let red = sample(0xff0000, 120, bounds);
        let blue = sample(0x0000ff, 120, bounds);
        assert!(Rc::ptr_eq(&red, &blue));
        assert!(!Rc::ptr_eq(&blue, &sample(0x0000ff, 255, bounds)));
        assert!(!Rc::ptr_eq(
            &blue,
            &sample(0x0000ff, 120, Rect::new(8, 4, 20, 16))
        ));
        assert!(sample(0xff0000, 0, bounds).is_empty());
    }
}
