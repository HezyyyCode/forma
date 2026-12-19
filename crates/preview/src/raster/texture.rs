//! Composite a texture into a high-density destination.

use super::{Pixel, SCALE, blend, stream::Blit};
use crate::bundle::Samples;

impl Blit {
    pub(super) fn texture(
        &self,
        image: &mut [Pixel],
        stride: usize,
        density: u16,
        samples: Samples<'_>,
    ) {
        let top = (self.visible.top - self.region.top) as usize * SCALE;
        let left = (self.visible.left - self.region.left) as usize * SCALE;
        let height = self.visible.height as usize * SCALE;
        let image = &mut image[top * stride..(top + height) * stride];
        match samples {
            Samples::Uniform(opacity) => {
                let alpha = multiply(opacity, self.alpha);
                if alpha >= self.cutoff {
                    let width = self.visible.width as usize * SCALE;
                    for row in image.chunks_exact_mut(stride) {
                        blend_span(&mut row[left..left + width], self.tint, alpha);
                    }
                }
            }
            Samples::Alpha(data) => {
                self.paint_samples(image, stride, left, density, data, |&a| (self.tint, a));
            }
            Samples::Rgba(data) => {
                let pixels = data.as_chunks::<4>().0;
                let [r, g, b] = self.tint.map(u16::from);
                self.paint_samples(image, stride, left, density, pixels, |&[x, y, z, a]| {
                    ([multiply(x, r), multiply(y, g), multiply(z, b)], a)
                });
            }
        }
    }

    fn paint_samples<T>(
        &self,
        image: &mut [Pixel],
        stride: usize,
        left: usize,
        density: u16,
        samples: &[T],
        color: impl Fn(&T) -> ([u8; 3], u8),
    ) {
        // A source sample covers either one output pixel or one logical pixel.
        // Scale and tint it once, even when several destination rows need it.
        let density = usize::from(density);
        let repeat = SCALE / density;
        let source_width = self.bounds.width as usize * density;
        let first = (self.visible.left - self.bounds.left) as usize * density;
        let end = first + self.visible.width as usize * density;
        let top = (self.visible.top - self.bounds.top) as usize * density;
        let rows = image.chunks_exact_mut(stride * repeat);
        for (source, target) in samples.chunks_exact(source_width).skip(top).zip(rows) {
            let source = &source[first..end];
            if repeat == 1 {
                for (pixel, sample) in target[left..].iter_mut().zip(source) {
                    let (rgb, opacity) = color(sample);
                    let alpha = multiply(opacity, self.alpha);
                    if alpha >= self.cutoff {
                        blend(pixel, rgb, alpha);
                    }
                }
            } else {
                // Logical-resolution samples repeat across several physical rows.
                // Identical backdrops need only one pass, including partial alpha.
                let end = left + source.len() * SCALE;
                if target
                    .chunks_exact(stride)
                    .skip(1)
                    .all(|row| row[left..end] == target[left..end])
                {
                    let (first, rest) = target.split_at_mut(stride);
                    let first = &mut first[left..end];
                    for (block, sample) in first.as_chunks_mut::<SCALE>().0.iter_mut().zip(source) {
                        let (rgb, opacity) = color(sample);
                        let alpha = multiply(opacity, self.alpha);
                        if alpha >= self.cutoff {
                            blend_span(block, rgb, alpha);
                        }
                    }
                    for row in rest.chunks_exact_mut(stride) {
                        row[left..end].copy_from_slice(first);
                    }
                    continue;
                }
                for (column, sample) in source.iter().enumerate() {
                    let (rgb, opacity) = color(sample);
                    let alpha = multiply(opacity, self.alpha);
                    if alpha >= self.cutoff {
                        let x = left + column * SCALE;
                        for row in target.chunks_exact_mut(stride) {
                            let block = &mut row[x..x + SCALE];
                            if alpha == 255 {
                                block.fill([rgb[0], rgb[1], rgb[2], 255]);
                            } else {
                                for pixel in block {
                                    blend(pixel, rgb, alpha);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn multiply(value: u8, factor: u16) -> u8 {
    ((u16::from(value) * factor + 127) / 255) as u8
}

fn blend_span(segment: &mut [Pixel], rgb: [u8; 3], opacity: u8) {
    if opacity == 255 {
        segment.fill([rgb[0], rgb[1], rgb[2], opacity]);
    } else if let Some((&first, rest)) = segment.split_first()
        && rest == &segment[..rest.len()]
    {
        // A one-pixel shift compares every adjacent pair. This works for any
        // background alpha and keeps the exact rounding used at mixed edges.
        let mut pixel = first;
        blend(&mut pixel, rgb, opacity);
        segment.fill(pixel);
    } else if segment.iter().all(|px| px[3] == 255) {
        let alpha = u16::from(opacity);
        let front = rgb.map(|c| u16::from(c) * alpha + 127);
        for pixel in segment {
            for (channel, color) in pixel.iter_mut().zip(front) {
                *channel = ((color + u16::from(*channel) * (255 - alpha)) / 255) as u8;
            }
        }
    } else {
        for pixel in segment {
            blend(pixel, rgb, opacity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_model::{DENSITY, Rect};

    #[test]
    fn spans_match_per_pixel_compositing_on_clear_opaque_and_mixed_rows() {
        for alpha in [1, 25, 26, 127, 254, 255] {
            for backdrop in [[0; 4], [128; 4], [255; 4], [0, 255, 27, 206]] {
                let mut row = backdrop.map(|a| [20, 46, 231, a]);
                let mut expected = row;
                for pixel in &mut expected {
                    blend(pixel, [251, 87, 32], alpha);
                }
                blend_span(&mut row, [251, 87, 32], alpha);
                assert_eq!(row, expected);
            }
        }
    }

    #[test]
    fn repeated_samples_match_scalar_blending_even_when_only_the_last_row_differs() {
        let stride = 8 * SCALE;
        let region = Rect::new(0, 0, 8, 4);
        let blit = Blit {
            bounds: region,
            visible: Rect::new(1, 1, 6, 2),
            region,
            tint: [204, 175, 123],
            alpha: 255,
            cutoff: 26,
        };
        let mask: Vec<_> = (0..32).map(|i| [0, 25, 26, 73, 128, 255][i % 6]).collect();
        for varied in [false, true] {
            let mut image: Vec<_> = (0..4 * SCALE * stride)
                .map(|i| {
                    let x = i % stride;
                    let y = i / stride;
                    let alpha = if varied && y % SCALE == SCALE - 1 {
                        193
                    } else {
                        64
                    };
                    [x as u8, 80, 11, alpha]
                })
                .collect();
            let mut expected = image.clone();
            for (i, pixel) in expected.iter_mut().enumerate() {
                let x = i % stride / SCALE;
                let y = i / stride / SCALE;
                let alpha = mask[y * 8 + x];
                if blit.visible.contains(x as f64, y as f64) && alpha >= blit.cutoff {
                    blend(pixel, blit.tint, alpha);
                }
            }
            blit.texture(&mut image, stride, 1, Samples::Alpha(&mask));
            assert_eq!(image, expected);
        }
    }

    #[test]
    fn cropped_samples_apply_tint_and_cutoff_at_both_densities() {
        let blit = Blit {
            bounds: Rect::new(3, 4, 5, 4),
            visible: Rect::new(4, 5, 3, 2),
            region: Rect::new(3, 3, 6, 5),
            tint: [255, 128, 0],
            alpha: 128,
            cutoff: 26,
        };
        let stride = 6 * SCALE;
        for density in [1, DENSITY] {
            let d = usize::from(density);
            let samples: Vec<_> = (0..20 * d * d)
                .map(|i| [i as u8, 200, 13, [50, 51, 255][i % 3]])
                .collect();
            let mask: Vec<_> = samples.iter().map(|px| px[3]).collect();
            for rgba in [true, false] {
                let data = if rgba {
                    Samples::Rgba(samples.as_flattened())
                } else {
                    Samples::Alpha(&mask)
                };
                let mut image = vec![[0; 4]; 5 * SCALE * stride];
                blit.texture(&mut image, stride, density, data);
                for (i, &pixel) in image.iter().enumerate() {
                    let x = i % stride;
                    let y = i / stride;
                    let mut expected = [0; 4];
                    if (1..4).contains(&(x / SCALE)) && (2..4).contains(&(y / SCALE)) {
                        let col = x * d / SCALE;
                        let row = y * d / SCALE - d;
                        let [red, _, _, a] = samples[row * 5 * d + col];
                        if a >= 51 {
                            let alpha = if a == 51 { 26 } else { 128 };
                            expected = if rgba {
                                [red, 100, 0, alpha]
                            } else {
                                [255, 128, 0, alpha]
                            };
                        }
                    }
                    assert_eq!(pixel, expected, "density={density} rgba={rgba} x={x} y={y}");
                }
            }
        }
    }
}
