//! Collections and disclosure patterns are compositions of ordinary views.
use super::{button, column, grid};
use forma_model::{Boundary, Direction, Layout, Position, Role, Side, Size, View, ZLayer};

/// A group of semantic list items.
pub fn list<'a, M: 'static>(items: impl IntoIterator<Item = View<'a, M>> + 'a) -> View<'a, M> {
    column(items).role(Role::List).optional_focus_group()
}

/// A table of cells in row-major order using shared column tracks.
pub fn table<'a, M: 'static>(
    tracks: impl IntoIterator<Item = Size>,
    cells: impl IntoIterator<Item = View<'a, M>> + 'a,
) -> View<'a, M> {
    grid(tracks, cells).role(Role::Table).optional_focus_group()
}

/// Divide space between two independent panes.
pub fn split_pane<'a, M: 'static>(
    first: View<'a, M>,
    second: View<'a, M>,
    left_percent: u8,
) -> View<'a, M> {
    grid(
        [Size::Percent(left_percent.min(100)), Size::Fr(1)],
        [first.optional_focus_group(), second.optional_focus_group()],
    )
    .role(Role::SplitPane)
}

/// A controlled disclosure with arbitrary header and body content.
pub fn accordion<'a, M: 'static>(
    header: impl Into<View<'a, M>>,
    expanded: bool,
    content: View<'a, M>,
    change: impl Fn(bool) -> M + Send + Sync + 'static,
) -> View<'a, M> {
    let header = button(header);
    View::compose(move |ctx| {
        let expanded = ctx.control.expanded;
        let header = header.on_input(move |_| change(!expanded));
        let mut trigger = ctx.child(0, header.expanded(expanded))?;
        if ctx.capabilities.keyboard
            && let Some(activate) = trigger.action.clone()
        {
            let direction = if expanded {
                Direction::Left
            } else {
                Direction::Right
            };
            trigger = trigger.on_shortcut(direction, activate);
        }
        let mut group = ctx.node().layout(Layout::Column).child(trigger);
        if expanded {
            group.children.push(ctx.child(1, content)?);
        }
        Ok(group)
    })
    .expanded(expanded)
}

/// Nested keyed disclosures with a shared indentation step.
pub fn tree<'a, M: 'static>(branches: impl IntoIterator<Item = View<'a, M>> + 'a) -> View<'a, M> {
    list(branches)
        .role(Role::Tree)
        .style_with(|t, s| s.padding = forma_model::Insets::new(0, 0, 0, t.metrics.spaces[3]))
}

/// A focused group of selectable actions.
pub fn menu<'a, M: 'static>(items: impl IntoIterator<Item = View<'a, M>> + 'a) -> View<'a, M> {
    column(items)
        .try_modify_with(|ctx, node| {
            let style = ctx.style::<crate::styles::MenuStyle>();
            let mut node = node
                .role(Role::Menu)
                .padding(
                    style
                        .padding
                        .unwrap_or_else(|| forma_model::Insets::all(ctx.theme.metrics.spaces[1])),
                )
                .rounded(style.radius.unwrap_or(ctx.theme.decoration.radii[2]))
                .gap(style.gap.unwrap_or(ctx.theme.metrics.spaces[1]))
                .bg_rgb(ctx.theme.color(forma_model::Color::Surface));
            node.style.z_layer = Some(ZLayer::Floating);
            Ok(style.body.apply(ctx, node))
        })
        .optional_focus_group()
}

/// Anchor floating content to a resolved node identity.
pub fn popover<'a, M: 'static>(
    anchor: &forma_model::NodeId,
    side: Side,
    content: View<'a, M>,
) -> View<'a, M> {
    content
        .position(anchored(anchor.to_string(), side))
        .style(|s| s.z_layer = Some(ZLayer::Floating))
}

fn anchored(target: String, side: Side) -> Position {
    Position::Anchor {
        target,
        side,
        gap: 4,
        boundary: Boundary::Canvas,
    }
}

/// Place context actions at an application-selected point.
pub fn context_menu<'a, M: 'static>(
    point: [i16; 2],
    items: impl IntoIterator<Item = View<'a, M>> + 'a,
) -> View<'a, M> {
    menu(items).position(Position::Fixed(point[0], point[1]))
}

/// A controlled dropdown. The model provides the optional open menu.
pub fn select<'a, M: 'static>(trigger: View<'a, M>, popup: Option<View<'a, M>>) -> View<'a, M> {
    View::compose(move |ctx| {
        let expanded = popup.is_some();
        let trigger = ctx.child(0, trigger.expanded(expanded))?;
        let mut root = ctx
            .node()
            .layout(Layout::Stack)
            .role(Role::Select)
            .with_state(|s| s.expanded = expanded)
            .overflow(forma_model::Overflow::Visible);
        if let Some(popup) = popup {
            let mut popup = ctx.child(1, popup)?;
            if popup.style.position == Position::Flow {
                popup.style.position = anchored(trigger.key.clone(), Side::Bottom);
            }
            popup.style.z_layer.get_or_insert(ZLayer::Floating);
            root.children.extend([trigger, popup]);
        } else {
            root.children.push(trigger);
        }
        Ok(root)
    })
    .optional_focus_group()
}
