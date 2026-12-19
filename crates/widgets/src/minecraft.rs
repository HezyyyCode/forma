//! Native Minecraft icons, heads and inventory slots.
use crate::{list, text};
use forma_model::{
    Align, Color, Layout, NativeAsset, Node, PlayerProfile, RichText, Role, Size, TextAlign,
    TextSpan, View,
};

/// Display an inventory sprite or a player head.
pub fn icon<'a, M: 'static>(asset: NativeAsset) -> View<'a, M> {
    View::compose(move |ctx| {
        Ok(Node::native(ctx.id.to_string(), asset)
            .state(ctx.control)
            .size(8, 8))
    })
}

/// A head with its outer skin layer.
pub fn avatar<'a, M: 'static>(profile: &PlayerProfile) -> View<'a, M> {
    icon(NativeAsset::PlayerHead {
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

/// A native item with a quantity indicator.
pub fn item_slot<'a, M: 'static>(asset: NativeAsset, count: u16) -> View<'a, M> {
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
        let mut font = label.typography();
        font.font = font.font.with_charset("0123456789");
        font.align = TextAlign::End;
        let quantity = text(RichText::from(TextSpan::new(count.to_string()).bold()))
            .typography(font)
            .size(Size::Percent(100), Size::Percent(100))
            .justify(Align::End);
        let mut node = ctx
            .node()
            .styled(ctx.theme.surface(Color::Control))
            .role(Role::Button)
            .layout(Layout::Stack)
            .size(48, 40)
            .padding(cfg.padding.unwrap_or(forma_model::Insets::all(2)))
            .align(Align::Center)
            .justify(Align::Center)
            .border(1, ctx.theme.rgba(border, 255))
            .child(ctx.child(0, icon(asset))?)
            .child(label.child(1, quantity)?);
        if let Some(r) = cfg.radius {
            node = node.rounded(r)
        }
        let body = crate::styles::interactive_part(ctx, ctx.theme.color(Color::Control), &cfg.body);
        Ok(body.apply(ctx, node))
    })
}
