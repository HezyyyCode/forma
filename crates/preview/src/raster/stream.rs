//! Decode pen advances and resolve placement before drawing any pixels.
use super::{Pixel, SCALE, blend};
use super::{RasterOptions, Target};
use crate::{PreviewBundle, PreviewError};
use forma_assets::{
    CarrierFont, CarrierSurface, GLYPH_START, GlyphPlacement, MaterialId, RunFont, positioning,
};
use forma_model::{Rect, ViewportFit};
use forma_render::{GlyphStream, RunContent, native_metrics};

struct Pen {
    anchor: forma_model::Anchor,
    canvas: Rect,
    x: i32,
    fraction: i32,
    baseline: i32,
}

impl Pen {
    fn step(&mut self, units: i32) {
        let total = self.fraction + units;
        let delta = (total + 32768).div_euclid(65536);
        self.x += delta;
        self.fraction = total - delta * 65536;
    }
    fn native(&mut self, advance: i32, width: i32, height: i32) -> Rect {
        // Native runs have no material ID. Encoded HUD positions lie below
        // the range of the flat canvas, whose maximum extent is 4096.
        let (left, top) = if self.x < -4096 {
            let (x, y) = positioning::decode(self.x);
            (
                x + (self.canvas.width - 960) * (self.anchor.axes()[0] + 1) / 2,
                y + (self.canvas.height - 540) * (self.anchor.axes()[1] + 1) / 2,
            )
        } else {
            (self.canvas.left + self.x, self.canvas.top + self.baseline)
        };
        self.x += advance;
        Rect::new(left, top, width, height)
    }

    fn asset(
        &mut self,
        color: u32,
        templates: &[positioning::ObjectTemplate],
        world: Option<forma_render::WorldImage>,
    ) -> positioning::ObjectQuad {
        if let Some(forma_render::WorldImage {
            mut bounds,
            angle,
            alpha,
        }) = world
        {
            bounds.left += ((f64::from(self.x) + f64::from(self.fraction) / 65536.)
                * f64::from(bounds.width)
                / 8.)
                .round() as i32;
            self.x += native_metrics::ASSET_ADVANCE;
            return positioning::ObjectQuad {
                bounds,
                visible: bounds,
                angle,
                alpha,
            };
        }
        if let Some(mut quad) = positioning::ObjectQuad::decode_with(self.x, color, templates) {
            let [ax, ay] = self.anchor.axes();
            for rect in [&mut quad.bounds, &mut quad.visible] {
                rect.left += (self.canvas.width - 960) * (ax + 1) / 2;
                rect.top += (self.canvas.height - 540) * (ay + 1) / 2;
            }
            self.x += native_metrics::ASSET_ADVANCE;
            return quad;
        }
        let bounds = self.native(
            native_metrics::ASSET_ADVANCE,
            native_metrics::ASSET_SIZE,
            native_metrics::ASSET_SIZE,
        );
        positioning::ObjectQuad {
            bounds,
            visible: bounds,
            angle: 0,
            alpha: 255,
        }
    }
}

/// Placement, clipping and material opacity shared by bitmap and vector glyphs.
pub(super) struct Blit {
    pub(super) bounds: Rect,
    pub(super) visible: Rect,
    pub(super) region: Rect,
    pub(super) tint: [u8; 3],
    pub(super) alpha: u16,
    pub(super) cutoff: u8,
}

// A projected bitmap is sampled in source space. Quantize shared edges once
// in destination pixels so adjacent tiles cannot leave gaps or overlap.
struct Projected {
    blit: Blit,
    scale: [f64; 2],
    offset: [f64; 2],
}
impl Projected {
    fn paint(
        self,
        target: &mut Target<'_>,
        scratch: &mut Vec<Pixel>,
        paint: impl FnOnce(&Blit, &mut Target<'_>),
    ) {
        let mut b = self.blit;
        if self.scale == [1., 1.] {
            paint(&b, target);
            return;
        }
        let screen = target.region;
        let edge = |x: i32, axis: usize| {
            ((self.offset[axis] + f64::from(x) * self.scale[axis]) * SCALE as f64 - 0.5).ceil()
                as i32
        };
        let left = edge(b.visible.left, 0).max(screen.left * SCALE as i32);
        let top = edge(b.visible.top, 1).max(screen.top * SCALE as i32);
        let right = edge(b.visible.right(), 0).min(screen.right() * SCALE as i32);
        let bottom = edge(b.visible.bottom(), 1).min(screen.bottom() * SCALE as i32);
        if left >= right || top >= bottom {
            return;
        }
        let stride = b.visible.width as usize * SCALE;
        scratch.resize(stride * b.visible.height as usize * SCALE, [0; 4]);
        scratch.fill([0; 4]);
        b.region = b.visible;
        paint(
            &b,
            &mut Target {
                pixels: scratch,
                region: b.region,
                stride,
            },
        );
        let sample = |v: i32, axis: usize, origin: i32, len: usize| {
            (((f64::from(v) + 0.5 - self.offset[axis] * SCALE as f64) / self.scale[axis]
                - f64::from(origin) * SCALE as f64) as usize)
                .min(len - 1)
        };
        for y in top..bottom {
            let sy = sample(y, 1, b.visible.top, scratch.len() / stride);
            let row = (y as usize - screen.top as usize * SCALE) * target.stride;
            for x in left..right {
                let sx = sample(x, 0, b.visible.left, stride);
                let [r, g, blue, a] = scratch[sy * stride + sx];
                blend(
                    &mut target.pixels[row + x as usize - screen.left as usize * SCALE],
                    [r, g, blue],
                    a,
                );
            }
        }
    }
}
struct Placement<'a> {
    bundle: &'a PreviewBundle,
    region: Rect,
    options: RasterOptions,
}

impl Placement<'_> {
    fn resolve(
        &self,
        pen: &Pen,
        placement: GlyphPlacement,
        width: u16,
        height: u16,
        mut tint: [u8; 3],
    ) -> Result<Option<Projected>, PreviewError> {
        let mut scale = [1., 1.];
        let mut offset = [0., 0.];
        let mut region = self.region;
        let ((left, top), clip, alpha) = match placement {
            GlyphPlacement::Flat(top) => (
                (
                    pen.canvas.left + pen.x,
                    pen.canvas.top + pen.baseline + i32::from(top),
                ),
                self.region,
                255,
            ),
            GlyphPlacement::Hud(id) => {
                let material = self
                    .bundle
                    .index()
                    .material_at(id)
                    .ok_or(PreviewError::InvalidMaterial)?;
                tint = material.effect.tint(self.options.elapsed_secs, tint);
                let opacity =
                    (material.effect.alpha(self.options.elapsed_secs) * 255.).round() as u16;
                let alpha = (opacity * u16::from(material.opacity) + 127) / 255;
                let (mut x, mut y) = positioning::decode(pen.x);
                let mut clip = material.clip;
                let w = pen.canvas.width;
                let h = pen.canvas.height;
                let sx = f64::from(w) / 960.;
                let sy = f64::from(h) / 540.;
                scale = match material.fit {
                    ViewportFit::Contain => [1., 1.],
                    ViewportFit::Cover => [sx.max(sy); 2],
                    ViewportFit::Fill => [sx, sy],
                };
                let [ax, ay] = pen.anchor.axes().map(|v| f64::from(v + 1));
                offset = [
                    ax * (f64::from(w) - 960. * scale[0]) / 2.,
                    ay * (f64::from(h) - 540. * scale[1]) / 2.,
                ];
                if material.canvas_fill {
                    let alpha = (alpha * (x / 3).clamp(0, 255) as u16 + 127) / 255;
                    let bounds = if material.fit == ViewportFit::Contain {
                        Rect::new(offset[0] as i32, offset[1] as i32, 960, 540)
                    } else {
                        pen.canvas
                    };
                    return Ok(bounds.intersect(region).map(|visible| Projected {
                        blit: Blit {
                            bounds,
                            visible,
                            region,
                            tint,
                            alpha,
                            cutoff: self.options.alpha_cutoff.unwrap_or(1).max(1),
                        },
                        scale: [1., 1.],
                        offset,
                    }));
                }
                if scale == [1., 1.] {
                    x += offset[0] as i32;
                    y += offset[1] as i32;
                    clip.left += offset[0] as i32;
                    clip.top += offset[1] as i32;
                } else {
                    region = clip;
                }
                ((x, y), clip, alpha)
            }
        };
        let bounds = Rect::new(left, top, width.into(), height.into());
        Ok(bounds
            .intersect(clip)
            .and_then(|area| area.intersect(region))
            .map(|visible| Projected {
                scale,
                offset,
                blit: Blit {
                    bounds,
                    visible,
                    region,
                    tint,
                    alpha,
                    cutoff: self.options.alpha_cutoff.unwrap_or(1).max(1),
                },
            }))
    }
}

fn carrier_placement(font: CarrierFont) -> Result<GlyphPlacement, PreviewError> {
    match font.surface {
        CarrierSurface::Hud => MaterialId::try_from(usize::from(font.variant))
            .map(GlyphPlacement::Hud)
            .map_err(|_| PreviewError::InvalidMaterial),
        CarrierSurface::Flat => {
            let ascent = forma_assets::flat_carrier_ascent(font.size, font.variant);
            Ok(GlyphPlacement::Flat((7 - ascent) as u16))
        }
    }
}

impl Target<'_> {
    pub(super) fn draw(
        &mut self,
        bundle: &PreviewBundle,
        stream: &GlyphStream,
        world: Option<forma_render::WorldImage>,
        canvas: Rect,
        line_stride: u16,
        options: RasterOptions,
    ) -> Result<(), PreviewError> {
        let placement = Placement {
            bundle,
            region: self.region,
            options,
        };
        let mut pen = Pen {
            anchor: Default::default(),
            x: 0,
            fraction: 0,
            baseline: 0,
            canvas,
        };
        let mut scratch = Vec::new();
        for run in &stream.runs {
            pen.anchor = run.anchor;
            let text = match &run.content {
                RunContent::AtlasSprite { atlas, sprite } => {
                    self.sprite(
                        pen.asset(run.color, bundle.index().object_templates(), world),
                        atlas,
                        sprite,
                    );
                    continue;
                }
                RunContent::PlayerHead { hat, .. } => {
                    self.head(
                        pen.asset(run.color, bundle.index().object_templates(), world),
                        *hat,
                    );
                    continue;
                }
                RunContent::Text(text) => text,
            };
            let [_, red, green, blue] = run.color.to_be_bytes();
            let tint = [red, green, blue];
            for code in text.chars() {
                if code == '\n' {
                    pen.x = 0;
                    pen.fraction = 0;
                    pen.baseline += i32::from(line_stride);
                    continue;
                }
                if let Some(advance) = positioning::advance(code) {
                    pen.x += advance;
                    continue;
                }
                if run.font == RunFont::Ui
                    && let Some(delta) = positioning::correction_units(code)
                {
                    pen.step(delta);
                    continue;
                }
                if let Some(f) = positioning::fraction(code) {
                    pen.step(i32::from(f));
                    continue;
                }
                match run.font {
                    RunFont::Native | RunFont::Uniform => {
                        let uniform = run.font == RunFont::Uniform;
                        let advance = bundle
                            .index()
                            .native_fonts()
                            .glyph(code, uniform)
                            .advance(run.bold);
                        let bounds = pen.native(0, (advance.ceil() - 1).max(1), 8);
                        pen.step(advance.units() as i32);
                        if !matches!(code, ' ' | '\u{200c}') && advance.units() > 0 {
                            self.character(bounds, code, tint, run.style());
                        }
                    }
                    RunFont::Carrier(font) => {
                        let (template, opacity) =
                            forma_vector::decode_char(code).ok_or(PreviewError::UnknownGlyph)?;
                        let side = u16::from(font.size);
                        let blit =
                            placement.resolve(&pen, carrier_placement(font)?, side, side, tint)?;
                        pen.x += i32::from(font.size) + 1;
                        if let Some(blit) = blit {
                            blit.paint(self, &mut scratch, |b, t| {
                                b.carrier(t, template, opacity, options.carrier_grid)
                            });
                        }
                    }
                    RunFont::Ui | RunFont::Hud => {
                        let index = u32::from(code)
                            .checked_sub(GLYPH_START)
                            .ok_or(PreviewError::UnknownSpace)?;
                        let (glyph, samples) = bundle
                            .texture(index as usize)
                            .ok_or(PreviewError::UnknownGlyph)?;
                        let blit = placement.resolve(
                            &pen,
                            glyph.placement,
                            glyph.width,
                            glyph.height,
                            tint,
                        )?;
                        pen.x += glyph.advance;
                        if let Some(blit) = blit {
                            blit.paint(self, &mut scratch, |b, t| {
                                b.texture(t.pixels, t.stride, glyph.density, samples)
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
