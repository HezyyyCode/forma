//! Illustration used by the selected trail card.
use forma::prelude::ImageRef;

pub const RIDGE: ImageRef = ImageRef::new("material:ridge", 360, 202);

#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
pub fn register(
    app: forma::preview::Workbench,
) -> Result<forma::preview::Workbench, forma::model::EngineError> {
    let mut pixels = Vec::with_capacity(360 * 202 * 4);
    for y in 0..202i32 {
        for x in 0..360i32 {
            let mut rgb: u32 = 0;
            if (x - 239).pow(2) + (y - 77).pow(2) < 54 * 54 {
                rgb = 0xffb95f;
            }
            if y > 54 + (x - 161).abs() * 6 / 7 {
                rgb = 0xb098ea;
            }
            if y > 82 + (x - 274).abs() / 2 {
                rgb = 0x8564c9;
            }
            if y > 126 + (x - 118).abs() / 3 {
                rgb = 0x6541ac;
            }
            if y > 139 + (x - 335).abs() / 6 {
                rgb = 0x3e286e;
            }
            if y < 202 - x * 148 / 161 && x < 161 {
                rgb = 0;
            }
            for (cx, cy, h) in [(88, 128, 34), (120, 94, 62), (303, 93, 64), (324, 122, 32)] {
                if (cy..cy + h).contains(&y) && (x - cx).abs() * 4 < y - cy {
                    rgb = 0x302254;
                }
            }
            if (x - 60).abs() + (y - 60).abs() < 7 || (x - 103).abs() + (y - 38).abs() < 4 {
                rgb = 0xff9256;
            }
            let [_, r, g, b] = rgb.to_be_bytes();
            let outside = (x - 330).max(0).pow(2) + ((y - 101).abs() - 71).max(0).pow(2) > 900;
            pixels.extend([r, g, b, if rgb == 0 || outside { 0 } else { 255 }]);
        }
    }
    app.image(&RIDGE, forma::drawing::Image::from_rgba(360, 202, pixels)?)
}
