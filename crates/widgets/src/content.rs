//! Text, registered images and custom painting.
use forma_model::{ImageSpec, Label, Node, Painter, View};

/// Render plain text or a mixture of styled runs and native assets.
pub fn text<'a, M: 'static>(value: impl Into<Label<'a>> + 'a) -> View<'a, M> {
    View::compose(move |ctx| Ok(ctx.label_node(value)))
}

/// Place a decorative layer registered during resource preparation.
pub fn static_layer<'a, M: 'static>(layer: forma_model::StaticLayerRef) -> View<'a, M> {
    View::compose(move |ctx| Ok(Node::static_layer(ctx.id.to_string(), layer).state(ctx.control)))
}

/// Display a registered image.
pub fn image<'a, M: 'static>(image: impl Into<ImageSpec>) -> View<'a, M> {
    let image = image.into();
    View::compose(move |ctx| Ok(Node::image(ctx.id.to_string(), image).state(ctx.control)))
}

/// Draw custom content with the same modifiers as built-in components.
pub fn canvas<'a, M: 'static>(draw: impl FnOnce(&mut Painter<'_>) + 'a) -> View<'a, M> {
    View::compose(move |ctx| Ok(ctx.node().draw(draw)))
}
