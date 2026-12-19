//! Vector path construction and hit testing in logical coordinates.
use super::{FillRule, Fx};
use crate::{Corners, Rect};
use serde::{Deserialize, Serialize};

/// One instruction in a vector path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PathCmd {
    /// Begin a subpath at a point.
    MoveTo([Fx; 2]),
    /// Draw a straight segment to the endpoint.
    LineTo([Fx; 2]),
    /// Draw a quadratic curve through a control point to an endpoint.
    QuadTo([Fx; 2], [Fx; 2]),
    /// Draw a cubic curve using two control points and an endpoint.
    CubicTo([Fx; 2], [Fx; 2], [Fx; 2]),
    /// Join the current point back to the start of this subpath.
    Close,
}

/// Immutable vector path encoded in fixed-point 1/64 px coordinates.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Path(pub Vec<PathCmd>);

impl Path {
    /// Begin recording an empty path.
    pub fn builder() -> PathBuilder {
        PathBuilder::default()
    }

    /// Trace a closed rectangle.
    pub fn rect(rect: Rect) -> Self {
        let mut b = Self::builder();
        b.move_to(rect.left as f32, rect.top as f32)
            .line_to(rect.right() as f32, rect.top as f32)
            .line_to(rect.right() as f32, rect.bottom() as f32)
            .line_to(rect.left as f32, rect.bottom() as f32)
            .close();
        b.build()
    }

    /// Trace a circle from its center and radius.
    pub fn circle(cx: f32, cy: f32, radius: f32) -> Self {
        Self::ellipse(cx, cy, radius, radius)
    }

    /// Trace an ellipse from its center and two axis radii.
    pub fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Self {
        let rx = rx.abs();
        let ry = ry.abs();
        if rx <= 0.0 || ry <= 0.0 {
            return Self::default();
        }
        // Standard 4-cubic-bezier kappa approximation for ellipse.
        const KAPPA: f32 = 0.552_284_8;
        let kx = rx * KAPPA;
        let ky = ry * KAPPA;
        let mut b = Self::builder();
        b.move_to(cx + rx, cy)
            .cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry)
            .cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy)
            .cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry)
            .cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy)
            .close();
        b.build()
    }

    /// Trace a rectangle with independent corner radii.
    pub fn rounded_rect(rect: Rect, corners: Corners) -> Self {
        if rect.width <= 0 || rect.height <= 0 {
            return Self::default();
        }
        let max_r = (rect.width.min(rect.height) / 2) as f32;
        let tl = f32::from(corners.top_left).min(max_r);
        let tr = f32::from(corners.top_right).min(max_r);
        let br = f32::from(corners.bottom_right).min(max_r);
        let bl = f32::from(corners.bottom_left).min(max_r);
        if tl <= 0.0 && tr <= 0.0 && br <= 0.0 && bl <= 0.0 {
            return Self::rect(rect);
        }
        const KAPPA: f32 = 0.552_284_8;
        let l = rect.left as f32;
        let t = rect.top as f32;
        let r = rect.right() as f32;
        let b = rect.bottom() as f32;
        let mut builder = Self::builder();
        builder.move_to(l + tl, t);
        builder.line_to(r - tr, t);
        if tr > 0.0 {
            let k = tr * KAPPA;
            builder.cubic_to(r - tr + k, t, r, t + tr - k, r, t + tr);
        }
        builder.line_to(r, b - br);
        if br > 0.0 {
            let k = br * KAPPA;
            builder.cubic_to(r, b - br + k, r - br + k, b, r - br, b);
        }
        builder.line_to(l + bl, b);
        if bl > 0.0 {
            let k = bl * KAPPA;
            builder.cubic_to(l + bl - k, b, l, b - bl + k, l, b - bl);
        }
        builder.line_to(l, t + tl);
        if tl > 0.0 {
            let k = tl * KAPPA;
            builder.cubic_to(l, t + tl - k, l + tl - k, t, l + tl, t);
        }
        builder.close();
        builder.build()
    }

    /// Test whether a point in local coordinates lies inside this path under `rule`.
    pub fn contains_point(&self, [px, py]: [f64; 2], rule: FillRule) -> bool {
        let mut winding: i32 = 0;
        let mut start = [0.0_f64; 2];
        let mut cur = [0.0_f64; 2];
        let mut has_subpath = false;

        let mut add_edge = |a: [f64; 2], b: [f64; 2]| {
            if a[1] <= py {
                if b[1] > py && (b[0] - a[0]) * (py - a[1]) - (px - a[0]) * (b[1] - a[1]) > 0.0 {
                    winding += 1;
                }
            } else if b[1] <= py && (b[0] - a[0]) * (py - a[1]) - (px - a[0]) * (b[1] - a[1]) < 0.0
            {
                winding -= 1;
            }
        };

        for &cmd in &self.0 {
            match cmd {
                PathCmd::MoveTo(pt) => {
                    if has_subpath && cur != start {
                        add_edge(cur, start);
                    }
                    start = pt.map(Fx::to_f64);
                    cur = start;
                    has_subpath = true;
                }
                PathCmd::LineTo(pt) => {
                    let next = pt.map(Fx::to_f64);
                    add_edge(cur, next);
                    cur = next;
                }
                PathCmd::QuadTo(c, pt) => {
                    let c = c.map(Fx::to_f64);
                    let next = pt.map(Fx::to_f64);
                    let steps = 8;
                    let mut prev = cur;
                    for i in 1..=steps {
                        let t = f64::from(i) / f64::from(steps);
                        let u = 1.0 - t;
                        let p = [
                            u * u * cur[0] + 2.0 * u * t * c[0] + t * t * next[0],
                            u * u * cur[1] + 2.0 * u * t * c[1] + t * t * next[1],
                        ];
                        add_edge(prev, p);
                        prev = p;
                    }
                    cur = next;
                }
                PathCmd::CubicTo(c1, c2, pt) => {
                    let c1 = c1.map(Fx::to_f64);
                    let c2 = c2.map(Fx::to_f64);
                    let next = pt.map(Fx::to_f64);
                    let steps = 12;
                    let mut prev = cur;
                    for i in 1..=steps {
                        let t = f64::from(i) / f64::from(steps);
                        let u = 1.0 - t;
                        let p = [
                            u * u * u * cur[0]
                                + 3.0 * u * u * t * c1[0]
                                + 3.0 * u * t * t * c2[0]
                                + t * t * t * next[0],
                            u * u * u * cur[1]
                                + 3.0 * u * u * t * c1[1]
                                + 3.0 * u * t * t * c2[1]
                                + t * t * t * next[1],
                        ];
                        add_edge(prev, p);
                        prev = p;
                    }
                    cur = next;
                }
                PathCmd::Close => {
                    if has_subpath && cur != start {
                        add_edge(cur, start);
                    }
                    cur = start;
                }
            }
        }
        if has_subpath && cur != start {
            add_edge(cur, start);
        }
        match rule {
            FillRule::NonZero => winding != 0,
            FillRule::EvenOdd => winding.rem_euclid(2) != 0,
        }
    }
}

/// Incrementally records line and curve segments for a [`Path`].
#[derive(Debug, Default)]
pub struct PathBuilder {
    cmds: Vec<PathCmd>,
    current: [f32; 2],
    start: [f32; 2],
}

impl PathBuilder {
    /// Begin a new subpath at the supplied coordinates.
    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.current = [x, y];
        self.start = [x, y];
        self.cmds
            .push(PathCmd::MoveTo([Fx::from_f32(x), Fx::from_f32(y)]));
        self
    }

    /// Append a straight segment from the current point.
    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.current = [x, y];
        self.cmds
            .push(PathCmd::LineTo([Fx::from_f32(x), Fx::from_f32(y)]));
        self
    }

    /// Append a quadratic Bézier segment with one control point.
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Self {
        self.current = [x, y];
        self.cmds.push(PathCmd::QuadTo(
            [Fx::from_f32(cx), Fx::from_f32(cy)],
            [Fx::from_f32(x), Fx::from_f32(y)],
        ));
        self
    }

    /// Append a cubic Bézier segment with two control points.
    pub fn cubic_to(
        &mut self,
        c1x: f32,
        c1y: f32,
        c2x: f32,
        c2y: f32,
        x: f32,
        y: f32,
    ) -> &mut Self {
        self.current = [x, y];
        self.cmds.push(PathCmd::CubicTo(
            [Fx::from_f32(c1x), Fx::from_f32(c1y)],
            [Fx::from_f32(c2x), Fx::from_f32(c2y)],
            [Fx::from_f32(x), Fx::from_f32(y)],
        ));
        self
    }

    /// Append an SVG-style elliptical arc converted into cubic Bézier segments.
    #[expect(clippy::too_many_arguments, reason = "standard SVG arc signature")]
    pub fn arc_to(
        &mut self,
        mut rx: f32,
        mut ry: f32,
        x_axis_rotation_deg: f32,
        large_arc: bool,
        sweep: bool,
        x: f32,
        y: f32,
    ) -> &mut Self {
        let [x0, y0] = self.current;
        if (x - x0).abs() < 1e-6 && (y - y0).abs() < 1e-6 {
            return self;
        }
        rx = rx.abs();
        ry = ry.abs();
        if rx < 1e-6 || ry < 1e-6 {
            return self.line_to(x, y);
        }
        let phi = f64::from(x_axis_rotation_deg).to_radians();
        let (sin_phi, cos_phi) = phi.sin_cos();
        let dx2 = f64::from(x0 - x) * 0.5;
        let dy2 = f64::from(y0 - y) * 0.5;
        let x1p = cos_phi * dx2 + sin_phi * dy2;
        let y1p = -sin_phi * dx2 + cos_phi * dy2;

        let mut rx = f64::from(rx);
        let mut ry = f64::from(ry);
        let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
        if lambda > 1.0 {
            let scale = lambda.sqrt();
            rx *= scale;
            ry *= scale;
        }

        let rx2 = rx * rx;
        let ry2 = ry * ry;
        let x1p2 = x1p * x1p;
        let y1p2 = y1p * y1p;
        let num = (rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2).max(0.0);
        let den = (rx2 * y1p2 + ry2 * x1p2).max(1e-12);
        let factor = if large_arc == sweep { -1.0 } else { 1.0 } * (num / den).sqrt();
        let cxp = factor * (rx * y1p / ry);
        let cyp = factor * (-ry * x1p / rx);

        let cx = cos_phi * cxp - sin_phi * cyp + f64::from(x0 + x) * 0.5;
        let cy = sin_phi * cxp + cos_phi * cyp + f64::from(y0 + y) * 0.5;

        let angle = |ux: f64, uy: f64, vx: f64, vy: f64| -> f64 {
            let dot = ux * vx + uy * vy;
            let len = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
            let cos_a = (dot / len.max(1e-12)).clamp(-1.0, 1.0);
            let sign = if ux * vy - uy * vx < 0.0 { -1.0 } else { 1.0 };
            sign * cos_a.acos()
        };

        let theta1 = angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
        let mut dtheta = angle(
            (x1p - cxp) / rx,
            (y1p - cyp) / ry,
            (-x1p - cxp) / rx,
            (-y1p - cyp) / ry,
        );
        if !sweep && dtheta > 0.0 {
            dtheta -= std::f64::consts::TAU;
        } else if sweep && dtheta < 0.0 {
            dtheta += std::f64::consts::TAU;
        }

        let segments = (dtheta.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0) as usize;
        let delta = dtheta / segments as f64;
        let alpha = (4.0 / 3.0) * (delta * 0.25).tan();

        for i in 0..segments {
            let t1 = theta1 + delta * i as f64;
            let t2 = t1 + delta;
            let (s1, c1) = t1.sin_cos();
            let (s2, c2) = t2.sin_cos();
            let p1x = c1 - alpha * s1;
            let p1y = s1 + alpha * c1;
            let p2x = c2 + alpha * s2;
            let p2y = s2 - alpha * c2;

            let map_pt = |px: f64, py: f64| -> [f32; 2] {
                let x_scaled = px * rx;
                let y_scaled = py * ry;
                [
                    (cos_phi * x_scaled - sin_phi * y_scaled + cx) as f32,
                    (sin_phi * x_scaled + cos_phi * y_scaled + cy) as f32,
                ]
            };
            let q1 = map_pt(p1x, p1y);
            let q2 = map_pt(p2x, p2y);
            let end = if i + 1 == segments {
                [x, y]
            } else {
                map_pt(c2, s2)
            };
            self.cubic_to(q1[0], q1[1], q2[0], q2[1], end[0], end[1]);
        }
        self
    }

    /// Connect the current point to the start of this subpath.
    pub fn close(&mut self) -> &mut Self {
        self.current = self.start;
        self.cmds.push(PathCmd::Close);
        self
    }

    /// Finish recording and return the path.
    pub fn build(self) -> Path {
        Path(self.cmds)
    }
}
