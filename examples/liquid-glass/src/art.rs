//! Baked once for both renderers. The moving parts only select and position artwork.
use forma::prelude::*;

pub const COMPASS: ImageRef = ImageRef::new("expedition:compass", 20, 20);
pub const BOOKMARK: ImageRef = ImageRef::new("expedition:bookmark", 20, 20);
pub const ADJUST: ImageRef = ImageRef::new("expedition:adjust", 20, 20);
pub const PLAY: ImageRef = ImageRef::new("expedition:play", 20, 20);
pub const CHECK: ImageRef = ImageRef::new("expedition:check", 20, 20);
pub const TRAILS: [ImageRef; 3] = [
    ImageRef::new("expedition:ridge", 20, 20),
    ImageRef::new("expedition:lake", 20, 20),
    ImageRef::new("expedition:forest", 20, 20),
];
pub const SELECTION: ImageRef = ImageRef::new("expedition:selection", 494, 54);
pub const FRAMES: u16 = 8;
const TAB_HEIGHT: u16 = 48;
pub fn tab() -> SpriteRef {
    SpriteRef::new("expedition:tab", 122, TAB_HEIGHT * FRAMES)
}
pub fn tab_focus() -> SpriteRef {
    SpriteRef::new("expedition:tab_focus", 122, TAB_HEIGHT)
}
pub const HANDLE: ImageRef = ImageRef::new("expedition:handle", 40, 30);
pub const KNOB: ImageRef = ImageRef::new("expedition:knob", 52, 42 * FRAMES);
pub const LENS: ImageRef = ImageRef::new("expedition:lens", 40, 30);

#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
pub fn register(
    mut app: forma::preview::Workbench,
) -> Result<forma::preview::Workbench, EngineError> {
    use forma::{
        assets::PixelRegistration,
        drawing::Image,
        model::DENSITY,
        vector::{parse_svg, reference::rasterize_reference},
    };
    // ImageRef and sheet cells use logical units. Preserve all three samples
    // per axis when compiling the high-resolution artwork into the atlas.
    let dense = |asset: &ImageRef, pixels| {
        Image::from_rgba(asset.width * DENSITY, asset.height * DENSITY, pixels)
            .map(|image| PixelRegistration::new(image).dense())
    };
    for pane in crate::glass::PANES {
        let asset = pane.tint();
        let pixels = pane_tint(&asset, pane.radius);
        app = app.image(&asset, dense(&asset, pixels)?)?;
    }
    for (asset, path) in [
        (
            COMPASS,
            r#"<circle cx="12" cy="12" r="10"/><path d="M17 7L14 14L7 17L10 10Z"/>"#,
        ),
        (
            BOOKMARK,
            r#"<path d="M5 21V5Q5 3 7 3H17Q19 3 19 5V21L12 16Z"/>"#,
        ),
        (
            ADJUST,
            r#"<path d="M2 7H6M12 7H22M2 17H12M18 17H22"/><circle cx="9" cy="7" r="3"/><circle cx="15" cy="17" r="3"/>"#,
        ),
        (
            PLAY,
            r##"<path fill="#ffffff" d="M6 4Q6 2 8 3L21 11Q22 12 21 13L8 21Q6 22 6 20Z"/>"##,
        ),
        (CHECK, r#"<path stroke-width="3" d="M4 12L10 18L21 6"/>"#),
        (
            TRAILS[0].clone(),
            r#"<path d="M1 20L10 4L19 20ZM6 12L10 14L14 12M14 11L17 7L23 20H19"/>"#,
        ),
        (
            TRAILS[1].clone(),
            r#"<path d="M2 14Q5 11 9 14T16 14T22 14M2 19Q5 16 9 19T16 19T22 19M7 9C7 2 17 2 17 9"/>"#,
        ),
        (
            TRAILS[2].clone(),
            r#"<path d="M12 2L5 11H8L3 18H21L16 11H19ZM12 18V22"/>"#,
        ),
    ] {
        let svg = parse_svg(&format!(
            r##"<svg viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{path}</svg>"##
        ))?;
        let pixels = rasterize_reference(&svg, Rect::new(0, 0, 20, 20), 20, 20);
        app = app.image(&asset, dense(&asset, pixels)?)?;
    }
    let width = SELECTION.width * DENSITY;
    let height = SELECTION.height * DENSITY;
    let radius = 16. * f32::from(DENSITY);
    let offset = |i: u16, extent: u16| {
        ((f32::from(i) + 0.5 - f32::from(extent) * 0.5).abs() - f32::from(extent) * 0.5 + radius)
            .max(0.)
    };
    let mut selection = Vec::with_capacity(usize::from(width) * usize::from(height) * 4);
    for y in 0..height {
        for x in 0..width {
            let depth = radius - offset(x, width).hypot(offset(y, height));
            selection.extend([
                255,
                255,
                255,
                (36. * (0.5 + depth / 1.5).clamp(0., 1.)) as u8,
            ]);
        }
    }
    app = app.image(&SELECTION, dense(&SELECTION, selection)?)?;
    for asset in [tab(), tab_focus()] {
        let mask = tab_mask(&asset);
        app = app.sprite(asset.name, PixelRegistration::new(mask).dense());
    }
    for asset in [HANDLE, KNOB, LENS] {
        let pixels = capsule(&asset);
        app = app.image(&asset, dense(&asset, pixels)?)?;
    }
    Ok(app)
}

#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// Bake just the translucent nine-slice surface and its narrow reflection.
#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
fn pane_tint(asset: &ImageRef, radius: u16) -> Vec<u8> {
    use forma::model::DENSITY;
    let size = asset.width * DENSITY;
    let radius = f32::from(radius);
    let offset = |i: u16| {
        let p = (f32::from(i) + 0.5) / f32::from(DENSITY) - radius;
        p - p.clamp(0., 1.)
    };
    let mut pixels = Vec::with_capacity(usize::from(size).pow(2) * 4);
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (offset(x), offset(y));
            let r = dx.hypot(dy);
            let depth = radius - r;
            let light = ((0.55 * dx + 0.835 * dy) / r.max(1.)).powi(4);
            let rim = smooth(1. - depth / 2.3);
            let gray = (22. + 214. * (rim * (0.45 + 0.55 * light)).min(1.)) as u8;
            let coverage = (0.5 + depth * f32::from(DENSITY) / 1.5).clamp(0., 1.);
            let alpha = ((105. + 95. * rim) * coverage) as u8;
            pixels.extend([gray, gray, gray, alpha]);
        }
    }
    pixels
}

#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
fn capsule(asset: &ImageRef) -> Vec<u8> {
    use forma::model::DENSITY;
    let width = asset.width * DENSITY;
    let sheet_height = asset.height * DENSITY;
    let mut pixels = Vec::with_capacity(usize::from(width) * usize::from(sheet_height) * 4);
    let w = f32::from(width) / 2.;
    let frames = if asset == &KNOB { FRAMES } else { 1 };
    let height = sheet_height / frames;
    let h = f32::from(height) / 2.;
    for row in 0..sheet_height {
        let t = f32::from(row / height) / f32::from((frames - 1).max(1));
        let y = f32::from(row % height) + 0.5 - h;
        let (inset, glass) = if asset == &KNOB {
            (26. - 19. * t, t)
        } else if asset == &HANDLE {
            (8., 0.)
        } else {
            (0., 1.)
        };
        let radius = h - inset;
        for x in 0..width {
            let x = f32::from(x) + 0.5 - w;
            let dx = x - x.clamp(h - w, w - h);
            let r = dx.hypot(y);
            let depth = radius - r;
            let coverage = (0.5 + depth / 1.5).clamp(0., 1.);
            // Blend both sides of the inner bevel continuously. A hard color
            // boundary here flickers when the radius moves by a fraction of a pixel.
            let light = ((0.55 * dx + 0.835 * y) / r.max(1.)).powi(4);
            let rim = (-depth.max(0.) / 3.6).exp();
            let highlight = 24.
                + (100. + 210. * light) * rim
                + 42. * (y / radius).powi(4)
                + 32. * light * (-depth.abs() / 15.).exp();
            let bevel = (1. - ((depth - 7.5) / 4.).powi(2)).max(0.).powi(2);
            let white = (1. - glass) * 255.;
            let reflection = glass * (1. - bevel) * highlight.min(255.);
            let shade = glass * bevel * 55. * (1. - light);
            let fill = (white + reflection + shade) * coverage;
            let shadow = ((radius + 2. - dx.hypot(y - 3.)) / 6.).clamp(0., 1.) * 64.;
            let opacity = fill + shadow * (1. - coverage);
            for (bright, dark) in [(240., 17.), (250., 34.), (255., 68.)] {
                let channel = white * 255. + bright * reflection + dark * shade;
                pixels.push((channel * coverage / opacity.max(1.)) as u8);
            }
            pixels.push(opacity as u8);
        }
    }
    pixels
}

#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
fn tab_mask(asset: &SpriteRef) -> forma::assets::Mask {
    use forma::model::DENSITY;
    let width = asset.width * DENSITY;
    let height = asset.height * DENSITY;
    let cell = TAB_HEIGHT * DENSITY;
    let focus = height == cell;
    let half_height = f32::from(cell) / 2.;
    let half = f32::from(width) / 2.;
    let mut alpha = Vec::with_capacity(usize::from(width) * usize::from(height));
    for row in 0..height {
        let t = f32::from(row / cell) / f32::from(FRAMES - 1);
        let y = f32::from(row % cell) + 0.5 - half_height;
        let radius = half_height - (1. - t) * f32::from(DENSITY);
        for x in 0..width {
            let x = f32::from(x) + 0.5 - half;
            let dx = x - x.clamp(half_height - half, half - half_height);
            let r = dx.hypot(y);
            let depth = radius - r;
            // Focus moves to the destination immediately. Fade it out before
            // the edge so only the travelling lens has a visible contour.
            let opacity = if focus {
                36. * smooth(depth / radius)
            } else {
                let coverage = (0.5 + depth / 1.5).clamp(0., 1.);
                let rim = (-depth.max(0.) / 3.6).exp();
                let light = ((0.55 * dx + 0.835 * y) / r.max(1.)).powi(4);
                let sheen = (1. - y / radius) * 4.;
                let reflection = (12. + 57. * light + t * (63. + 88. * light)) * rim;
                (41. + sheen + reflection - t * 27.) * coverage
            };
            alpha.push(opacity as u8);
        }
    }
    forma::assets::Mask {
        width,
        height,
        alpha,
    }
}
