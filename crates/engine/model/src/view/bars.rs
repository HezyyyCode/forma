//! Bind the track to the same document handler as wheel and keyboard input.
use super::*;
use crate::{Axis, Capabilities};
use std::collections::HashMap;
impl Context<'_> {
    /// Turn a custom track into a controller for a linked thumb.
    pub fn scroll_track<M>(
        &self,
        mut track: Node<Binding<M>>,
        viewport: &NodeId,
        axis: Axis,
        thumb: crate::ThumbAxis,
    ) -> Node<Binding<M>> {
        self.has_bars.set(true);
        track.scroll_mut().bar = Some(crate::ScrollTrack {
            viewport: viewport.clone(),
            axis,
            thumb,
        });
        track
    }
}
pub(super) fn link<M: 'static>(
    root: &mut Node<Binding<M>>,
    cap: Capabilities,
) -> Result<(), EngineError> {
    let mut documents = HashMap::<String, Vec<_>>::new();
    let mut stack = vec![&mut *root];
    while let Some(node) = stack.pop() {
        if matches!(node.style.overflow, crate::Overflow::Scroll(_)) {
            let slots = documents.entry(node.key.clone()).or_default();
            let scroll = node.scroll_mut();
            scroll.bar_route = slots.len();
            slots.push(scroll.action.clone());
        }
        stack.extend(&mut node.children);
        stack.extend(node.variants.iter_mut().map(|(_, n)| n));
    }
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if let Some(track) = node.scroll.as_ref().and_then(|s| s.bar.as_ref()) {
            let id = track.viewport.clone();
            let axis = track.axis.index();
            let sizing = track.thumb;
            let routes = documents
                .get(id.as_str())
                .ok_or_else(|| EngineError::Layout(format!("unknown scrollbar target {id}")))?
                .clone();
            let binding = Binding::with_viewports(move |input, positions, session| {
                let Some(&crate::ScrollMetrics {
                    extent,
                    visible: size,
                    route,
                    drag_origin,
                }) = positions.bars.get(&id)
                else {
                    return Response::Ignored;
                };
                let max = extent.maximum[axis];
                let current = extent.offset[axis];
                let page = size[axis].max(1) as u64;
                let advance = |forward| {
                    if forward {
                        current.saturating_add(page).min(max)
                    } else {
                        current.saturating_sub(page)
                    }
                };
                let value = match input {
                    Input::Shortcut(Shortcut::Home) => 0,
                    Input::Shortcut(Shortcut::End) => max,
                    Input::Shortcut(Shortcut::PageUp) => advance(false),
                    Input::Shortcut(Shortcut::PageDown) | Input::Confirm => advance(true),
                    Input::Press { .. } | Input::Drag(_) => {
                        let track = input.size().unwrap_or_default()[axis]
                            .clamp(0, i32::from(u16::MAX))
                            as u16;
                        let at = input.local().unwrap_or_default()[axis].max(0) as u64;
                        let (_, travel) = sizing.geometry(track, page, max);
                        let travel = u64::from(travel.min(track));
                        let thumb = u64::from(track) - travel;
                        if travel == 0 || max == 0 {
                            return Response::Ignored;
                        }
                        let top =
                            (u128::from(current) * u128::from(travel) / u128::from(max)) as u64;
                        if let Input::Drag(d) = input {
                            match d.phase {
                                DragPhase::Start => {
                                    return Response::ScrollCapture {
                                        viewport: id.clone(),
                                    };
                                }
                                DragPhase::Cancel => return Response::Ignored,
                                DragPhase::Move | DragPhase::End => {}
                            }
                            // Use the original grab point throughout the gesture. Deltas from
                            // the current offset would accumulate on every published frame.
                            let origin = drag_origin.unwrap_or(extent.offset)[axis].min(max);
                            let start = i128::from(d.start[axis]);
                            let pos = i128::from(d.position[axis]);
                            let initial = i128::from(origin) * i128::from(travel) / i128::from(max);
                            let target = if (initial..initial + i128::from(thumb)).contains(&start)
                            {
                                i128::from(origin)
                                    + (pos - start) * i128::from(max) / i128::from(travel)
                            } else {
                                (pos - i128::from(thumb / 2)) * i128::from(max) / i128::from(travel)
                            };
                            target.clamp(0, i128::from(max)) as u64
                        } else if at < top {
                            advance(false)
                        } else if at >= top + thumb {
                            advance(true)
                        } else {
                            return Response::Ignored;
                        }
                    }
                    _ => return Response::Ignored,
                };
                if value == current {
                    return Response::Ignored;
                }
                let mut target = extent.offset;
                target[axis] = value;
                let Some(document) = routes.get(route) else {
                    return Response::Ignored;
                };
                if let Some(doc) = document {
                    doc.dispatch_in(
                        &Input::ScrollTo {
                            source: crate::ScrollSource::Bar,
                            current: extent.offset,
                            target,
                        },
                        positions,
                        session,
                    )
                } else {
                    Response::Scroll {
                        viewport: id.clone(),
                        position: ScrollPosition::new(target),
                        focus: None,
                    }
                }
            });
            node.action = Some(binding.clone());
            if cap.drag {
                node.drag_action = Some(binding.clone());
            }
            if cap.keyboard {
                for key in [
                    Shortcut::PageUp,
                    Shortcut::PageDown,
                    Shortcut::Home,
                    Shortcut::End,
                ] {
                    node.shortcuts.insert(key, binding.clone());
                }
            }
        }
        stack.extend(&mut node.children);
        stack.extend(node.variants.iter_mut().map(|(_, n)| n));
    }
    Ok(())
}
