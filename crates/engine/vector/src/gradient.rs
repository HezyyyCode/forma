use crate::path::{Polygon, Subpath};
use forma_model::{Affine2, Fx, Gradient, GradientStop};

/// Sample an interpolated ARGB32 color at `t ∈ [0.0, 1.0]` across gradient stops.
pub fn interpolate_stops(stops: &[GradientStop], t: f32) -> u32 {
    if stops.is_empty() {
        return 0xff00_0000;
    }
    let t = t.clamp(0.0, 1.0);
    let pos = (t * 65535.0).round() as u16;
    if pos <= stops[0].offset || stops.len() == 1 {
        return stops[0].color;
    }
    for pair in stops.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if pos <= b.offset {
            let span = f32::from(b.offset.saturating_sub(a.offset)).max(1.0);
            let frac = f32::from(pos.saturating_sub(a.offset)) / span;
            return lerp_argb(a.color, b.color, frac);
        }
    }
    stops[stops.len() - 1].color
}

fn lerp_argb(c0: u32, c1: u32, t: f32) -> u32 {
    let [a0, r0, g0, b0] = c0.to_be_bytes();
    let [a1, r1, g1, b1] = c1.to_be_bytes();
    let mix = |x: u8, y: u8| -> u32 {
        let xf = f32::from(x);
        let yf = f32::from(y);
        u32::from((xf + (yf - xf) * t).round().clamp(0.0, 255.0) as u8)
    };
    (mix(a0, a1) << 24) | (mix(r0, r1) << 16) | (mix(g0, g1) << 8) | mix(b0, b1)
}

/// Expand a gradient into disjoint colored band polygons covering `local_bounds`, transformed by `tx`.
pub fn expand_gradient(
    gradient: &Gradient,
    local_bounds: [f64; 4],
    tx: Affine2,
) -> Vec<(Polygon, u32)> {
    let [min_x, min_y, max_x, max_y] = local_bounds;
    let corners = [
        [min_x, min_y],
        [max_x, min_y],
        [max_x, max_y],
        [min_x, max_y],
    ];
    match gradient {
        Gradient::Linear {
            start,
            end,
            stops,
            bands,
        } => {
            let s = start.map(Fx::to_f64);
            let e = end.map(Fx::to_f64);
            let dx = e[0] - s[0];
            let dy = e[1] - s[1];
            let len = dx.hypot(dy);
            let count = usize::from((*bands).clamp(2, 64));
            if len < 1e-6 || stops.is_empty() {
                let color = interpolate_stops(stops, 0.0);
                let rect = box_poly(min_x - 2.0, min_y - 2.0, max_x + 2.0, max_y + 2.0, tx);
                return vec![(rect, color)];
            }
            let ux = dx / len;
            let uy = dy / len;
            let vx = -uy;
            let vy = ux;
            let mut u_min = 0.0_f64;
            let mut u_max = len;
            let mut v_min = f64::INFINITY;
            let mut v_max = f64::NEG_INFINITY;
            for &[cx, cy] in &corners {
                let rx = cx - s[0];
                let ry = cy - s[1];
                let u = rx * ux + ry * uy;
                let v = rx * vx + ry * vy;
                u_min = u_min.min(u);
                u_max = u_max.max(u);
                v_min = v_min.min(v);
                v_max = v_max.max(v);
            }
            let pad = 2.0;
            v_min -= pad;
            v_max += pad;
            let mut result = Vec::with_capacity(count);
            for i in 0..count {
                let t0 = i as f64 / count as f64;
                let t1 = (i + 1) as f64 / count as f64;
                let u0 = if i == 0 { u_min - pad } else { len * t0 };
                let u1 = if i + 1 == count {
                    u_max + pad
                } else {
                    len * t1
                };
                if u1 <= u0 {
                    continue;
                }
                let pt = |u: f64, v: f64| tx.map([s[0] + u * ux + v * vx, s[1] + u * uy + v * vy]);
                let color = interpolate_stops(stops, ((t0 + t1) * 0.5) as f32);
                let poly = Polygon {
                    subpaths: vec![Subpath {
                        points: vec![pt(u0, v_min), pt(u1, v_min), pt(u1, v_max), pt(u0, v_max)],
                        closed: true,
                    }],
                };
                result.push((poly, color));
            }
            result
        }
        Gradient::Radial {
            center,
            radius,
            stops,
            bands,
        } => {
            let c = center.map(Fx::to_f64);
            let r = radius.to_f64();
            let count = usize::from((*bands).clamp(2, 64));
            if r <= 1e-6 || stops.is_empty() {
                let color = interpolate_stops(stops, 1.0);
                let rect = box_poly(min_x - 2.0, min_y - 2.0, max_x + 2.0, max_y + 2.0, tx);
                return vec![(rect, color)];
            }
            let max_r = corners
                .iter()
                .map(|&[x, y]| (x - c[0]).hypot(y - c[1]))
                .fold(r, f64::max)
                + 2.0;
            let mut result = Vec::with_capacity(count + 1);
            for i in 0..count {
                let t0 = i as f64 / count as f64;
                let t1 = (i + 1) as f64 / count as f64;
                let r0 = r * t0;
                let r1 = r * t1;
                let color = interpolate_stops(stops, ((t0 + t1) * 0.5) as f32);
                let mut subpaths = vec![circle_subpath(c, r1, false, tx)];
                if r0 > 1e-6 {
                    subpaths.push(circle_subpath(c, r0, true, tx));
                }
                result.push((Polygon { subpaths }, color));
            }
            if max_r > r + 1e-6 {
                let outer_color = interpolate_stops(stops, 1.0);
                let mut rect = box_poly(min_x - 2.0, min_y - 2.0, max_x + 2.0, max_y + 2.0, tx);
                rect.subpaths.push(circle_subpath(c, r, true, tx));
                result.push((rect, outer_color));
            }
            result
        }
    }
}

fn box_poly(min_x: f64, min_y: f64, max_x: f64, max_y: f64, tx: Affine2) -> Polygon {
    Polygon {
        subpaths: vec![Subpath {
            points: vec![
                tx.map([min_x, min_y]),
                tx.map([max_x, min_y]),
                tx.map([max_x, max_y]),
                tx.map([min_x, max_y]),
            ],
            closed: true,
        }],
    }
}

fn circle_subpath(center: [f64; 2], radius: f64, reverse: bool, tx: Affine2) -> Subpath {
    let steps = (radius * 1.5).ceil().clamp(16.0, 64.0) as usize;
    let mut points = Vec::with_capacity(steps);
    for i in 0..steps {
        let angle = std::f64::consts::TAU * (i as f64 / steps as f64);
        let angle = if reverse { -angle } else { angle };
        let (s, c) = angle.sin_cos();
        points.push(tx.map([center[0] + radius * c, center[1] + radius * s]));
    }
    Subpath {
        points,
        closed: true,
    }
}
