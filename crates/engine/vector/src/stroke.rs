use crate::path::{Polygon, Subpath, flatten};
use forma_model::{Affine2, LineCap, LineJoin, Path, Stroke};

/// Expand a stroked `Path` into a filled outline polygon under `transform`.
pub fn expand_stroke(path: &Path, stroke: &Stroke, transform: Affine2, tol: f64) -> Polygon {
    let half = stroke.width.to_f64() * 0.5;
    if half <= 0.0 {
        return Polygon::default();
    }
    let [a, b, c, d, _, _] = transform.coefficients();
    let max_scale = a.hypot(b).max(c.hypot(d)).max(1.0);
    let local_poly = flatten(path, Affine2::IDENTITY, tol / max_scale);

    let dashes: Vec<f64> = stroke.dash.iter().map(|v| v.to_f64().max(0.0)).collect();
    let has_dash = !dashes.is_empty() && dashes.iter().sum::<f64>() > 1e-6;

    let mut subpaths = Vec::new();
    for sub in &local_poly.subpaths {
        if sub.points.len() < 2 {
            continue;
        }
        if has_dash {
            for piece in apply_dash(sub, &dashes) {
                emit_polyline_stroke(
                    &piece,
                    false,
                    half,
                    stroke.cap,
                    stroke.join,
                    stroke.miter_limit.to_f64(),
                    &mut subpaths,
                );
            }
        } else {
            emit_polyline_stroke(
                &sub.points,
                sub.closed,
                half,
                stroke.cap,
                stroke.join,
                stroke.miter_limit.to_f64(),
                &mut subpaths,
            );
        }
    }
    Polygon { subpaths }.transform(transform)
}

fn apply_dash(sub: &Subpath, dashes: &[f64]) -> Vec<Vec<[f64; 2]>> {
    let mut pattern = dashes.to_vec();
    if pattern.len() % 2 == 1 {
        pattern.extend_from_within(..);
    }
    let n = sub.points.len();
    let seg_count = if sub.closed { n } else { n - 1 };
    let mut pieces = Vec::new();
    let mut current: Option<Vec<[f64; 2]>> = None;
    let mut dash_idx = 0_usize;
    let mut dash_rem = pattern[0];
    let mut drawing = true;

    for i in 0..seg_count {
        let p0 = sub.points[i];
        let p1 = sub.points[(i + 1) % n];
        let dx = p1[0] - p0[0];
        let dy = p1[1] - p0[1];
        let seg_len = dx.hypot(dy);
        if seg_len < 1e-9 {
            continue;
        }
        let mut t = 0.0;
        while t < seg_len - 1e-9 {
            let step = (seg_len - t).min(dash_rem);
            let a = [p0[0] + dx * (t / seg_len), p0[1] + dy * (t / seg_len)];
            let b = [
                p0[0] + dx * ((t + step) / seg_len),
                p0[1] + dy * ((t + step) / seg_len),
            ];
            if drawing {
                let piece = current.get_or_insert_with(|| vec![a]);
                if piece.last().copied() != Some(b) {
                    piece.push(b);
                }
            }
            t += step;
            dash_rem -= step;
            if dash_rem <= 1e-9 {
                if let Some(piece) = current.take()
                    && piece.len() >= 2
                {
                    pieces.push(piece);
                }
                dash_idx = (dash_idx + 1) % pattern.len();
                dash_rem = pattern[dash_idx];
                drawing = dash_idx.is_multiple_of(2);
            }
        }
    }
    if let Some(piece) = current
        && piece.len() >= 2
    {
        pieces.push(piece);
    }
    pieces
}

#[derive(Clone, Copy)]
struct Seg {
    a: [f64; 2],
    b: [f64; 2],
    dir: [f64; 2],
    normal: [f64; 2],
}

impl Seg {
    fn new(a: [f64; 2], b: [f64; 2]) -> Option<Self> {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = dx.hypot(dy);
        if len < 1e-9 {
            return None;
        }
        let dir = [dx / len, dy / len];
        let normal = [-dir[1], dir[0]];
        Some(Self { a, b, dir, normal })
    }
}

fn add_pt(out: &mut Vec<[f64; 2]>, pt: [f64; 2]) {
    if out.last().copied() != Some(pt) {
        out.push(pt);
    }
}

fn emit_arc(out: &mut Vec<[f64; 2]>, center: [f64; 2], radius: f64, start_angle: f64, sweep: f64) {
    let steps = (sweep.abs() / 0.25).ceil().clamp(2.0, 24.0) as usize;
    for i in 1..steps {
        let theta = start_angle + sweep * (i as f64 / steps as f64);
        let (s, c) = theta.sin_cos();
        add_pt(out, [center[0] + radius * c, center[1] + radius * s]);
    }
}

#[expect(clippy::too_many_arguments, reason = "internal stroke contour builder")]
fn add_join(
    out: &mut Vec<[f64; 2]>,
    center: [f64; 2],
    n0: [f64; 2],
    n1: [f64; 2],
    half: f64,
    outer_side: bool,
    join: LineJoin,
    miter_limit: f64,
) {
    let p0 = [center[0] + n0[0] * half, center[1] + n0[1] * half];
    let p1 = [center[0] + n1[0] * half, center[1] + n1[1] * half];
    if !outer_side {
        add_pt(out, p0);
        add_pt(out, p1);
        return;
    }
    add_pt(out, p0);
    match join {
        LineJoin::Bevel => {}
        LineJoin::Round => {
            let a0 = n0[1].atan2(n0[0]);
            let a1 = n1[1].atan2(n1[0]);
            let mut sweep = a1 - a0;
            if sweep > std::f64::consts::PI {
                sweep -= std::f64::consts::TAU;
            } else if sweep < -std::f64::consts::PI {
                sweep += std::f64::consts::TAU;
            }
            emit_arc(out, center, half, a0, sweep);
        }
        LineJoin::Miter => {
            let dot = n0[0] * n1[0] + n0[1] * n1[1];
            let denom = 1.0 + dot;
            if denom > 1e-6 {
                let miter_len_sq = 2.0 / denom;
                if miter_len_sq <= miter_limit * miter_limit {
                    let mx = (n0[0] + n1[0]) / denom * half;
                    let my = (n0[1] + n1[1]) / denom * half;
                    add_pt(out, [center[0] + mx, center[1] + my]);
                }
            }
        }
    }
    add_pt(out, p1);
}

fn add_cap(
    out: &mut Vec<[f64; 2]>,
    center: [f64; 2],
    dir: [f64; 2],
    normal: [f64; 2],
    half: f64,
    cap: LineCap,
) {
    let start = [center[0] + normal[0] * half, center[1] + normal[1] * half];
    let end = [center[0] - normal[0] * half, center[1] - normal[1] * half];
    add_pt(out, start);
    match cap {
        LineCap::Butt => {}
        LineCap::Square => {
            add_pt(out, [start[0] + dir[0] * half, start[1] + dir[1] * half]);
            add_pt(out, [end[0] + dir[0] * half, end[1] + dir[1] * half]);
        }
        LineCap::Round => {
            let a0 = normal[1].atan2(normal[0]);
            let cross = normal[0] * dir[1] - normal[1] * dir[0];
            let sweep = if cross >= 0.0 {
                std::f64::consts::PI
            } else {
                -std::f64::consts::PI
            };
            emit_arc(out, center, half, a0, sweep);
        }
    }
    add_pt(out, end);
}

fn emit_polyline_stroke(
    points: &[[f64; 2]],
    closed: bool,
    half: f64,
    cap: LineCap,
    join: LineJoin,
    miter_limit: f64,
    out: &mut Vec<Subpath>,
) {
    let mut segs = Vec::with_capacity(points.len());
    for pair in points.windows(2) {
        if let Some(seg) = Seg::new(pair[0], pair[1]) {
            segs.push(seg);
        }
    }
    if closed
        && points.len() >= 2
        && let Some(seg) = Seg::new(points[points.len() - 1], points[0])
    {
        segs.push(seg);
    }
    if segs.is_empty() {
        return;
    }

    if closed {
        let mut left = Vec::new();
        let mut right = Vec::new();
        let count = segs.len();
        for i in 0..count {
            let prev = segs[i];
            let next = segs[(i + 1) % count];
            let cross = prev.dir[0] * next.dir[1] - prev.dir[1] * next.dir[0];
            add_join(
                &mut left,
                prev.b,
                prev.normal,
                next.normal,
                half,
                cross < 0.0,
                join,
                miter_limit,
            );
            add_join(
                &mut right,
                prev.b,
                [-prev.normal[0], -prev.normal[1]],
                [-next.normal[0], -next.normal[1]],
                half,
                cross > 0.0,
                join,
                miter_limit,
            );
        }
        right.reverse();
        if !left.is_empty() {
            out.push(Subpath {
                points: left,
                closed: true,
            });
        }
        if !right.is_empty() {
            out.push(Subpath {
                points: right,
                closed: true,
            });
        }
        return;
    }

    let mut left = Vec::new();
    let mut right = Vec::new();
    let first = segs[0];
    let last = segs[segs.len() - 1];
    add_pt(
        &mut left,
        [
            first.a[0] + first.normal[0] * half,
            first.a[1] + first.normal[1] * half,
        ],
    );
    add_pt(
        &mut right,
        [
            first.a[0] - first.normal[0] * half,
            first.a[1] - first.normal[1] * half,
        ],
    );
    for pair in segs.windows(2) {
        let prev = pair[0];
        let next = pair[1];
        let cross = prev.dir[0] * next.dir[1] - prev.dir[1] * next.dir[0];
        add_join(
            &mut left,
            prev.b,
            prev.normal,
            next.normal,
            half,
            cross < 0.0,
            join,
            miter_limit,
        );
        add_join(
            &mut right,
            prev.b,
            [-prev.normal[0], -prev.normal[1]],
            [-next.normal[0], -next.normal[1]],
            half,
            cross > 0.0,
            join,
            miter_limit,
        );
    }
    let mut ring = left;
    add_cap(&mut ring, last.b, last.dir, last.normal, half, cap);
    ring.extend(right.into_iter().rev());
    add_cap(
        &mut ring,
        first.a,
        [-first.dir[0], -first.dir[1]],
        [-first.normal[0], -first.normal[1]],
        half,
        cap,
    );
    out.push(Subpath {
        points: ring,
        closed: true,
    });
}
