//! Hints, notifications and status indicators.
use crate::{
    containers::{Surface, surface},
    row, text,
};
use forma_model::{Label, Role, View, Visual};

/// A compact pill with arbitrary content.
pub fn badge<'a, M: 'static>(content: impl Into<View<'a, M>>) -> View<'a, M> {
    surface(content.into(), Surface::Badge)
}

/// A passive tooltip. Combine headings, icons and paragraphs in a column.
///
/// Tooltips appear immediately so text can keep its compact glyph representation.
/// Use [`View::enter`] for an explicit entrance animation.
pub fn tooltip<'a>(content: impl Into<Visual<'a>>) -> Visual<'a> {
    surface(content.into(), Surface::Tooltip)
}

/// A non-blocking notification with composable content.
pub fn toast<'a, M: 'static>(content: impl Into<View<'a, M>>) -> View<'a, M> {
    surface(content.into(), Surface::Toast)
}

/// Display a semantic notification with arbitrary content.
pub fn alert<'a, M: 'static>(content: View<'a, M>) -> View<'a, M> {
    surface(content, Surface::Alert)
}

/// A non-interactive progress indicator.
pub fn loading<'a, M: 'static>(label: impl Into<Label<'a>> + 'a) -> View<'a, M> {
    let indicator = View::compose(|ctx| {
        let dot = ctx
            .node()
            .size(8, 8)
            .rounded(4)
            .bg_rgb(ctx.theme.color(forma_model::Color::Accent));
        if ctx.theme.motion.reduced {
            return Ok(dot);
        }
        Ok(dot.animate(
            forma_model::Animation::scale_percent(55, 100)
                .duration_ms(600)
                .easing(forma_model::Easing::EaseInOut)
                .alternate()
                .repeat_forever(),
        ))
    });
    row([indicator, text(label)])
        .style_with(|t, s| s.gap = forma_model::Gap::all(t.metrics.gap))
        .role(Role::Progress)
        .loading(true)
}
