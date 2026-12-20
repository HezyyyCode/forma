pub(crate) mod hud;
#[cfg(feature = "build")]
mod illustrations;
#[cfg(feature = "build")]
mod vectors;

#[cfg(feature = "build")]
use forma::assets::{Atlas, Image, Mask};
use forma::model::{Background, ImageRef, Insets, Node, Paint, Rect};
#[cfg(feature = "build")]
use forma::model::{DENSITY, EngineError};

pub(crate) const MAP_MARGIN: i32 = 192;
pub(crate) const MAP_TILE: i32 = 64;
pub(crate) const MAP_SIZE: [u16; 2] =
    [(512 + 2 * MAP_MARGIN) as u16, (320 + 2 * MAP_MARGIN) as u16];

pub(crate) const ISLAND_SIDE: u16 = 216;
pub(crate) const ICON: u16 = 18;

// Use the same border for the packaged mask and its nine-slice instances.
#[derive(Clone, Copy)]
pub(crate) struct Surface {
    name: &'static str,
    pub radius: u8,
}

impl Surface {
    const fn new(name: &'static str, radius: u8) -> Self {
        Self { name, radius }
    }

    pub(crate) fn background(self, color: u32) -> Background {
        Background::Image(
            forma::model::ImageSpec::new(
                forma::model::PixelImage::new(forma::model::SpriteRef::new(
                    self.name,
                    2 * u16::from(self.radius) + 1,
                    2 * u16::from(self.radius) + 1,
                ))
                .nine_slice(Insets::all(self.radius.into())),
            )
            .tint(color),
        )
    }

    pub(crate) fn tint(self, color: u32) -> Paint {
        Paint::Image(
            forma::model::ImageSpec::new(
                forma::model::PixelImage::new(forma::model::SpriteRef::new(
                    self.name,
                    2 * u16::from(self.radius) + 1,
                    2 * u16::from(self.radius) + 1,
                ))
                .nine_slice(Insets::all(self.radius.into())),
            )
            .tint(color),
        )
    }
}

pub(crate) const SHEET: Surface = Surface::new("sheet", 16);
pub(crate) const GLASS: Surface = Surface::new("glass", 18);
pub(crate) const CARD_EDGE: Surface = Surface::new("card-edge", GLASS.radius);
pub(crate) const FROST: Surface = Surface::new("frost", 10);
pub(crate) const KEYCAP: Surface = Surface::new("keycap", 6);
pub(crate) const PANEL: Surface = Surface::new("panel", 24);
pub(crate) const INSET: Surface = Surface::new("inset", 16);
pub(crate) const TRACK: Surface = Surface::new("hud-track", 1);

const FADE: u16 = 36;

pub(crate) fn hud_shade() -> Paint {
    Paint::Image(
        forma::model::ImageSpec::new(
            forma::model::PixelImage::new(forma::model::SpriteRef::new(
                "hud-shade",
                2 * FADE + 1,
                2 * FADE + 1,
            ))
            .nine_slice(Insets::all(FADE)),
        )
        .tint(0x080a0e),
    )
}

pub(crate) fn badge() -> ImageRef {
    ImageRef::new("emblem", 48, 48)
}

pub(crate) fn thumbnail<A>(
    key: impl Into<String>,
    row: usize,
    column: usize,
    side: u16,
) -> Node<A> {
    Node::new(key).size(side, side).draw(|p| {
        p.image(
            Rect::new(0, 0, side.into(), side.into()),
            forma::model::ImageSpec::new(
                forma::model::PixelImage::new(ImageRef::new("objects", 418, 418)).crop(Rect::new(
                    column as i32 * 139,
                    row as i32 * 139,
                    139,
                    139,
                )),
            )
            .fit(forma::model::ImageFit::Fill),
        );
    })
}

#[cfg(feature = "build")]
fn badge_image() -> Result<Image, EngineError> {
    let mut rgba = Vec::with_capacity(48 * 48 * 4);
    let center = 23.5_f32;
    for y in 0..48_u16 {
        for x in 0..48_u16 {
            let fx = f32::from(x);
            let fy = f32::from(y);
            let dx = (fx - center).abs();
            let dy = (fy - center).abs();
            let dist = dx.max(dy);
            let r_box = (dx - 15.0).max(0.0).hypot((dy - 15.0).max(0.0));
            let in_badge = (dx <= 15.0 || dy <= 15.0) && dist <= 22.0 || r_box <= 7.0;
            if !in_badge {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let u = fx / 47.0;
            let v = fy / 47.0;
            let r = (36.0 + 195.0 * u).clamp(0.0, 255.0) as u8;
            let g = (190.0 - 75.0 * u + 45.0 * v).clamp(0.0, 255.0) as u8;
            let b = (240.0 - 150.0 * v + 60.0 * (1.0 - u)).clamp(0.0, 255.0) as u8;
            let diamond = dx + dy;
            if diamond <= 10.5 {
                rgba.extend_from_slice(&[248, 250, 252, 255]);
            } else {
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
    }
    Image::from_rgba(48, 48, rgba)
}

#[cfg(feature = "build")]
fn shade_mask() -> Mask {
    let side = 2 * FADE + 1;
    let radius = f32::from(FADE);
    let mut alpha = Vec::with_capacity(usize::from(side).pow(2));
    for row in 0..side {
        for col in 0..side {
            let distance = (f32::from(col) - radius).hypot(f32::from(row) - radius);
            let fade = (1. - distance / (radius + 1.)).max(0.);
            alpha.push((60. * fade * fade * (3. - 2. * fade)).ceil() as u8);
        }
    }
    Mask {
        width: side,
        height: side,
        alpha,
    }
}

#[cfg(feature = "build")]
fn card_edge() -> Mask {
    // Keep the one-pixel rim legible against night skies. Its empty middle
    // contributes no tiles, regardless of the area of the card.
    let mut outer = Mask::rounded(CARD_EDGE.radius);
    let inner = Mask::rounded(CARD_EDGE.radius - 1);
    let stride = usize::from(outer.width);
    let rows = outer.alpha.chunks_exact_mut(stride).skip(1);
    for (row, inset) in rows.zip(inner.alpha.chunks_exact(stride - 2)) {
        for (pixel, cutout) in row[1..].iter_mut().zip(inset) {
            *pixel = pixel.saturating_sub(*cutout);
        }
    }
    for pixel in &mut outer.alpha {
        *pixel /= 8;
    }
    outer
}

#[cfg(feature = "build")]
pub(crate) fn register(atlas: &mut Atlas) -> Result<(), EngineError> {
    atlas.register_mask(CARD_EDGE.name.to_string(), card_edge())?;
    for (surface, opacity) in [
        (SHEET, 250),
        (GLASS, 222),
        (FROST, 160),
        (KEYCAP, 146),
        (PANEL, 172),
        (INSET, 36),
        (TRACK, 76),
    ] {
        let mut mask = Mask::rounded(surface.radius);
        for alpha in &mut mask.alpha {
            *alpha = (u16::from(*alpha) * opacity / 255) as u8;
        }
        atlas.register_mask(surface.name.to_string(), mask)?;
    }
    for (name, side) in [("pixel", crate::demo::editor::CELL as u16), ("mini", 8)] {
        atlas.register_mask(
            name,
            forma::assets::PixelRegistration::new(Mask {
                width: side * DENSITY,
                height: side * DENSITY,
                alpha: vec![255; usize::from(side * DENSITY).pow(2)],
            })
            .dense(),
        )?;
    }
    for (name, side) in [
        ("grid", crate::demo::editor::CELL as u16),
        ("checks", 16),
        ("points", 16),
    ] {
        let mut alpha = Vec::with_capacity(usize::from(side).pow(2));
        for y in 0..side {
            for x in 0..side {
                alpha.push(match name {
                    "grid" => {
                        if x == side - 1 || y == side - 1 {
                            80
                        } else {
                            0
                        }
                    }
                    "checks" => {
                        if (x < side / 2) == (y < side / 2) {
                            24
                        } else {
                            5
                        }
                    }
                    "points" => {
                        if x >= side - 2 && y >= side - 2 {
                            65
                        } else {
                            0
                        }
                    }
                    _ => unreachable!(),
                });
            }
        }
        atlas.register_mask(
            name,
            Mask {
                width: side,
                height: side,
                alpha,
            },
        )?;
    }
    atlas.register_mask("hud-shade", shade_mask())?;
    atlas.register_image("emblem", badge_image()?)?;
    vectors::register(atlas)?;
    illustrations::register(atlas)
}
