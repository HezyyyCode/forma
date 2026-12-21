//! Painting, typography, retained layers and animation.

use super::Node;
use crate::{
    Background, Border, Corners, EngineError, ImageFit, Layer, Paint, Painter, Rgba, Shadow, Style,
};

impl<A> Node<A> {
    /// Replace the entire `Style` on this view.
    pub fn styled(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Modify the current `Style` in place without overwriting previously set fields.
    pub fn with_style(mut self, edit: impl FnOnce(&mut Style)) -> Self {
        edit(&mut self.style);
        self
    }

    /// Fill the background behind the view’s content.
    pub fn background(mut self, background: Background) -> Self {
        self.style.appearance.background = Some(background);
        self
    }

    /// Fill the background with a solid color.
    pub fn bg(self, color: Rgba) -> Self {
        self.background(Background::Solid(color))
    }

    /// Fill the background with an opaque `0xRRGGBB` color.
    pub fn bg_rgb(self, rgb: u32) -> Self {
        self.background(Background::solid(rgb))
    }

    /// Set per-corner radii. An explicit hit shape takes precedence.
    pub fn corners(mut self, corners: Corners) -> Self {
        self.style.appearance.corners = corners;
        self
    }

    /// Set a uniform radius on all four corners.
    pub fn rounded(self, radius: u16) -> Self {
        self.corners(Corners::uniform(radius))
    }

    /// Stroke the edges, or pass zero width to remove the border.
    pub fn border(mut self, width: u16, color: Rgba) -> Self {
        self.style.appearance.border = (width > 0).then_some(Border { width, color });
        self
    }

    /// Add a shadow with an offset in logical pixels.
    pub fn shadow(mut self, offset: [i16; 2], color: Rgba) -> Self {
        self.style.appearance.shadow = Some(Shadow { offset, color });
        self
    }

    /// Replace the text styling on this view.
    pub fn typography(mut self, typography: crate::Typography) -> Self {
        self.style.typography = typography;
        self
    }

    /// Change only the font of this view’s text.
    pub fn font(mut self, font: crate::Font) -> Self {
        self.style.typography.font = font;
        self
    }

    /// Project the background alone onto the viewport.
    pub fn background_viewport(mut self, fit: crate::ViewportFit) -> Self {
        self.style.appearance.background_viewport = fit;
        self
    }
    /// Replace the primary drawing on this view.
    pub fn paint(mut self, paint: Paint) -> Self {
        self.paint = Some(paint);
        self
    }

    /// Replace the commands behind the children with a recorded display list.
    /// The same list can be used for an initial view and a later frame redraw.
    pub fn display_list(mut self, list: crate::DisplayList) -> Self {
        self.draws = list.0;
        self
    }

    /// Append drawing commands behind the children.
    pub fn draw(mut self, record: impl FnOnce(&mut Painter<'_>)) -> Self {
        Painter::record(&mut self.draws, record);
        self
    }

    /// Append fallible drawing commands behind the children.
    ///
    /// # Errors
    ///
    /// Returns any error raised by the recording callback.
    pub fn try_draw(
        mut self,
        record: impl FnOnce(&mut Painter<'_>) -> Result<(), EngineError>,
    ) -> Result<Self, EngineError> {
        Painter::record(&mut self.draws, record)?;
        Ok(self)
    }

    /// Append drawing commands in front of the children.
    pub fn foreground(mut self, record: impl FnOnce(&mut Painter<'_>)) -> Self {
        Painter::record(&mut self.foregrounds, record);
        self
    }

    /// Set how an image or vector fills its bounds. Other paints are unchanged.
    pub fn fit(mut self, fit_mode: ImageFit) -> Self {
        if let Some(Paint::Image(crate::ImageSpec { fit, .. })) = &mut self.paint {
            *fit = fit_mode;
        }
        self
    }

    /// Retain this view as an independently updatable layer.
    pub fn dynamic(mut self) -> Self {
        self.layer.get_or_insert_default();
        self
    }

    /// Replace the entire retained layer. Use [`Self::with_layer`] to preserve other properties.
    pub fn layer(mut self, layer: Layer) -> Self {
        self.layer = Some(layer);
        self
    }

    /// Edit the retained layer, creating one with default properties if necessary.
    pub fn with_layer(mut self, edit: impl FnOnce(&mut Layer)) -> Self {
        edit(self.layer.get_or_insert_default());
        self
    }

    /// Show or hide a subtree while keeping its layout space and packaged drawing resources.
    /// Hidden content cannot receive input. Omit the child to remove its layout space.
    pub fn visible(self, visible: bool) -> Self {
        self.with_layer(|layer| layer.visible = visible)
    }

    /// Set the layer opacity from transparent (0) to opaque (255).
    pub fn opacity(self, opacity: u8) -> Self {
        self.with_layer(|layer| layer.opacity = opacity)
    }

    /// Retain this view and configure how layer changes animate.
    pub fn transition(mut self, transition: crate::Motion) -> Self {
        self.motion_spec().default = Some(transition);
        self.dynamic()
    }

    /// Local commands in paint order, including nested drawing scopes.
    pub fn local_draws(&self) -> impl Iterator<Item = &crate::Draw> {
        self.draws
            .iter()
            .chain(&self.foregrounds)
            .flat_map(crate::Draw::walk)
    }
    /// Image sources owned by this node, in paint order.
    pub fn image_sources(&self) -> impl Iterator<Item = &crate::ImageSource> {
        let background = match &self.style.appearance.background {
            Some(crate::Background::Image(i)) => Some(&i.source),
            _ => None,
        };
        background.into_iter().chain(
            self.draws
                .iter()
                .map(|d| &d.paint)
                .chain(&self.paint)
                .chain(self.foregrounds.iter().map(|d| &d.paint))
                .flat_map(crate::Paint::image_sources),
        )
    }

    /// Sample all sprite sheets at elapsed time since the surface opened.
    pub fn sample_images(&mut self, elapsed: std::time::Duration) {
        if let Some(crate::Background::Image(i)) = &mut self.style.appearance.background {
            i.source.sample(elapsed);
        }
        for paint in self.paint.iter_mut().chain(
            self.draws
                .iter_mut()
                .chain(&mut self.foregrounds)
                .map(|draw| &mut draw.paint),
        ) {
            paint.sample_image(elapsed);
        }
        for child in &mut self.children {
            child.sample_images(elapsed);
        }
        for (_, variant) in &mut self.variants {
            variant.sample_images(elapsed);
        }
        // Tooltip playback starts independently when its owner becomes active.
    }
}
impl<A> Node<A> {
    fn motion_spec(&mut self) -> &mut crate::MotionSpec {
        std::sync::Arc::make_mut(self.transition.get_or_insert_with(Default::default))
    }
    /// Drive a flexible track using a fraction of its allocated width.
    pub fn relative_width(mut self, value: crate::Progress) -> Self {
        self.motion_spec().value = Some(std::sync::Arc::new(crate::ValueBinding {
            paint: None,
            progress: value,
        }));
        self.style.width = crate::Size::BasisPoints(
            (value.sample(std::time::Duration::ZERO) * 10000.).round() as u16,
        );
        self.dynamic()
    }
    /// Choose how this layer presents its continuous value.
    pub fn interpolation(mut self, preference: crate::Interpolation) -> Self {
        self.motion_spec().interpolation = preference;
        self
    }
    /// Set this layer's drawing to a continuous value primitive.
    pub fn value_paint(self, paint: crate::ValuePaint, value: crate::Progress) -> Self {
        self.value_target(crate::ValueTarget::Fixed(paint), value)
    }
    /// Bind a value primitive to a fixed or content-relative drawing area.
    pub fn value_target(mut self, target: crate::ValueTarget, value: crate::Progress) -> Self {
        self.motion_spec().value = Some(std::sync::Arc::new(crate::ValueBinding {
            paint: Some(target),
            progress: value,
        }));
        self.dynamic()
            .display_list(target.record(value.sample(std::time::Duration::ZERO)))
    }
    /// Animate changes to this layer's resolved layout bounds.
    pub fn animate_layout(mut self, motion: crate::Motion) -> Self {
        self.motion_spec().layout = Some(motion);
        self.dynamic()
    }
    /// Match this layer across declarations by an explicit shared identity.
    pub fn shared_element(mut self, id: impl Into<std::sync::Arc<str>>) -> Self {
        let spec = self.motion_spec();
        spec.shared_element = Some(id.into());
        spec.layout.get_or_insert_with(crate::Motion::new);
        self.dynamic()
    }
    /// Override timing for one property.
    pub fn transition_for(mut self, key: crate::MotionProperty, motion: crate::Motion) -> Self {
        let props = &mut self.motion_spec().properties;
        if let Some(p) = props.iter_mut().find(|p| p.0 == key) {
            p.1 = motion
        } else {
            props.push((key, motion))
        }
        self.dynamic()
    }
    /// Fade a keyed drawing in and retain only its paint during removal.
    pub fn crossfade(self, timing: crate::Motion) -> Self {
        if timing.duration_ms == 0 {
            return self;
        }
        let clip = |a: crate::Animation| a.duration_ms(timing.duration_ms).easing(timing.easing);
        self.enter(clip(crate::Animation::fade_in()))
            .exit(clip(crate::Animation::fade_out()))
    }
    /// Play a clip while mounted.
    pub fn animate(mut self, clip: crate::Animation) -> Self {
        self.motion_spec().animation = Some(std::sync::Arc::new(clip));
        self.dynamic()
    }
    /// Play a finite clip when hiding or removing a node.
    /// The subtree stops accepting input immediately. Removal retains only a drawing snapshot.
    pub fn exit(mut self, clip: crate::Animation) -> Self {
        self.motion_spec().exit = Some(std::sync::Arc::new(clip));
        self.dynamic()
    }
    /// Animate a newly mounted element.
    pub fn enter(mut self, clip: crate::Animation) -> Self {
        self.motion_spec().enter = Some(std::sync::Arc::new(clip));
        self.dynamic()
    }
}

impl<A> Node<A> {
    /// Whether any possible branch requests an animated material.
    pub fn has_effects(&self) -> bool {
        self.local_draws().any(|d| d.effect.animated())
            || self.children.iter().any(Self::has_effects)
            || self.variants.iter().any(|(_, v)| v.has_effects())
            || self.tooltip.as_deref().is_some_and(Node::has_effects)
    }
    /// Select static ink for reduced motion without changing layout or actions.
    pub fn clear_effects(&mut self) {
        for draw in self.draws.iter_mut().chain(&mut self.foregrounds) {
            draw.clear_effects();
        }
        for child in &mut self.children {
            child.clear_effects();
        }
        for (_, child) in &mut self.variants {
            child.clear_effects();
        }
        if let Some(tip) = &mut self.tooltip {
            tip.clear_effects();
        }
    }
}

impl<A> Node<A> {
    /// Select the opening frame without altering transitions or effects.
    pub fn freeze_images(&mut self) {
        if let Some(crate::Background::Image(spec)) = &mut self.style.appearance.background {
            spec.reduce_motion();
        }
        if let Some(skin) = &mut self.skin {
            std::sync::Arc::make_mut(skin).freeze_images();
        }
        for paint in self.paint.iter_mut().chain(
            self.draws
                .iter_mut()
                .chain(&mut self.foregrounds)
                .map(|draw| &mut draw.paint),
        ) {
            paint.reduce_motion();
        }
        for child in self
            .children
            .iter_mut()
            .chain(self.variants.iter_mut().map(|(_, node)| node))
        {
            child.freeze_images();
        }
        if let Some(tip) = &mut self.tooltip {
            tip.freeze_images();
        }
    }
    /// Resolve an entire tree for a viewer who requested reduced motion.
    pub fn reduce_motion(&mut self) {
        if let Some(crate::Background::Image(spec)) = &mut self.style.appearance.background {
            spec.reduce_motion();
        }
        if let Some(skin) = &mut self.skin {
            std::sync::Arc::make_mut(skin).reduce_motion();
        }
        // A message may drive application state. Keep its clock even when
        // accessibility settings suppress all intermediate visual samples.
        if let Some(spec) = &mut self.transition
            && ((self.animation_action.is_some() && spec.animation.is_some())
                || spec.value.as_ref().is_some_and(|v| v.progress.timed()))
        {
            let spec = std::sync::Arc::make_mut(spec);
            spec.reduced = true;
            spec.enter = None;
            spec.exit = None;
            spec.layout = None;
            spec.shared_element = None;
        } else {
            self.transition = None;
        }
        if let Some(scroll) = &mut self.scroll {
            scroll.behavior = Some(crate::ScrollBehavior::Immediate);
        }
        for draw in self.draws.iter_mut().chain(&mut self.foregrounds) {
            draw.clear_effects();
            draw.paint.reduce_motion();
        }
        if let Some(paint) = &mut self.paint {
            paint.reduce_motion();
        }
        for child in &mut self.children {
            child.reduce_motion();
        }
        for (_, child) in &mut self.variants {
            child.reduce_motion();
        }
        if let Some(tip) = &mut self.tooltip {
            tip.reduce_motion();
        }
    }
}
