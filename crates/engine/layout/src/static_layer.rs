//! Resolve a fixed-size decoration before a pack's surfaces are sampled.
use crate::Engine;
use forma_model::{EngineError, Node, Profile, Resolved, StaticLayerRef};
use forma_scene::StaticLayer;
use std::convert::Infallible;

impl Engine<'_> {
    /// Bake a passive subtree into local drawing commands. A layer can be
    /// clipped and positioned freely, and has no independent input identity.
    ///
    /// # Errors
    ///
    /// Reports invalid dimensions, interactive or animated content, nested layers and
    /// layout failures.
    pub fn compile_layer(
        &self,
        target: &StaticLayerRef,
        root: Node<Infallible>,
    ) -> Result<StaticLayer, EngineError> {
        use forma_model::{Capabilities, ImageSource, Paint};
        target.validate()?;
        Capabilities::STATIC_LAYER.validate(&root)?;
        let dynamic = |paint: &Paint| {
            matches!(
                paint,
                Paint::StaticLayer(_)
                    | Paint::Image {
                        source: ImageSource::Animated { .. },
                        ..
                    }
            )
        };
        let mut stack = vec![&root];
        while let Some(node) = stack.pop() {
            if node.transition.is_some()
                || node.layer.is_some()
                || node.paint.as_ref().is_some_and(dynamic)
                || node
                    .draws
                    .iter()
                    .chain(&node.foregrounds)
                    .any(|draw| dynamic(&draw.paint))
            {
                return Err(EngineError::Layout(format!(
                    "static layer '{}' contains dynamic or nested content at '{}'",
                    target.name, node.key
                )));
            }
            stack.extend(&node.children);
            stack.extend(node.variants.iter().map(|(_, variant)| variant));
        }
        let scene = self.project(
            Resolved::from(root).tree(),
            Profile::new(target.width, target.height),
        )?;
        if !scene.layers.is_empty()
            || !scene.targets.is_empty()
            || !scene.preload.is_empty()
            || !scene.scroll_regions.is_empty()
        {
            return Err(EngineError::Layout(format!(
                "static layer '{}' must be passive",
                target.name
            )));
        }
        let mut items = scene.display_list;
        for item in &mut items {
            item.node = 0;
            item.local_clip = false;
        }
        Ok(StaticLayer {
            width: target.width,
            height: target.height,
            items: items.into(),
        })
    }
}
