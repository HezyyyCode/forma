use super::flex::{Track, distribute};
use super::{LIMIT, Solver, clamp_height, offset, percentage};
use forma_model::{Align, EngineError, Layout, Node, Rect, Size, TrackLimit};
use std::ops::Range;

struct Cell {
    columns: Range<usize>,
    rows: Range<usize>,
}

fn place(parent: &Node, children: &[&Node], count: usize) -> Result<Vec<Cell>, EngineError> {
    if !(1..=4096).contains(&count) {
        return Err(EngineError::Layout(format!(
            "{}: invalid column count",
            parent.key
        )));
    }
    let mut occupied = vec![0; count];
    let mut cells = Vec::with_capacity(children.len());
    if let Layout::Template { areas, .. } = &parent.style.layout {
        for child in children {
            let area = areas
                .get(&child.key)
                .ok_or_else(|| EngineError::Layout(format!("{}: missing grid area", child.key)))?;
            let column = usize::from(area.column);
            let row = usize::from(area.row);
            let columns = column..column + usize::from(area.columns);
            let rows = row..row + usize::from(area.rows);
            if columns.is_empty() || rows.is_empty() || columns.end > count || rows.end > 16384 {
                return Err(EngineError::Layout(child.key.clone()));
            }
            cells.push(Cell { columns, rows });
        }
        let mut order: Vec<_> = cells.iter().zip(children).collect();
        order.sort_unstable_by_key(|(cell, _)| cell.rows.start);
        for (cell, child) in order {
            let slots = &mut occupied[cell.columns.clone()];
            if slots.iter().any(|end| *end > cell.rows.start) {
                return Err(EngineError::Layout(format!(
                    "{}: overlapping grid area",
                    child.key
                )));
            }
            slots.fill(cell.rows.end);
        }
        return Ok(cells);
    }
    let (mut row, mut column) = (0, 0);
    for child in children {
        let width = usize::from(child.style.span.max(1));
        let height = usize::from(child.style.row_span.max(1));
        if width > count {
            return Err(EngineError::Layout(child.key.clone()));
        }
        loop {
            if column + width > count {
                column = 0;
                row += 1;
            }
            if row + height > 16384 {
                return Err(EngineError::Layout(child.key.clone()));
            }
            let columns = column..column + width;
            let slots = &mut occupied[columns.clone()];
            if let Some(blocked) = slots.iter().rposition(|end| *end > row) {
                column += blocked + 1;
                continue;
            }
            let rows = row..row + height;
            slots.fill(rows.end);
            cells.push(Cell { columns, rows });
            column += width;
            break;
        }
    }
    Ok(cells)
}

fn allocate_columns(sizes: &mut [Track], tracks: &[Size], space: i64) {
    let mut capped = false;
    for (size, track) in sizes.iter_mut().zip(tracks) {
        size.grow = if matches!(
            track,
            Size::MinMax {
                max: TrackLimit::Px(_),
                ..
            }
        ) {
            capped = true;
            1
        } else {
            0
        };
    }
    if capped {
        distribute(sizes, space);
    }
    let mut free = space;
    let mut total = 0_i64;
    for (size, track) in sizes.iter_mut().zip(tracks) {
        size.grow = match track {
            Size::Fr(weight)
            | Size::MinMax {
                max: TrackLimit::Fr(weight),
                ..
            } => *weight,
            _ => 0,
        };
        if size.grow == 0 {
            free -= i64::from(size.size);
        }
        total += i64::from(size.grow);
    }
    while total > 0 && free > 0 {
        let mut frozen = false;
        for size in &mut *sizes {
            let weight = i64::from(size.grow);
            if weight > 0 && i64::from(size.size) * total > free * weight {
                free -= i64::from(size.size);
                total -= weight;
                size.grow = 0;
                frozen = true;
            }
        }
        if !frozen {
            for size in &mut *sizes {
                if size.grow > 0 {
                    size.size = 0;
                }
            }
            distribute(sizes, space);
            break;
        }
    }
}

fn edges(tracks: &[Track], gap: i32) -> Result<Vec<i32>, EngineError> {
    let mut edges = Vec::with_capacity(tracks.len() + 1);
    let mut edge = 0;
    edges.push(edge);
    for track in tracks {
        edge += track.size + gap;
        if edge > LIMIT + gap {
            return Err(EngineError::Layout("grid extent".into()));
        }
        edges.push(edge);
    }
    Ok(edges)
}

fn spanning(tracks: &mut [Track], required: i32, gap: i32) {
    let available = i64::from(required) - i64::from(gap) * (tracks.len() - 1) as i64;
    if tracks.len() == 1 {
        let track = &mut tracks[0];
        if track.grow > 0 {
            track.size = track.size.max(required.min(track.max));
        }
    } else {
        distribute(tracks, available);
    }
}

impl Solver<'_, '_> {
    fn columns(
        &mut self,
        tracks: &[Size],
        cells: &[Cell],
        children: &[&Node],
        gap: i32,
        width: Option<i32>,
        minimum: bool,
    ) -> Result<Vec<i32>, EngineError> {
        let mut sizes = Vec::with_capacity(tracks.len());
        let mut remainder = 50;
        for &track in tracks {
            let mut size = Track::flexible(0, 1);
            match track {
                Size::Px(value) => size = Track::flexible(value.into(), 0),
                Size::BasisPoints(_) if let Some(space) = width => {
                    size = Track::flexible(super::length(track, space, 0), 0);
                }
                Size::Percent(fraction) if let Some(space) = width => {
                    size = Track::flexible(percentage(space, fraction, &mut remainder), 0);
                }
                Size::Fit(cap) => size.max = cap.into(),
                Size::Fr(_) if width.is_some() => size.grow = 0,
                Size::MinMax { min, max } => {
                    size.size = min.into();
                    match max {
                        TrackLimit::Px(cap) => size.max = i32::from(cap.max(min)),
                        TrackLimit::Fr(_) if width.is_some() => size.grow = 0,
                        _ => {}
                    }
                }
                _ => {}
            }
            sizes.push(size);
        }
        if sizes.iter().any(|size| size.grow > 0) {
            for single in [true, false] {
                for (cell, child) in cells.iter().zip(children) {
                    if (cell.columns.len() == 1) != single {
                        continue;
                    }
                    let group = &mut sizes[cell.columns.clone()];
                    if !group.iter().any(|size| size.grow > 0) {
                        continue;
                    }
                    let track = tracks[cell.columns.start];
                    let min_content =
                        track == Size::MinContent || (minimum && track != Size::MaxContent);
                    let required =
                        self.content_width(child, min_content)? + child.style.margin.horizontal();
                    spanning(group, required, gap);
                }
            }
        }
        if let Some(available) = width {
            allocate_columns(
                &mut sizes,
                tracks,
                i64::from(available) - i64::from(gap) * (tracks.len() - 1) as i64,
            );
        }
        edges(&sizes, gap)
    }

    pub(super) fn grid_width(
        &mut self,
        parent: &Node,
        children: &[&Node],
        tracks: &[Size],
        minimum: bool,
    ) -> Result<i32, EngineError> {
        let cells = place(parent, children, tracks.len())?;
        let col_gap = i32::from(parent.style.gap.column);
        let columns = self.columns(tracks, &cells, children, col_gap, None, minimum)?;
        Ok(columns[tracks.len()] - col_gap)
    }

    pub(super) fn grid(
        &mut self,
        parent: &Node,
        area: Rect,
        children: &[&Node],
        tracks: &[Size],
    ) -> Result<Vec<Rect>, EngineError> {
        let cells = place(parent, children, tracks.len())?;
        let col_gap = i32::from(parent.style.gap.column);
        let row_gap = i32::from(parent.style.gap.row);
        let columns = self.columns(tracks, &cells, children, col_gap, Some(area.width), false)?;
        let count = cells.iter().map(|cell| cell.rows.end).max().unwrap_or(0);
        let mut rows = vec![Track::flexible(0, 1); count];
        let mut boxes = Vec::with_capacity(children.len());
        for (child, cell) in children.iter().zip(&cells) {
            let margin = child.style.margin;
            let extent = columns[cell.columns.end] - columns[cell.columns.start] - col_gap;
            let width = self.width(child, extent - margin.horizontal(), true)?;
            let height = self.resolved_height(child.resolve(width), area.height, width)?;
            if cell.rows.len() == 1 {
                let row = &mut rows[cell.rows.start];
                row.size = row.size.max(height + margin.vertical());
            }
            boxes.push(Rect::new(
                area.left + columns[cell.columns.start] + i32::from(margin.left),
                0,
                width,
                height,
            ));
        }
        for ((child, cell), bounds) in children.iter().zip(&cells).zip(&boxes) {
            if cell.rows.len() > 1 {
                spanning(
                    &mut rows[cell.rows.clone()],
                    bounds.height + child.style.margin.vertical(),
                    row_gap,
                );
            }
        }
        let positions = edges(&rows, row_gap)?;
        for ((child, cell), bounds) in children.iter().zip(cells).zip(&mut boxes) {
            let margin = child.style.margin;
            let block =
                positions[cell.rows.end] - positions[cell.rows.start] - row_gap - margin.vertical();
            let item = &child.resolve(bounds.width).style;
            if parent.style.align == Align::Stretch
                && item.height == Size::Auto
                && item.constraints.aspect_ratio.is_none()
            {
                bounds.height = clamp_height(item, block);
            }
            bounds.top = area.top
                + positions[cell.rows.start]
                + i32::from(margin.top)
                + offset(parent.style.align, block - bounds.height);
        }
        Ok(boxes)
    }
}
