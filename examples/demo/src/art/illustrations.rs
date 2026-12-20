//! Only the pack builder decodes the source artwork. Each dashboard card
//! references a region of the same transparent strip.
use super::{Atlas, DENSITY, EngineError, ISLAND_SIDE, Image, Mask};

fn bitmap(bytes: &[u8], width: u16, height: u16) -> Result<Image, EngineError> {
    let source = Image::from_png(bytes)?;
    let w = usize::from(width);
    let h = usize::from(height);
    let stride = usize::from(source.width);
    let rows = usize::from(source.height);
    if w > stride || h > rows {
        return Err(EngineError::Layout(
            "artwork is smaller than its canvas".into(),
        ));
    }
    let pixels = source.rgba.as_chunks::<4>().0;
    let mut output = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let sy = (2 * y + 1) * rows * 128 / h - 128;
        let (top, fy) = (sy >> 8, sy & 255);
        let bottom = (top + 1).min(rows - 1);
        for x in 0..w {
            let sx = (2 * x + 1) * stride * 128 / w - 128;
            let (left, fx) = (sx >> 8, sx & 255);
            let right = (left + 1).min(stride - 1);
            for c in 0..4 {
                let row = |r: usize| {
                    usize::from(pixels[r * stride + left][c]) * (256 - fx)
                        + usize::from(pixels[r * stride + right][c]) * fx
                };
                output.push(((row(top) * (256 - fy) + row(bottom) * fy + 32768) >> 16) as u8);
            }
        }
    }
    Image::from_rgba(width, height, output)
}

// A tinted pool of light and contour lines behind the miniature. Fade to
// transparent on every edge so the same mask fits both shapes of card.
fn contours(width: u16, height: u16) -> Mask {
    let mut alpha = Vec::with_capacity(usize::from(width) * usize::from(height));
    for y in 0..height {
        for x in 0..width {
            let u = (f32::from(x) + 0.5) * 2. / f32::from(width) - 1.;
            let v = (f32::from(y) + 0.5) * 2. / f32::from(height) - 1.;
            let glow = (1. - u * u) * (1. - v * v);
            let radius = u.hypot(v + 0.08 * (5. * u).sin());
            let ring = (radius * 8.).fract();
            let line = (1. - (ring - 0.5).abs() * 16.).max(0.);
            alpha.push((glow * (96. * glow + 58. * line)) as u8);
        }
    }
    // Preserve the full bitmap-font advance at the transparent right edge.
    alpha[usize::from(width) - 1] = 2;
    Mask {
        width,
        height,
        alpha,
    }
}

pub(super) fn register(atlas: &mut Atlas) -> Result<(), EngineError> {
    let side = ISLAND_SIDE * DENSITY;
    atlas.register_image(
        "destinations",
        forma::assets::PixelRegistration::new(bitmap(
            include_bytes!("../../art/destinations.png"),
            3 * side,
            side,
        )?)
        .dense(),
    )?;
    atlas.register_mask("map-contours", contours(256, ISLAND_SIDE))?;
    atlas.register_mask("contours", contours(162, ISLAND_SIDE / 2))?;
    let sheet = Image::from_png(include_bytes!("../../art/objects.png"))?;
    atlas.register_image(
        "objects",
        forma::assets::PixelRegistration::new(sheet).dense(),
    )?;
    let [width, height] = super::MAP_SIZE;
    atlas.register_image(
        "archipelago",
        bitmap(include_bytes!("../../art/map.png"), width, height)?,
    )
}
