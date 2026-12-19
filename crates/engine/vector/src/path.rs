use forma_model::{Affine2, FillRule, Fx, Path, PathCmd};

/// A flattened polyline subpath in canvas coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Subpath {
    /// Vertices in traversal order.
    pub points: Vec<[f64; 2]>,
    /// Whether the source contour explicitly closes.
    pub closed: bool,
}

/// A flattened polygon composed of one or more subpaths.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Polygon {
    /// Contours that contribute to the polygon's fill.
    pub subpaths: Vec<Subpath>,
}

impl Polygon {
    /// Return `[min_x, min_y, max_x, max_y]` or `None` for an empty polygon.
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        let mut any = false;
        for sub in &self.subpaths {
            for &[x, y] in &sub.points {
                any = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
        any.then_some([min_x, min_y, max_x, max_y])
    }

    /// Iterate nonzero edges, closing contours for filling.
    pub fn edges(&self) -> impl Iterator<Item = ([f64; 2], [f64; 2])> + '_ {
        self.subpaths.iter().flat_map(|sub| {
            let n = sub.points.len();
            (0..n).filter_map(move |i| {
                if n < 2 {
                    return None;
                }
                let next = if i + 1 < n {
                    sub.points[i + 1]
                } else if sub.closed || sub.points[0] != sub.points[n - 1] {
                    sub.points[0]
                } else {
                    return None;
                };
                if sub.points[i] == next {
                    None
                } else {
                    Some((sub.points[i], next))
                }
            })
        })
    }

    /// Classify a point using the requested winding rule.
    pub fn contains(&self, [px, py]: [f64; 2], rule: FillRule) -> bool {
        let mut winding: i32 = 0;
        for (a, b) in self.edges() {
            if a[1] <= py {
                if b[1] > py && (b[0] - a[0]) * (py - a[1]) - (px - a[0]) * (b[1] - a[1]) > 0.0 {
                    winding += 1;
                }
            } else if b[1] <= py && (b[0] - a[0]) * (py - a[1]) - (px - a[0]) * (b[1] - a[1]) < 0.0
            {
                winding -= 1;
            }
        }
        match rule {
            FillRule::NonZero => winding != 0,
            FillRule::EvenOdd => winding.rem_euclid(2) != 0,
        }
    }

    /// Return a polygon with the matrix applied to each vertex.
    pub fn transform(&self, matrix: Affine2) -> Self {
        Self {
            subpaths: self
                .subpaths
                .iter()
                .map(|sub| Subpath {
                    points: sub.points.iter().map(|&pt| matrix.map(pt)).collect(),
                    closed: sub.closed,
                })
                .collect(),
        }
    }
}

/// Flatten a `Path` under `transform` with curve flatness tolerance `tol` (in pixels).
pub fn flatten(path: &Path, transform: Affine2, tol: f64) -> Polygon {
    let tol = tol.max(1e-3);
    let mut subpaths = Vec::new();
    let mut current: Option<Subpath> = None;
    let mut cur_pt = [0.0_f64; 2];
    let mut start_pt = [0.0_f64; 2];

    for &cmd in &path.0 {
        match cmd {
            PathCmd::MoveTo(pt) => {
                if let Some(sub) = current.take()
                    && !sub.points.is_empty()
                {
                    subpaths.push(sub);
                }
                let p = transform.map(pt.map(Fx::to_f64));
                cur_pt = p;
                start_pt = p;
                current = Some(Subpath {
                    points: vec![p],
                    closed: false,
                });
            }
            PathCmd::LineTo(pt) => {
                let p = transform.map(pt.map(Fx::to_f64));
                let sub = current.get_or_insert_with(|| Subpath {
                    points: vec![cur_pt],
                    closed: false,
                });
                if sub.points.last().copied() != Some(p) {
                    sub.points.push(p);
                }
                cur_pt = p;
            }
            PathCmd::QuadTo(c, pt) => {
                let c = transform.map(c.map(Fx::to_f64));
                let p = transform.map(pt.map(Fx::to_f64));
                let sub = current.get_or_insert_with(|| Subpath {
                    points: vec![cur_pt],
                    closed: false,
                });
                flatten_quad(cur_pt, c, p, tol, 0, &mut sub.points);
                cur_pt = p;
            }
            PathCmd::CubicTo(c1, c2, pt) => {
                let c1 = transform.map(c1.map(Fx::to_f64));
                let c2 = transform.map(c2.map(Fx::to_f64));
                let p = transform.map(pt.map(Fx::to_f64));
                let sub = current.get_or_insert_with(|| Subpath {
                    points: vec![cur_pt],
                    closed: false,
                });
                flatten_cubic(cur_pt, c1, c2, p, tol, 0, &mut sub.points);
                cur_pt = p;
            }
            PathCmd::Close => {
                if let Some(mut sub) = current.take() {
                    sub.closed = true;
                    if sub.points.len() > 1 && sub.points.last() == sub.points.first() {
                        sub.points.pop();
                    }
                    if !sub.points.is_empty() {
                        subpaths.push(sub);
                    }
                }
                cur_pt = start_pt;
            }
        }
    }
    if let Some(sub) = current
        && !sub.points.is_empty()
    {
        subpaths.push(sub);
    }
    Polygon { subpaths }
}

fn push_unique(out: &mut Vec<[f64; 2]>, pt: [f64; 2]) {
    if out.last().copied() != Some(pt) {
        out.push(pt);
    }
}

fn flatten_quad(
    p0: [f64; 2],
    p1: [f64; 2],
    p2: [f64; 2],
    tol: f64,
    depth: u8,
    out: &mut Vec<[f64; 2]>,
) {
    let mid_x = 0.5 * (p0[0] + p2[0]);
    let mid_y = 0.5 * (p0[1] + p2[1]);
    let err = (p1[0] - mid_x).hypot(p1[1] - mid_y) * 0.5;
    if err <= tol || depth >= 12 {
        push_unique(out, p2);
        return;
    }
    let q0 = [0.5 * (p0[0] + p1[0]), 0.5 * (p0[1] + p1[1])];
    let q1 = [0.5 * (p1[0] + p2[0]), 0.5 * (p1[1] + p2[1])];
    let r = [0.5 * (q0[0] + q1[0]), 0.5 * (q0[1] + q1[1])];
    flatten_quad(p0, q0, r, tol, depth + 1, out);
    flatten_quad(r, q1, p2, tol, depth + 1, out);
}

fn flatten_cubic(
    p0: [f64; 2],
    p1: [f64; 2],
    p2: [f64; 2],
    p3: [f64; 2],
    tol: f64,
    depth: u8,
    out: &mut Vec<[f64; 2]>,
) {
    let dx = p3[0] - p0[0];
    let dy = p3[1] - p0[1];
    let len = dx.hypot(dy);
    let (d1, d2) = if len < 1e-9 {
        (
            (p1[0] - p0[0]).hypot(p1[1] - p0[1]),
            (p2[0] - p0[0]).hypot(p2[1] - p0[1]),
        )
    } else {
        (
            ((p1[0] - p0[0]) * dy - (p1[1] - p0[1]) * dx).abs() / len,
            ((p2[0] - p0[0]) * dy - (p2[1] - p0[1]) * dx).abs() / len,
        )
    };
    if (d1.max(d2) * 0.75) <= tol || depth >= 12 {
        push_unique(out, p3);
        return;
    }
    let mid = |a: [f64; 2], b: [f64; 2]| [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
    let p01 = mid(p0, p1);
    let p12 = mid(p1, p2);
    let p23 = mid(p2, p3);
    let p012 = mid(p01, p12);
    let p123 = mid(p12, p23);
    let p0123 = mid(p012, p123);
    flatten_cubic(p0, p01, p012, p0123, tol, depth + 1, out);
    flatten_cubic(p0123, p123, p23, p3, tol, depth + 1, out);
}
