use crate::{
    cells::CellOp,
    codebook::{eval_half_plane, opacity_from_level},
    gradient::expand_gradient,
    path::flatten,
    stroke::expand_stroke,
};
use forma_model::{Affine2, DENSITY, FillRule, Rect, VectorCommand, VectorGraphic, VectorPaint};

fn blend_rgba(dst: &mut [u8; 4], rgb: [u8; 3], opacity: u8) {
    if opacity == 0 {
        return;
    }
    if opacity == 255 || dst[3] == 0 {
        *dst = [rgb[0], rgb[1], rgb[2], opacity];
        return;
    }
    let front = u32::from(opacity) * 255;
    let back = u32::from(dst[3]) * u32::from(255 - opacity);
    let total = front + back;
    for (c, v) in dst[..3].iter_mut().zip(rgb) {
        *c = ((u32::from(v) * front + u32::from(*c) * back + total / 2) / total) as u8;
    }
    dst[3] = ((total + 127) / 255) as u8;
}

/// High-precision analytical reference rasterizer at `DENSITY` (3×) resolution.
pub fn rasterize_reference(
    graphic: &VectorGraphic,
    bounds: Rect,
    canvas_w: u16,
    canvas_h: u16,
) -> Vec<u8> {
    let scale = usize::from(DENSITY);
    let stride = usize::from(canvas_w) * scale;
    let rows = usize::from(canvas_h) * scale;
    let mut out = vec![0_u8; stride * rows * 4];
    let Ok(base) = graphic.view_box_transform(bounds) else {
        return out;
    };
    let clip = Rect::new(0, 0, canvas_w.into(), canvas_h.into());
    let Some(vis) = bounds.intersect(clip) else {
        return out;
    };
    let mut clips = Vec::new();
    raster_cmds(
        &graphic.commands,
        base,
        &mut clips,
        vis,
        scale,
        stride,
        &mut out,
    );
    out
}

fn raster_cmds(
    cmds: &[VectorCommand],
    tx: Affine2,
    clips: &mut Vec<(crate::path::Polygon, FillRule)>,
    vis: Rect,
    scale: usize,
    stride: usize,
    out: &mut [u8],
) {
    for cmd in cmds {
        match cmd {
            VectorCommand::Fill { path, fill } => {
                let poly = flatten(path, tx, 1.0 / 32.0);
                raster_paint(
                    &poly,
                    fill.rule,
                    &fill.paint,
                    tx,
                    || flatten(path, Affine2::IDENTITY, 1.0 / 32.0),
                    clips,
                    vis,
                    scale,
                    stride,
                    out,
                );
            }
            VectorCommand::Stroke { path, stroke } => {
                let poly = expand_stroke(path, stroke, tx, 1.0 / 32.0);
                raster_paint(
                    &poly,
                    FillRule::NonZero,
                    &stroke.paint,
                    tx,
                    || expand_stroke(path, stroke, Affine2::IDENTITY, 1.0 / 32.0),
                    clips,
                    vis,
                    scale,
                    stride,
                    out,
                );
            }
            VectorCommand::Clip {
                path,
                rule,
                commands,
            } => {
                clips.push((flatten(path, tx, 1.0 / 32.0), *rule));
                raster_cmds(commands, tx, clips, vis, scale, stride, out);
                clips.pop();
            }
            VectorCommand::Transform {
                transform,
                commands,
            } => {
                if let Ok(next_tx) = transform.then(tx) {
                    raster_cmds(commands, next_tx, clips, vis, scale, stride, out);
                }
            }
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "reference rasterizer helper")]
fn raster_paint(
    poly: &crate::path::Polygon,
    rule: FillRule,
    paint: &VectorPaint,
    tx: Affine2,
    local_fn: impl FnOnce() -> crate::path::Polygon,
    clips: &[(crate::path::Polygon, FillRule)],
    vis: Rect,
    scale: usize,
    stride: usize,
    out: &mut [u8],
) {
    match paint {
        VectorPaint::Solid(argb) => raster_poly(poly, rule, *argb, clips, vis, scale, stride, out),
        VectorPaint::Gradient(grad) => {
            let local = local_fn();
            let Some(lb) = local.bounds() else {
                return;
            };
            let mut ext_clips = clips.to_vec();
            ext_clips.push((poly.clone(), rule));
            for (band, argb) in expand_gradient(grad, lb, tx) {
                raster_poly(
                    &band,
                    FillRule::EvenOdd,
                    argb,
                    &ext_clips,
                    vis,
                    scale,
                    stride,
                    out,
                );
            }
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "reference rasterizer helper")]
fn raster_poly(
    poly: &crate::path::Polygon,
    rule: FillRule,
    argb: u32,
    clips: &[(crate::path::Polygon, FillRule)],
    vis: Rect,
    scale: usize,
    stride: usize,
    out: &mut [u8],
) {
    let [a, r, g, b] = argb.to_be_bytes();
    if a == 0 {
        return;
    }
    let Some(bb) = poly.bounds() else {
        return;
    };
    let min_x = ((bb[0] * scale as f64).floor() as i32).max(vis.left * scale as i32);
    let min_y = ((bb[1] * scale as f64).floor() as i32).max(vis.top * scale as i32);
    let max_x = ((bb[2] * scale as f64).ceil() as i32).min(vis.right() * scale as i32);
    let max_y = ((bb[3] * scale as f64).ceil() as i32).min(vis.bottom() * scale as i32);
    for py in min_y..max_y {
        for px in min_x..max_x {
            let mut hits = 0_u16;
            for sy in 0..2 {
                for sx in 0..2 {
                    let pt = [
                        (f64::from(px) + (f64::from(sx) + 0.5) * 0.5) / scale as f64,
                        (f64::from(py) + (f64::from(sy) + 0.5) * 0.5) / scale as f64,
                    ];
                    if poly.contains(pt, rule) && clips.iter().all(|(c, r)| c.contains(pt, *r)) {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                let eff = ((u16::from(a) * hits + 2) / 4) as u8;
                let off = (py as usize * stride + px as usize) * 4;
                let dst: &mut [u8; 4] = (&mut out[off..off + 4])
                    .try_into()
                    .unwrap_or_else(|_| unreachable!());
                blend_rgba(dst, [r, g, b], eff);
            }
        }
    }
}

/// Rasterize `CellOp`s generated by [`crate::classify`] at `DENSITY` (3×) resolution.
pub fn rasterize_cells(cells: &[CellOp], canvas_w: u16, canvas_h: u16) -> Vec<u8> {
    let scale = usize::from(DENSITY);
    let stride = usize::from(canvas_w) * scale;
    let rows = usize::from(canvas_h) * scale;
    let mut out = vec![0_u8; stride * rows * 4];
    for cell in cells {
        match *cell {
            CellOp::Solid { rect, alpha, rgb } => {
                let [_, r, g, b] = rgb.to_be_bytes();
                for row in rect.top.max(0)..rect.bottom().min(i32::from(canvas_h)) {
                    for sy in 0..scale {
                        let py = row as usize * scale + sy;
                        for col in rect.left.max(0)..rect.right().min(i32::from(canvas_w)) {
                            for sx in 0..scale {
                                let px = col as usize * scale + sx;
                                let off = (py * stride + px) * 4;
                                let dst: &mut [u8; 4] = (&mut out[off..off + 4])
                                    .try_into()
                                    .unwrap_or_else(|_| unreachable!());
                                blend_rgba(dst, [r, g, b], alpha);
                            }
                        }
                    }
                }
            }
            CellOp::Edge {
                rect,
                size,
                template,
                opacity_level,
                rgb,
            } => {
                let [_, r, g, b] = rgb.to_be_bytes();
                let shape_a = opacity_from_level(opacity_level);
                let s_sub = usize::from(size) * scale;
                for sy in 0..s_sub {
                    let py = rect.top as usize * scale + sy;
                    if py >= rows {
                        continue;
                    }
                    let ly = (sy as f32 + 0.5) / s_sub as f32;
                    for sx in 0..s_sub {
                        let px = rect.left as usize * scale + sx;
                        if px >= stride {
                            continue;
                        }
                        let lx = (sx as f32 + 0.5) / s_sub as f32;
                        let sd = eval_half_plane(template, [lx, ly]);
                        // Match fwidth analytical AA in screen pixels (`1 / s_sub` cell units).
                        let aa = 1.0 / s_sub as f32;
                        let cov = (0.5 - sd / aa).clamp(0.0, 1.0);
                        let eff = (f32::from(shape_a) * cov).round() as u8;
                        if eff > 0 {
                            let off = (py * stride + px) * 4;
                            let dst: &mut [u8; 4] = (&mut out[off..off + 4])
                                .try_into()
                                .unwrap_or_else(|_| unreachable!());
                            blend_rgba(dst, [r, g, b], eff);
                        }
                    }
                }
            }
        }
    }
    out
}
