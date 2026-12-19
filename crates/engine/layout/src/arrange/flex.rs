use super::{LIMIT, Solver, clamp_height, clamp_width, offset, percentage};
use forma_model::{Align, EngineError, Layout, Node, Rect, Size};

#[derive(Clone, Copy)]
pub(super) struct Track {
    pub size: i32,
    pub min: i32,
    pub max: i32,
    pub grow: u16,
    pub shrink: i64,
}

impl Track {
    pub fn flexible(size: i32, grow: u16) -> Self {
        Self {
            size,
            min: size,
            max: LIMIT,
            grow,
            shrink: 0,
        }
    }

    fn weight(self, growing: bool) -> i64 {
        if growing && self.size < self.max {
            self.grow.into()
        } else if !growing && self.size > self.min {
            self.shrink
        } else {
            0
        }
    }
}

pub(super) fn distribute(tracks: &mut [Track], space: i64) -> i32 {
    let balance = space
        - tracks
            .iter()
            .map(|track| i64::from(track.size))
            .sum::<i64>();
    let growing = balance > 0;
    let mut remaining = balance.abs();
    while remaining > 0 {
        let total: i64 = tracks.iter().map(|track| track.weight(growing)).sum();
        if total == 0 {
            break;
        }
        let budget = remaining;
        let mut limited = false;
        for track in &mut *tracks {
            let weight = track.weight(growing);
            if weight == 0 {
                continue;
            }
            let share = if growing {
                budget * weight / total
            } else {
                (i128::from(budget) * i128::from(weight) / i128::from(total)) as i64
            };
            let capacity = if growing {
                track.max - track.size
            } else {
                track.size - track.min
            };
            let delta = share.min(capacity.into());
            limited |= delta < share;
            track.size += if growing {
                delta as i32
            } else {
                -(delta as i32)
            };
            remaining -= delta;
        }
        if !limited {
            for track in &mut *tracks {
                if remaining == 0 {
                    break;
                }
                if track.weight(growing) > 0 {
                    track.size += if growing { 1 } else { -1 };
                    remaining -= 1;
                }
            }
        }
    }
    if growing { remaining as i32 } else { 0 }
}

impl Solver<'_, '_> {
    pub(super) fn flex(
        &mut self,
        parent: &Node,
        area: Rect,
        children: &[&Node],
    ) -> Result<Vec<Rect>, EngineError> {
        let style = &parent.style;
        let horizontal = style.layout != Layout::Column;
        let wrap = style.layout == Layout::Flow;
        let stretch = style.align == Align::Stretch;
        let main_gap = i32::from(if horizontal {
            style.gap.column
        } else {
            style.gap.row
        });
        let cross_gap = i32::from(style.gap.row);
        let available = if horizontal { area.width } else { area.height };
        let mut tracks = Vec::with_capacity(children.len());
        let mut boxes = Vec::with_capacity(children.len());
        let mut remainder = 50;
        for child in children {
            let margin = child.style.margin;
            let main_margin = if horizontal {
                margin.horizontal()
            } else {
                margin.vertical()
            };
            let cross_margin = if horizontal {
                margin.vertical()
            } else {
                margin.horizontal()
            };
            let mut bounds = Rect::default();
            let resolved = if horizontal {
                *child
            } else {
                bounds.width = self.width(child, area.width - cross_margin, stretch)?;
                child.resolve(bounds.width)
            };
            let item = &resolved.style;
            let (dimension, min, max) = if horizontal {
                (
                    item.width,
                    item.constraints.min_width,
                    item.constraints.max_width,
                )
            } else {
                (
                    item.height,
                    item.constraints.min_height,
                    item.constraints.max_height,
                )
            };
            let (size, grow) = match dimension {
                Size::Percent(fraction) if available > 0 => {
                    let amount = percentage(available, fraction, &mut remainder);
                    (
                        if horizontal {
                            clamp_width(item, amount)
                        } else {
                            clamp_height(item, amount)
                        },
                        item.constraints.grow,
                    )
                }
                Size::Fr(weight) if available > 0 => (i32::from(min), weight),
                _ if horizontal => (
                    self.width(child, area.width - main_margin, false)?,
                    item.constraints.grow,
                ),
                _ => (
                    self.resolved_height(resolved, area.height, bounds.width)?,
                    item.constraints.grow,
                ),
            };
            tracks.push(Track {
                size,
                min: min.into(),
                max: max.map_or(LIMIT, i32::from).max(min.into()),
                grow,
                shrink: i64::from(item.constraints.shrink) * i64::from(size),
            });
            boxes.push(bounds);
        }
        let mut start = 0;
        let mut top = area.top;
        while start < children.len() {
            let mut end = start;
            let mut occupied = 0_i64;
            let mut free = i64::from(available);
            while end < children.len() {
                let m = children[end].style.margin;
                let main_margin = if horizontal {
                    i64::from(m.horizontal())
                } else {
                    i64::from(m.vertical())
                };
                let spacing = main_margin + if end == start { 0 } else { i64::from(main_gap) };
                occupied += spacing + i64::from(tracks[end].size);
                if wrap && end > start && occupied > i64::from(available) {
                    break;
                }
                free -= spacing;
                end += 1;
            }
            let slack = if available > 0 {
                distribute(&mut tracks[start..end], free)
            } else {
                0
            };
            let mut cursor = offset(style.justify, slack);
            let mut baseline = 0;
            let mut descent = 0;
            let mut line_height = if wrap { 0 } else { area.height };
            for index in start..end {
                let child = children[index];
                let item = &child.style;
                let margin = item.margin;
                let (lead_main, end_main, lead_cross, cross_total) = if horizontal {
                    (
                        i32::from(margin.left),
                        i32::from(margin.right),
                        i32::from(margin.top),
                        margin.vertical(),
                    )
                } else {
                    (
                        i32::from(margin.top),
                        i32::from(margin.bottom),
                        i32::from(margin.left),
                        margin.horizontal(),
                    )
                };
                let extra = if style.justify == Align::SpaceBetween && end > start + 1 {
                    (i64::from(slack) * (index - start) as i64 / (end - start - 1) as i64) as i32
                } else {
                    0
                };
                let main = cursor + lead_main + extra;
                let size = tracks[index].size;
                let bounds = &mut boxes[index];
                if horizontal {
                    let resolved = child.resolve(size);
                    let item = &resolved.style;
                    bounds.left = area.left + main;
                    bounds.width = size;
                    bounds.height = if !wrap
                        && area.height > 0
                        && stretch
                        && item.height == Size::Auto
                        && item.constraints.aspect_ratio.is_none()
                    {
                        clamp_height(item, area.height - cross_total)
                    } else {
                        self.resolved_height(resolved, area.height, size)?
                    };
                    if style.align == Align::Baseline {
                        let metrics = self.measure_resolved(resolved, size)?;
                        let shift = offset(item.justify, (bounds.height - metrics.height).max(0));
                        let base = metrics
                            .baseline
                            .map_or(bounds.height, |baseline| baseline + shift)
                            .min(bounds.height);
                        bounds.top = base;
                        baseline = baseline.max(base + lead_cross);
                        descent = descent.max(bounds.height - base + i32::from(margin.bottom));
                    }
                    if wrap || area.height == 0 {
                        line_height = line_height.max(bounds.height + cross_total);
                    }
                } else {
                    bounds.left = area.left
                        + lead_cross
                        + offset(style.align, area.width - bounds.width - cross_total);
                    bounds.top = area.top + main;
                    bounds.height = size;
                }
                cursor += lead_main + end_main + size + main_gap;
                if cursor > LIMIT {
                    return Err(EngineError::Layout(parent.key.clone()));
                }
            }
            if horizontal {
                line_height = line_height.max(baseline + descent);
                for index in start..end {
                    let bounds = &mut boxes[index];
                    let margin = children[index].style.margin;
                    let cross_total = margin.vertical();
                    if stretch {
                        let item = &children[index].resolve(bounds.width).style;
                        if item.height == Size::Auto && item.constraints.aspect_ratio.is_none() {
                            bounds.height = clamp_height(item, line_height - cross_total);
                        }
                    }
                    bounds.top = top
                        + if style.align == Align::Baseline {
                            baseline - bounds.top
                        } else {
                            i32::from(margin.top)
                                + offset(style.align, line_height - bounds.height - cross_total)
                        };
                }
                top += line_height + cross_gap;
                if top > LIMIT {
                    return Err(EngineError::Layout(parent.key.clone()));
                }
            }
            start = end;
        }
        Ok(boxes)
    }
}
