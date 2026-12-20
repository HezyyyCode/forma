//! Native Minecraft icons, heads and inventory slots.
use crate::list;
use forma_model::{
    Align, Color, Layout, NativeAsset, Node, PlayerProfile, RichText, Role, Size, TextAlign,
    TextSpan, View,
};

/// A head with its outer skin layer.
pub fn avatar<'a, M: 'static>(profile: &PlayerProfile) -> View<'a, M> {
    crate::image(NativeAsset::PlayerHead {
        profile: profile.clone(),
        hat: true,
    })
}

/// A grid that wraps item slots by available width.
pub fn item_grid<'a, M: 'static>(
    minimum: u16,
    items: impl IntoIterator<Item = View<'a, M>> + 'a,
) -> View<'a, M> {
    list(items)
        .style(move |s| s.layout = forma_model::Layout::AutoGrid(minimum.max(1)))
        .gap(4)
}

/// An item with a quantity indicator.
pub fn item_slot<'a, M: 'static>(
    asset: impl Into<forma_model::ImageSpec>,
    count: u16,
) -> View<'a, M> {
    slot(crate::image(asset), stack_count(count))
}
/// Compact count overlay using the inherited font.
pub fn stack_count<'a, M: 'static>(count: u16) -> View<'a, M> {
    View::compose(move |ctx| {
        let mut font = ctx.typography();
        font.font = font.font.with_charset("0123456789");
        font.align = TextAlign::End;
        Ok(ctx
            .text_node(RichText::from(
                TextSpan::new(count.to_string()).bold().color(0xffffff),
            ))
            .typography(font)
            .padding_xy(2, 0)
            .bg_rgb(ctx.theme.color(Color::Scrim)))
    })
}
/// Place any content and badge on one interactive surface.
pub fn slot<'a, M: 'static>(
    content: View<'a, M>,
    badge: impl Into<Option<View<'a, M>>>,
) -> View<'a, M> {
    let badge = badge.into();
    View::compose(move |ctx| {
        let border = if ctx.control.selected {
            Color::Accent
        } else {
            Color::Border
        };
        let cfg = ctx.style::<crate::styles::ItemSlotStyle>();
        let label = cfg
            .body
            .label_context(ctx, ctx.foreground)
            .with_default_text_style(forma_model::TextStyle::Caption);
        let [x, y] = cfg.badge_anchor.axes();
        let align = |v| match v {
            -1 => Align::Start,
            1 => Align::End,
            _ => Align::Center,
        };
        let [dx, dy] = cfg.badge_offset;
        let mut content = ctx.child(0, content)?;
        if content.style.width == Size::Auto && content.style.height == Size::Auto {
            content = content.size(cfg.content_size, cfg.content_size);
        }
        let inner = Node::stack(ctx.id.part("content").to_string())
            .size(Size::Percent(100), Size::Percent(100))
            .align(Align::Center)
            .justify(Align::Center)
            .child(content);
        let mut node = ctx
            .node()
            .styled(ctx.theme.surface(Color::Control))
            .role(Role::Button)
            .layout(Layout::Stack)
            .size(48, 40)
            .padding(cfg.padding.unwrap_or(forma_model::Insets::all(3)))
            .align(align(x))
            .justify(align(y))
            .border(1, ctx.theme.rgba(border, 255))
            .child(inner);
        if let Some(badge) = badge {
            let mut badge = label.child(1, badge)?;
            if badge.style.position == forma_model::Position::Flow {
                badge = badge.position(forma_model::Position::Relative(dx, dy));
            }
            node = node.child(badge);
        }
        if let Some(r) = cfg.radius {
            node = node.rounded(r)
        }
        let body = crate::styles::interactive_part(ctx, ctx.theme.color(Color::Control), &cfg.body);
        Ok(body.apply(ctx, node))
    })
}
