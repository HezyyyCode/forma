//! Lazy row composition with a retained, keyed pixel anchor.
use forma_model::{
    Binding, EngineError, Input, Response, ScrollAxis, ScrollPosition, Size, View, VirtualList,
};

/// Build visible rows and one neighboring row at each end. Row callbacks can borrow
/// application data. The session remembers the displayed key and the pixel offset.
/// Displayed names must be unique. Reordering preserves the same top row.
pub fn virtual_list<'a, K, M: 'static>(
    rows: &'a VirtualList<K>,
    row: impl Fn(&K) -> View<'a, M> + 'a,
) -> View<'a, M>
where
    K: Eq + std::hash::Hash + std::fmt::Display + Send + Sync + 'static,
{
    View::compose(move |ctx| {
        let Size::Px(height) = ctx.height else {
            return Err(EngineError::Layout(format!(
                "{}: virtual list requires a pixel height",
                ctx.id
            )));
        };
        let mut rows = rows.window(height)?;
        if let Some(position) = ctx.scroll_position() {
            rows.scroll_to(position.offset[1]);
            if let Some(anchor) = &position.anchor {
                rows.restore_name(&anchor.key, anchor.offset);
            }
        }
        let mut missing = Vec::new();
        if !ctx.is_controlled() {
            if ctx.follow == forma_model::ScrollFollow::End
                && ctx.viewports.at_end.contains(&ctx.id)
            {
                rows.seek(&forma_model::ScrollTarget::End);
            }
            if let Some(commands) = ctx.viewports.commands.get(&ctx.id) {
                for (_, op) in commands {
                    match op {
                        forma_model::ScrollOp::To(target) => {
                            if !rows.seek(target) {
                                missing.push(target.clone());
                            }
                        }
                        forma_model::ScrollOp::By(delta) => {
                            rows.scroll_by(delta[1]);
                        }
                    }
                }
            }
        }
        let (window, partial) = rows.buffered_rows(1);
        let mut root = ctx
            .node()
            .height(height)
            .scrollable(ScrollAxis::Vertical)
            .scroll_offset(0, partial);
        root.children.reserve(window.len());
        for (slot, key) in window.iter().enumerate() {
            let height = rows
                .row_height(key)
                .ok_or(EngineError::InvalidState("missing indexed row"))?;
            root.children
                .push(ctx.child(slot, row(key).key(key).height(height))?);
        }
        root.scroll_mut().missing = missing;
        root.scroll_mut().anchor = rows.position().anchor;
        root.scroll_mut().extent = Some(rows.scroll_extent());
        if ctx.control.interactive() {
            let id = ctx.id.clone();
            root.scroll_mut().action = Some(Binding::with_viewports(move |event, positions, _| {
                let (delta, source) = match event {
                    Input::ScrollTo { .. } => (0, None),
                    Input::Scroll(scroll) => (scroll.delta[1], None),
                    Input::Reveal { from, scroll } => (scroll.delta[1], Some(from.as_str())),
                    _ => return Response::Ignored,
                };
                let mut next = rows.clone();
                if let Some(position) = positions.get(&id) {
                    next.scroll_to(position.offset[1]);
                    if let Some(anchor) = &position.anchor {
                        next.restore_name(&anchor.key, anchor.offset);
                    }
                } else if let Input::Scroll(scroll) = event {
                    // Controlled rows have no local session position. A reversal
                    // in the same batch starts from the previous proposal.
                    next.scroll_to(scroll.offset[1]);
                }
                let focus = source.and_then(|path| {
                    rows.visible_keys().iter().find_map(|key| {
                        let old = id.child(key);
                        if !old.contains_path(path) {
                            return None;
                        }
                        let adjacent = next.reveal_adjacent(key, delta > 0)?;
                        old.rebase(path, &id.child(adjacent))
                    })
                });
                if let Input::ScrollTo { target, .. } = event {
                    next.scroll_to(target[1]);
                } else if focus.is_none() {
                    next.scroll_by(delta);
                }
                Response::Scroll {
                    viewport: id.clone(),
                    position: ScrollPosition {
                        offset: [0, next.scroll_offset()],
                        anchor: next.anchor_ref().map(|a| forma_model::ScrollAnchor {
                            key: a.key.to_string(),
                            offset: a.offset,
                        }),
                    },
                    focus,
                }
            }));
        }
        Ok(root)
    })
}
