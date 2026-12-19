//! The same vector artwork supplies HUD tiles, world badges and Preview.

use forma_model::{CANVAS_HEIGHT, CANVAS_WIDTH, CursorIcon, CursorPalette, CursorStyle};
use zeno::{Cap, Join, Mask, Stroke, Transform};

/// Each glyph is centered on its hotspot. All shapes fit in this logical square.
pub const SIDE: u16 = 32;
/// Samples per logical pixel in the cursor sheet.
pub const DENSITY: u16 = 3;
/// The three rows of the cursor font.
pub const PALETTES: [CursorPalette; 3] = [
    CursorPalette::Light,
    CursorPalette::Dark,
    CursorPalette::HighContrast,
];

/// Fixed-size marker sent as one colored subtitle component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorMark {
    /// Font character containing the shape and palette.
    pub glyph: char,
    /// Two half-pixel coordinates, scale and marker tag.
    pub color: u32,
}

const COLUMNS: u32 = 2 * CANVAS_WIDTH as u32;
const ROWS: u32 = 2 * CANVAS_HEIGHT as u32;

fn cell([x, y]: [f32; 2]) -> [u32; 2] {
    [
        ((x * 2.) as u32).min(COLUMNS - 1),
        ((y * 2.) as u32).min(ROWS - 1),
    ]
}

/// Center of the half-pixel cell the client will display for this hotspot.
pub fn snapped_position(position: [f32; 2]) -> [f32; 2] {
    cell(position).map(|v| v as f32 * 0.5 + 0.25)
}

impl CursorMark {
    /// Quantize the visual position exactly once for transmission and deduplication.
    pub fn new(position: [f32; 2], icon: CursorIcon, style: CursorStyle) -> Self {
        const { assert!(COLUMNS * ROWS <= 1 << 21) };
        let [x, y] = cell(position);
        let pixel = y * COLUMNS + x;
        Self {
            glyph: glyph(icon, style.palette),
            color: (1 << 23) | (style.size as u32) << 21 | pixel,
        }
    }
}

/// The dedicated feedback font has its own private-use range, separate from UI glyphs.
pub fn glyph(icon: CursorIcon, palette: CursorPalette) -> char {
    let index = palette as u32 * CursorIcon::ALL.len() as u32 + icon as u32;
    char::from_u32(0xe100 + index).unwrap_or(char::REPLACEMENT_CHARACTER)
}

struct Shape {
    path: &'static str,
    hotspot: [f32; 2],
    stroke: f32,
}

fn shape(icon: CursorIcon) -> Shape {
    use CursorIcon::*;
    // Paths use a 16 by 16 design grid. The origin of an arrow or fingertip
    // stays at the picked pixel, while a crosshair or handle is centered.
    let (path, hotspot, stroke) = match icon {
        Arrow => (
            "M2 2 Q2 1 2.9 1.6 L13 9 Q14 9.8 12.6 10 L8.5 10.4 5.5 14 Q4.6 15 4.3 13.5Z",
            [2., 2.],
            0.,
        ),
        Pointer => (
            "M5.5 8V2.8 C5.5 .8 8 .8 8 2.8V6 Q9.3 4.6 10.4 6.3 Q12 5.4 12.8 7 Q15 6.6 14.6 9.4 L13.5 14.5 H6 L1.7 9 Q1 7 3.1 7.2 L5.5 9.2Z",
            [6.75, 1.6],
            0.,
        ),
        Text => (
            "M5 2Q8 2 8 4Q8 2 11 2M8 4V12M5 14Q8 14 8 12Q8 14 11 14",
            [8., 8.],
            1.65,
        ),
        Crosshair => ("M1 8H5M11 8H15M8 1V5M8 11V15M7.9 8H8.1", [8., 8.], 1.5),
        Grab => (
            "M4.5 8L3.6 3.8Q3.5 1.7 5.5 2.5L7 7V2Q7 0 9 1.8L9.3 7L10 3Q11 1 12 3L11.5 7.5L13 5Q15 4 14.7 6.4L13 13.8H6L1.3 8.3Q.7 6.3 2.8 6.7Z",
            [8., 8.],
            0.,
        ),
        Grabbing => (
            "M3 8V5Q3 3 5.6 4Q6.5 2 8.5 3.6Q10.5 2 11.5 4.4Q14 3.8 14 6L13 12.8H6L1.8 8.8Q1.1 7 3 8Z",
            [8., 8.],
            0.,
        ),
        Move => (
            "M1 8H15M8 1V15M3.4 5.6L1 8L3.4 10.4M12.6 5.6L15 8L12.6 10.4M5.6 3.4L8 1L10.4 3.4M5.6 12.6L8 15L10.4 12.6",
            [8., 8.],
            1.5,
        ),
        ResizeHorizontal => (
            "M1 8H15M4.5 4.5L1 8L4.5 11.5M11.5 4.5L15 8L11.5 11.5",
            [8., 8.],
            1.8,
        ),
        ResizeVertical => (
            "M8 1V15M4.5 4.5L8 1L11.5 4.5M4.5 11.5L8 15L11.5 11.5",
            [8., 8.],
            1.8,
        ),
        ResizeNwSe => (
            "M2.5 2.5L13.5 13.5M2.5 7V2.5H7M9 13.5H13.5V9",
            [8., 8.],
            1.8,
        ),
        ResizeNeSw => (
            "M13.5 2.5L2.5 13.5M9 2.5H13.5V7M2.5 9V13.5H7",
            [8., 8.],
            1.8,
        ),
        NotAllowed => (
            "M14 8A6 6 0 1 1 2 8A6 6 0 1 1 14 8ZM3.8 3.8L12.2 12.2",
            [8., 8.],
            1.9,
        ),
        Wait => (
            "M3.5 2H12.5C12.5 5 10 6.5 8 8C6 9.5 3.5 11 3.5 14H12.5C12.5 11 10 9.5 8 8C6 6.5 3.5 5 3.5 2Z",
            [8., 8.],
            1.6,
        ),
        Progress => (
            "M2 2L3.5 12L6 8L10 7ZM14.2 11.4A2.8 2.8 0 1 1 8.6 11.4A2.8 2.8 0 1 1 14.2 11.4Z M12.9 11.4A1.5 1.5 0 1 0 9.9 11.4A1.5 1.5 0 1 0 12.9 11.4Z",
            [2., 2.],
            0.,
        ),
    };
    Shape {
        path,
        hotspot,
        stroke,
    }
}

fn mask(shape: &Shape, scale: f32, offset: [f32; 2], side: u16, width: f32) -> Vec<u8> {
    let mut mask = Mask::new(shape.path);
    mask.size(side.into(), side.into()).transform(Some(
        Transform::scale(scale, scale).then_translate(offset[0], offset[1]),
    ));
    if width > 0. {
        let mut stroke = Stroke::new(width);
        stroke.cap(Cap::Round).join(Join::Round);
        mask.style(stroke);
    }
    mask.render().0
}

/// Monochrome artwork centered in a world focus badge.
pub fn badge(icon: CursorIcon, side: u16) -> Vec<u8> {
    let shape = shape(icon);
    mask(&shape, f32::from(side) / 16., [0.; 2], side, shape.stroke)
}

/// Rasterize a hotspot-centered tile at pack generation or on a Preview style change.
pub fn rgba(icon: CursorIcon, palette: CursorPalette) -> Vec<u8> {
    let shape = shape(icon);
    let scale = f32::from(DENSITY);
    let offset = shape.hotspot.map(|x| (f32::from(SIDE) / 2. - x) * scale);
    let tile = SIDE * DENSITY;
    let fill = mask(&shape, scale, offset, tile, shape.stroke);
    let border = mask(&shape, scale, offset, tile, shape.stroke + 2.4);
    let (fg, bg): ([u8; 3], [u8; 3]) = match palette {
        CursorPalette::Light => ([252, 254, 255], [14, 25, 42]),
        CursorPalette::Dark => ([15, 22, 35], [255; 3]),
        CursorPalette::HighContrast => ([255, 245, 0], [0; 3]),
    };
    let mut data = Vec::with_capacity(fill.len() * 4);
    for (inner, outer) in fill.into_iter().zip(border) {
        let alpha = inner.max(outer);
        let weight = u32::from(inner) * 255 / u32::from(alpha.max(1));
        for (a, b) in fg.into_iter().zip(bg) {
            data.push(((u32::from(a) * weight + u32::from(b) * (255 - weight) + 127) / 255) as u8);
        }
        data.push(alpha);
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_model::CursorSize;

    #[test]
    fn wire_coordinates_never_change_the_picked_pixel_or_the_scale() {
        for size in [
            CursorSize::Normal,
            CursorSize::Large,
            CursorSize::ExtraLarge,
        ] {
            for pos in [[0., 0.], [0.99, 0.501], [480.5, 270.25], [959.99, 539.99]] {
                let mark = CursorMark::new(
                    pos,
                    CursorIcon::Arrow,
                    CursorStyle {
                        size,
                        ..Default::default()
                    },
                );
                assert_ne!(mark.color & 0x800000, 0);
                assert_eq!((mark.color >> 21) & 3, size as u32);
                let packed = mark.color & 0x1fffff;
                let width = 2 * u32::from(CANVAS_WIDTH);
                let decoded = [packed % width, packed / width].map(|v| v as f32 * 0.5 + 0.25);
                assert_eq!(snapped_position(pos), decoded);
                for axis in 0..2 {
                    assert_eq!(decoded[axis].floor(), pos[axis].floor());
                    assert!((decoded[axis] - pos[axis]).abs() <= 0.25);
                }
            }
        }
    }

    #[test]
    fn artwork_is_bounded_and_has_distinct_glyphs() {
        let mut codes = std::collections::HashSet::new();
        for icon in CursorIcon::ALL {
            assert!(badge(icon, 36).iter().any(|a| *a > 127));
            for palette in PALETTES {
                assert!(codes.insert(glyph(icon, palette)));
                let image = rgba(icon, palette);
                let side = usize::from(SIDE * DENSITY);
                assert_eq!(image.len(), side * side * 4);
                assert!(image.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
                for (index, pixel) in image.as_chunks::<4>().0.iter().enumerate() {
                    if index % side == 0
                        || index % side == side - 1
                        || index / side == 0
                        || index / side == side - 1
                    {
                        assert_eq!(pixel[3], 0, "{icon:?} touches the tile edge");
                    }
                }
            }
        }
    }
}
