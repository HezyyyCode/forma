//! Controlled, keyed choices with a common selection model.
use crate::{button, list};
use forma_model::{Color, HitBehavior, Layout, Node, Role, Size, View};
use std::sync::Arc;

fn choices<'a, K, M: 'static>(
    items: impl IntoIterator<Item = (K, View<'a, M>)> + 'a,
    active: K,
    change: impl Fn(K) -> M + Send + Sync + 'static,
    role: Role,
) -> impl Iterator<Item = View<'a, M>> + 'a
where
    K: std::fmt::Display + PartialEq + Clone + Send + Sync + 'static,
{
    let change = Arc::new(change);
    items.into_iter().map(move |(key, label)| {
        let change = Arc::clone(&change);
        let checked = role == Role::Radio && key == active;
        button(label)
            .checked(checked)
            .key(&key)
            .role(role)
            .selected(key == active)
            .on_input(move |_| change(key.clone()))
    })
}

// Only the accent moves between choices. The button and its hit region
// stay in the newly measured layout, including after key reordering.
fn strip<'a, M: 'static>(choices: impl Iterator<Item = View<'a, M>> + 'a) -> View<'a, M> {
    View::compose(move |ctx| {
        let mut group = ctx.node().layout(Layout::Row);
        group.children.reserve_exact(choices.size_hint().0);
        for (slot, choice) in choices.enumerate() {
            let mut child = ctx.child(slot, choice)?;
            if child.state.selected && ctx.capabilities.local_effects {
                let mut indicator = Node::new(ctx.id.part("indicator").to_string())
                    .at(0, 0)
                    .size(Size::Percent(100), 2)
                    .bg_rgb(ctx.theme.color(Color::OnAccent))
                    .hit(HitBehavior::PassThrough);
                if let Some(timing) = ctx.theme.control_motion() {
                    indicator = indicator.animate_layout(timing);
                }
                child.children.push(indicator);
            }
            group.children.push(child);
        }
        Ok(group)
    })
}

/// Keyed horizontal page choices.
pub fn tabs<'a, K, M: 'static>(
    items: impl IntoIterator<Item = (K, View<'a, M>)> + 'a,
    active: K,
    change: impl Fn(K) -> M + Send + Sync + 'static,
) -> View<'a, M>
where
    K: std::fmt::Display + PartialEq + Clone + Send + Sync + 'static,
{
    strip(choices(items, active, change, Role::Tab))
        .role(Role::TabList)
        .style_with(|t, s| s.gap = forma_model::Gap::all(t.metrics.spaces[1]))
        .optional_focus_group()
}

/// A compact single-selection strip.
pub fn segmented_control<'a, K, M: 'static>(
    items: impl IntoIterator<Item = (K, View<'a, M>)> + 'a,
    active: K,
    change: impl Fn(K) -> M + Send + Sync + 'static,
) -> View<'a, M>
where
    K: std::fmt::Display + PartialEq + Clone + Send + Sync + 'static,
{
    strip(choices(items, active, change, Role::Toggle))
        .gap(1)
        .optional_focus_group()
}

/// Single-selection options, identified by value rather than list position.
pub fn radio_group<'a, K, M: 'static>(
    items: impl IntoIterator<Item = (K, View<'a, M>)> + 'a,
    active: K,
    change: impl Fn(K) -> M + Send + Sync + 'static,
) -> View<'a, M>
where
    K: std::fmt::Display + PartialEq + Clone + Send + Sync + 'static,
{
    list(choices(items, active, change, Role::Radio))
        .role(Role::RadioGroup)
        .style_with(|t, s| s.gap = forma_model::Gap::all(t.metrics.spaces[1]))
}
