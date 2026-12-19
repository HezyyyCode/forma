//! Sample the vector codebook in physical pixels, including partial redraws.
use super::{SCALE, Target, blend, stream::Blit};

impl Blit {
    pub(super) fn carrier(&self, target: &mut Target<'_>, template: u16, opacity: u8, grid: bool) {
        let plane = forma_vector::codebook::decode_template(template);
        let side = self.bounds.width as usize * SCALE;
        let denom = side as f32;
        let feather = 0.5 / denom;
        let opacity = f32::from(forma_vector::opacity_from_level(opacity));
        let left = (self.visible.left - self.region.left) as usize * SCALE;
        let top = (self.visible.top - self.region.top) as usize * SCALE;
        let local_x = (self.visible.left - self.bounds.left) as usize * SCALE;
        let local_y = (self.visible.top - self.bounds.top) as usize * SCALE;
        for row in 0..self.visible.height as usize * SCALE {
            let y = local_y + row;
            let ny = (y as f32 + 0.5) / denom;
            let start = (top + row) * target.stride + left;
            for col in 0..self.visible.width as usize * SCALE {
                let x = local_x + col;
                let pixel = &mut target.pixels[start + col];
                if grid && (x == 0 || x + 1 == side || y == 0 || y + 1 == side) {
                    blend(pixel, [255, 106, 208], 180);
                    continue;
                }
                let nx = (x as f32 + 0.5) / denom;
                let distance = plane.eval([nx, ny]);
                let t = ((distance + feather) / (2.0 * feather)).clamp(0.0, 1.0);
                let coverage = 1.0 - t * t * (3.0 - 2.0 * t);
                let alpha = (coverage * opacity * f32::from(self.alpha) / 255.0).round() as u8;
                if alpha >= self.cutoff {
                    blend(pixel, self.tint, alpha);
                }
            }
        }
    }
}
