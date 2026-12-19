//! Native glyphs, item placeholders and player heads only emit opaque pixels.
use super::{SCALE, Target};
use forma_assets::DENSITY;
use forma_model::Rect;
use forma_render::GlyphStyle;

fn native_glyph(ch: char) -> Option<&'static [u8]> {
    const SOURCE: &[u8] = include_bytes!("../../fonts/bitmap.deflate");
    static BITMAP: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new();
    let bitmap = BITMAP
        .get_or_init(|| {
            miniz_oxide::inflate::decompress_to_vec_with_limit(SOURCE, 65_536 * 32).ok()
        })
        .as_ref()?;
    let glyph = |code: usize| bitmap.get(code * 32..code * 32 + 32);
    glyph(ch as usize)
        .filter(|rows| rows.iter().any(|row| *row != 0))
        .or_else(|| glyph(0xfffd))
}

impl Target<'_> {
    pub(super) fn character(&mut self, bounds: Rect, ch: char, rgb: [u8; 3], style: GlyphStyle) {
        let region = self.region;
        let Some(visible) = bounds.intersect(region) else {
            return;
        };
        let GlyphStyle {
            bold,
            italic,
            underline,
            strikethrough,
        } = style;
        let Some(glyph) = native_glyph(ch) else {
            return;
        };

        let density = i32::from(DENSITY);
        let bold_width = i32::from(bold) * density;
        let width = (bounds.width * density - bold_width).max(1);

        let occupied = glyph
            .as_chunks::<2>()
            .0
            .iter()
            .fold(0, |mask, &row| mask | u16::from_be_bytes(row));
        let first = occupied.leading_zeros() as i32;
        let last = 16 - occupied.trailing_zeros() as i32;
        let (first, last) = if first < last { (first, last) } else { (0, 16) };
        let length = last - first;

        for y in visible.top * density..visible.bottom() * density {
            let gy = y - bounds.top * density;
            let source_y = (gy * 16 / (8 * density)) as usize;
            let [upper, lower] = glyph.as_chunks::<2>().0[source_y];
            let bits = u16::from_be_bytes([upper, lower]);
            let draw_line =
                (underline && gy / density == 7) || (strikethrough && gy / density == 4);
            let row = (y - region.top * density) as usize * self.stride;
            for x in visible.left * density..visible.right() * density {
                let shear = if italic { (4 * density - gy) / 3 } else { 0 };
                let gx = x - bounds.left * density - shear;
                let ink = |position: i32| {
                    if !(0..width).contains(&position) {
                        return false;
                    }
                    let column = first + position * length / width;
                    bits & (0x8000 >> column) != 0
                };
                if draw_line || ink(gx) || (bold && ink(gx - bold_width)) {
                    let offset = row + (x - region.left * density) as usize;
                    self.pixels[offset] = [rgb[0], rgb[1], rgb[2], 255];
                }
            }
        }
    }
    pub(super) fn sprite(
        &mut self,
        quad: forma_assets::positioning::ObjectQuad,
        atlas: &str,
        sprite: &str,
    ) {
        let mut hash = 0x811c_9dc5_u32;
        for b in atlas.bytes().chain(sprite.bytes()) {
            hash = (hash ^ u32::from(b)).wrapping_mul(16777619);
        }
        let accent = [
            ((hash >> 16) as u8).max(80),
            ((hash >> 8) as u8).max(80),
            (hash as u8).max(80),
        ];
        self.tile(quad, |x, y| {
            if x == 0 || y == 0 || x == 7 || y == 7 {
                [32, 36, 44]
            } else {
                accent
            }
        });
    }

    pub(super) fn head(&mut self, quad: forma_assets::positioning::ObjectQuad, hat: bool) {
        self.tile(quad, |x, y| {
            if hat && y == 0 {
                [90, 56, 36]
            } else if y == 3 && matches!(x, 1 | 2 | 5 | 6) {
                [38, 28, 22]
            } else if y == 5 && (2..=5).contains(&x) {
                [170, 112, 86]
            } else {
                [226, 178, 138]
            }
        });
    }

    fn tile(
        &mut self,
        quad: forma_assets::positioning::ObjectQuad,
        color: impl Fn(i32, i32) -> [u8; 3],
    ) {
        let b = quad.bounds;
        let angle = f64::from(quad.angle) * std::f64::consts::TAU / 64.;
        let (sin, cos) = angle.sin_cos();
        let area = if quad.angle == 0 {
            quad.visible
        } else {
            Rect::new(
                b.left - b.width,
                b.top - b.height,
                3 * b.width,
                3 * b.height,
            )
        };
        let Some(area) = area.intersect(self.region) else {
            return;
        };
        let w = f64::from(b.width);
        let h = f64::from(b.height);
        for y in area.top..area.bottom() {
            for x in area.left..area.right() {
                let dx = f64::from(x - b.left) + 0.5 - w / 2.;
                let dy = f64::from(y - b.top) + 0.5 - h / 2.;
                let u = (dx * cos + dy * sin) / w + 0.5;
                let v = (dy * cos - dx * sin) / h + 0.5;
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    continue;
                }
                let rgb = color((8. * u) as i32, (8. * v) as i32);
                let top = (y - self.region.top) as usize * SCALE;
                let left = (x - self.region.left) as usize * SCALE;
                for row in top..top + SCALE {
                    let start = row * self.stride + left;
                    for pixel in &mut self.pixels[start..start + SCALE] {
                        super::blend(pixel, rgb, quad.alpha)
                    }
                }
            }
        }
    }
}
