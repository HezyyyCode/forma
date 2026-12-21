use crate::{
    codebook::{eval_half_plane, opacity_from_level, quantize_half_plane, quantize_opacity},
    gradient::expand_gradient,
    path::{Polygon, flatten},
    stroke::expand_stroke,
};
use forma_model::{Affine2, FillRule, Rect, VectorCommand, VectorGraphic, VectorPaint};

/// Output primitive emitted by the adaptive quadtree vector classifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellOp {
    /// A uniformly covered rectangular tile.
    Solid {
        /// Tile bounds in canvas coordinates.
        rect: Rect,
        /// Coverage from 0 to 255.
        alpha: u8,
        /// Unpremultiplied RGB color.
        rgb: u32,
    },
    /// A boundary tile represented by a quantized half-plane.
    Edge {
        /// Tile bounds in canvas coordinates.
        rect: Rect,
        /// Edge tile side length in logical pixels.
        size: u8,
        /// Index into the shared half-plane codebook.
        template: u16,
        /// Two-bit index into [`crate::OPACITY_LEVELS`].
        opacity_level: u8,
        /// Unpremultiplied color inside the edge.
        rgb: u32,
    },
}

/// Configuration for adaptive vector classification.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VectorConfig {
    /// Allowed error when fitting an edge to a half-plane.
    pub edge_tolerance: f64,
    /// Tolerance used to flatten curves before classification.
    pub curve_tolerance: f64,
}

impl Default for VectorConfig {
    fn default() -> Self {
        Self {
            edge_tolerance: 0.25,
            curve_tolerance: 1.0 / 32.0,
        }
    }
}

struct ClipRegion {
    poly: Polygon,
    rule: FillRule,
    edges: Vec<([f64; 2], [f64; 2])>,
}

struct LayerShape {
    poly: Polygon,
    rule: FillRule,
    edges: Vec<([f64; 2], [f64; 2])>,
    clips: Vec<ClipRegion>,
    argb: u32,
}

/// Classify a `VectorGraphic` mapped into `bounds`, clipped to `clip`, with optional `extra_transform`.
pub fn classify(
    graphic: &VectorGraphic,
    bounds: Rect,
    clip: Rect,
    extra_transform: Affine2,
    config: VectorConfig,
) -> Vec<CellOp> {
    // A transform can move the graphic into a clip outside its original bounds.
    let visible = if extra_transform == Affine2::IDENTITY {
        let Some(visible) = bounds.intersect(clip) else {
            return Vec::new();
        };
        visible
    } else {
        clip
    };
    if visible.width <= 0 || visible.height <= 0 || bounds.width <= 0 || bounds.height <= 0 {
        return Vec::new();
    }
    let Ok(base_tx) = graphic
        .view_box_transform(bounds)
        .and_then(|tx| tx.then(extra_transform))
    else {
        return Vec::new();
    };

    let mut layers = Vec::new();
    collect_commands(
        &graphic.commands,
        base_tx,
        &[],
        config.curve_tolerance,
        &mut layers,
    );

    let mut out = Vec::new();
    let gw = visible.width as usize;
    let gh = visible.height as usize;
    let mut grid = vec![0_u8; gw * gh];

    for layer in &layers {
        let alpha = ((layer.argb >> 24) & 0xff) as u8;
        if alpha == 0 {
            continue;
        }
        let Some(pbox) = layer.poly.bounds() else {
            continue;
        };
        let p_left = (pbox[0].floor() as i32).max(visible.left);
        let p_top = (pbox[1].floor() as i32).max(visible.top);
        let p_right = (pbox[2].ceil() as i32).min(visible.right());
        let p_bottom = (pbox[3].ceil() as i32).min(visible.bottom());
        if p_left >= p_right || p_top >= p_bottom {
            continue;
        }
        let shape_level = quantize_opacity(alpha);
        let rgb = layer.argb & 0x00ff_ffff;
        grid.fill(0);

        let mut edges = Vec::new();
        let x0 = p_left;
        let y0 = p_top;
        for gy in (y0..p_bottom).step_by(8) {
            for gx in (x0..p_right).step_by(8) {
                classify_cell(
                    gx,
                    gy,
                    8,
                    visible,
                    layer,
                    shape_level,
                    rgb,
                    config.edge_tolerance,
                    &mut grid,
                    &mut edges,
                );
            }
        }
        emit_merged_grid(visible, &mut grid, rgb, &mut out);
        // Group non-overlapping edge cells of this layer by carrier size to avoid
        // alternating font runs inside HUD/Flat streams.
        edges.sort_by_key(|op| match op {
            CellOp::Edge { size, .. } => *size,
            CellOp::Solid { .. } => 0,
        });
        out.extend(edges);
    }
    out
}

fn collect_commands(
    commands: &[VectorCommand],
    tx: Affine2,
    clips: &[ClipRegion],
    curve_tol: f64,
    out: &mut Vec<LayerShape>,
) {
    for cmd in commands {
        match cmd {
            VectorCommand::Fill { path, fill } => {
                push_painted(
                    flatten(path, tx, curve_tol),
                    fill.rule,
                    &fill.paint,
                    tx,
                    clips,
                    || flatten(path, Affine2::IDENTITY, curve_tol),
                    out,
                );
            }
            VectorCommand::Stroke { path, stroke } => {
                let poly = expand_stroke(path, stroke, tx, curve_tol);
                push_painted(
                    poly,
                    FillRule::NonZero,
                    &stroke.paint,
                    tx,
                    clips,
                    || expand_stroke(path, stroke, Affine2::IDENTITY, curve_tol),
                    out,
                );
            }
            VectorCommand::Clip {
                path,
                rule,
                commands,
            } => {
                let poly = flatten(path, tx, curve_tol);
                let edges: Vec<_> = poly.edges().collect();
                let mut next_clips = Vec::with_capacity(clips.len() + 1);
                for c in clips {
                    next_clips.push(ClipRegion {
                        poly: c.poly.clone(),
                        rule: c.rule,
                        edges: c.edges.clone(),
                    });
                }
                next_clips.push(ClipRegion {
                    poly,
                    rule: *rule,
                    edges,
                });
                collect_commands(commands, tx, &next_clips, curve_tol, out);
            }
            VectorCommand::Transform {
                transform,
                commands,
            } => {
                if let Ok(next_tx) = transform.then(tx) {
                    collect_commands(commands, next_tx, clips, curve_tol, out);
                }
            }
        }
    }
}

fn push_painted(
    poly: Polygon,
    rule: FillRule,
    paint: &VectorPaint,
    tx: Affine2,
    clips: &[ClipRegion],
    local_poly_fn: impl FnOnce() -> Polygon,
    out: &mut Vec<LayerShape>,
) {
    match paint {
        VectorPaint::Solid(argb) => {
            let edges = poly.edges().collect();
            let cloned_clips = clips
                .iter()
                .map(|c| ClipRegion {
                    poly: c.poly.clone(),
                    rule: c.rule,
                    edges: c.edges.clone(),
                })
                .collect();
            out.push(LayerShape {
                poly,
                rule,
                edges,
                clips: cloned_clips,
                argb: *argb,
            });
        }
        VectorPaint::Gradient(grad) => {
            let local_poly = local_poly_fn();
            let Some(local_bounds) = local_poly.bounds() else {
                return;
            };
            let shape_edges: Vec<_> = poly.edges().collect();
            for (band_poly, argb) in expand_gradient(grad, local_bounds, tx) {
                let band_edges = band_poly.edges().collect();
                let mut band_clips: Vec<ClipRegion> = clips
                    .iter()
                    .map(|c| ClipRegion {
                        poly: c.poly.clone(),
                        rule: c.rule,
                        edges: c.edges.clone(),
                    })
                    .collect();
                band_clips.push(ClipRegion {
                    poly: poly.clone(),
                    rule,
                    edges: shape_edges.clone(),
                });
                out.push(LayerShape {
                    poly: band_poly,
                    rule: FillRule::EvenOdd,
                    edges: band_edges,
                    clips: band_clips,
                    argb,
                });
            }
        }
    }
}

fn point_inside(layer: &LayerShape, pt: [f64; 2]) -> bool {
    layer.poly.contains(pt, layer.rule)
        && layer
            .clips
            .iter()
            .all(|clip| clip.poly.contains(pt, clip.rule))
}

fn clip_segment_to_box(
    a: [f64; 2],
    b: [f64; 2],
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> Option<([f64; 2], [f64; 2])> {
    if (a[0] < min_x && b[0] < min_x)
        || (a[0] > max_x && b[0] > max_x)
        || (a[1] < min_y && b[1] < min_y)
        || (a[1] > max_y && b[1] > max_y)
    {
        return None;
    }
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let mut t0 = 0.0_f64;
    let mut t1 = 1.0_f64;
    for (p, q) in [
        (-dx, a[0] - min_x),
        (dx, max_x - a[0]),
        (-dy, a[1] - min_y),
        (dy, max_y - a[1]),
    ] {
        if p.abs() < 1e-12 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                t0 = t0.max(r);
            } else {
                if r < t0 {
                    return None;
                }
                t1 = t1.min(r);
            }
        }
    }
    if t1 < t0 {
        return None;
    }
    Some((
        [a[0] + t0 * dx, a[1] + t0 * dy],
        [a[0] + t1 * dx, a[1] + t1 * dy],
    ))
}

#[expect(clippy::too_many_arguments, reason = "quadtree recursive classifier")]
fn classify_cell(
    x: i32,
    y: i32,
    s: i32,
    visible: Rect,
    layer: &LayerShape,
    shape_level: u8,
    rgb: u32,
    tol: f64,
    grid: &mut [u8],
    edges_out: &mut Vec<CellOp>,
) {
    let cell = Rect::new(x, y, s, s);
    let Some(clipped) = cell.intersect(visible) else {
        return;
    };
    let fully_inside = clipped == cell;

    let min_x = f64::from(x);
    let min_y = f64::from(y);
    let max_x = f64::from(x + s);
    let max_y = f64::from(y + s);

    let mut poly_segs = Vec::new();
    for &(a, b) in &layer.edges {
        if let Some(seg) = clip_segment_to_box(a, b, min_x, min_y, max_x, max_y) {
            poly_segs.push(seg);
        }
    }
    let mut clip_segs = Vec::new();
    let mut active_clip_sources = 0_usize;
    for clip in &layer.clips {
        let before = clip_segs.len();
        for &(a, b) in &clip.edges {
            if let Some(seg) = clip_segment_to_box(a, b, min_x, min_y, max_x, max_y) {
                clip_segs.push(seg);
            }
        }
        if clip_segs.len() > before {
            active_clip_sources += 1;
        }
    }

    if poly_segs.is_empty() && clip_segs.is_empty() {
        let cx = min_x + f64::from(s) * 0.5;
        let cy = min_y + f64::from(s) * 0.5;
        if point_inside(layer, [cx, cy]) {
            fill_grid(grid, visible, clipped, shape_level + 1);
        }
        return;
    }

    if s == 1 {
        let mut inside_count = 0_u16;
        for sy in 0..4 {
            for sx in 0..4 {
                let pt = [
                    min_x + (f64::from(sx) + 0.5) * 0.25,
                    min_y + (f64::from(sy) + 0.5) * 0.25,
                ];
                if point_inside(layer, pt) {
                    inside_count += 1;
                }
            }
        }
        if inside_count > 0 {
            let base_alpha = u16::from(opacity_from_level(shape_level));
            let eff = ((base_alpha * inside_count + 8) / 16) as u8;
            if eff >= 32 {
                let level = quantize_opacity(eff);
                fill_grid(grid, visible, cell, level + 1);
            }
        }
        return;
    }

    let source_count = usize::from(!poly_segs.is_empty()) + active_clip_sources;
    if fully_inside && source_count == 1 {
        let segs = if !poly_segs.is_empty() {
            &poly_segs
        } else {
            &clip_segs
        };
        if let Some(template) = try_fit_half_plane(x, y, s, segs, layer, tol) {
            edges_out.push(CellOp::Edge {
                rect: cell,
                size: s as u8,
                template,
                opacity_level: shape_level,
                rgb,
            });
            return;
        }
    }

    let half = s / 2;
    for dy in [0, half] {
        for dx in [0, half] {
            classify_cell(
                x + dx,
                y + dy,
                half,
                visible,
                layer,
                shape_level,
                rgb,
                tol,
                grid,
                edges_out,
            );
        }
    }
}

fn try_fit_half_plane(
    x: i32,
    y: i32,
    s: i32,
    segs: &[([f64; 2], [f64; 2])],
    layer: &LayerShape,
    tol: f64,
) -> Option<u16> {
    if segs.is_empty() {
        return None;
    }
    let sf = f64::from(s);
    let ox = f64::from(x);
    let oy = f64::from(y);

    let mut pts = Vec::with_capacity(segs.len() * 2);
    for &(a, b) in segs {
        pts.push([(a[0] - ox) / sf, (a[1] - oy) / sf]);
        pts.push([(b[0] - ox) / sf, (b[1] - oy) / sf]);
    }

    // Find the farthest pair of clipped endpoints to establish the chord direction.
    let mut best_d2 = -1.0_f64;
    let mut p0 = pts[0];
    let mut p1 = pts[0];
    for i in 0..pts.len() {
        for j in i + 1..pts.len() {
            let d2 = (pts[j][0] - pts[i][0]).powi(2) + (pts[j][1] - pts[i][1]).powi(2);
            if d2 > best_d2 {
                best_d2 = d2;
                p0 = pts[i];
                p1 = pts[j];
            }
        }
    }
    let len = best_d2.sqrt();
    if len < 1e-4 {
        return None;
    }
    let tx = (p1[0] - p0[0]) / len;
    let ty = (p1[1] - p0[1]) / len;
    let mut nx = -ty;
    let mut ny = tx;
    let mut c = -(nx * p0[0] + ny * p0[1]);

    // Determine which side of the line is inside by testing offset probes near the chord midpoint.
    let mid = [0.5 * (p0[0] + p1[0]), 0.5 * (p0[1] + p1[1])];
    let probe_dist = (tol / sf + 0.15).min(0.45);
    let plus_pt = [
        ox + (mid[0] + nx * probe_dist) * sf,
        oy + (mid[1] + ny * probe_dist) * sf,
    ];
    let minus_pt = [
        ox + (mid[0] - nx * probe_dist) * sf,
        oy + (mid[1] - ny * probe_dist) * sf,
    ];
    let plus_in = point_inside(layer, plus_pt);
    let minus_in = point_inside(layer, minus_pt);
    if plus_in == minus_in {
        return None;
    }
    if plus_in {
        nx = -nx;
        ny = -ny;
        c = -c;
    }

    let template = quantize_half_plane(nx, ny, c);
    let norm_tol = tol / sf;
    for &pt in &pts {
        let sd = f64::from(eval_half_plane(template, [pt[0] as f32, pt[1] as f32]));
        if sd.abs() > norm_tol {
            return None;
        }
    }
    // Verify 4 interior corner samples away from the boundary agree with exact winding.
    for corner in [[0.06, 0.06], [0.94, 0.06], [0.06, 0.94], [0.94, 0.94]] {
        let sd = f64::from(eval_half_plane(
            template,
            [corner[0] as f32, corner[1] as f32],
        ));
        if sd.abs() > norm_tol + 0.08 {
            let hp_in = sd <= 0.0;
            let exact_in = point_inside(layer, [ox + corner[0] * sf, oy + corner[1] * sf]);
            if hp_in != exact_in {
                return None;
            }
        }
    }
    Some(template)
}

fn fill_grid(grid: &mut [u8], visible: Rect, rect: Rect, val: u8) {
    let w = visible.width as usize;
    let start_x = (rect.left - visible.left) as usize;
    let end_x = (rect.right() - visible.left) as usize;
    for row in rect.top..rect.bottom() {
        let y = (row - visible.top) as usize;
        grid[y * w + start_x..y * w + end_x].fill(val);
    }
}

fn emit_merged_grid(visible: Rect, grid: &mut [u8], rgb: u32, out: &mut Vec<CellOp>) {
    let w = visible.width as usize;
    let h = visible.height as usize;
    for y in 0..h {
        let mut x = 0;
        while x < w {
            let val = grid[y * w + x];
            if val == 0 {
                x += 1;
                continue;
            }
            let mut rw = 1;
            while x + rw < w && grid[y * w + x + rw] == val {
                rw += 1;
            }
            let mut rh = 1;
            'rows: while y + rh < h {
                for cx in x..x + rw {
                    if grid[(y + rh) * w + cx] != val {
                        break 'rows;
                    }
                }
                rh += 1;
            }
            for cy in y..y + rh {
                grid[cy * w + x..cy * w + x + rw].fill(0);
            }
            out.push(CellOp::Solid {
                rect: Rect::new(
                    visible.left + x as i32,
                    visible.top + y as i32,
                    rw as i32,
                    rh as i32,
                ),
                alpha: opacity_from_level(val - 1),
                rgb,
            });
            x += rw;
        }
    }
}
