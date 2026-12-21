//! Common modifiers shared by all components.
use super::{Binding, Input, Response, Shortcut, View};
use crate::{
    Affine2, Align, Availability, Background, Gap, Insets, Layer, Motion, Painter, Position, Rgba,
    Role, ScrollAxis, Size, Style, Tone, Typography,
};

impl<'a, M: 'static> View<'a, M> {
    /// Follow newly appended content while the viewport is at its end.
    pub fn scroll_follow(self, follow: crate::ScrollFollow) -> Self {
        let mut view = self;
        view.follow = follow;
        view
    }
    /// Apply a named style to the resolved component.
    pub fn style(self, edit: impl FnOnce(&mut Style) + 'a) -> Self {
        self.modify(move |node| node.with_style(edit))
    }
    /// Set the outer width.
    pub fn width(mut self, v: impl Into<Size>) -> Self {
        self.width = v.into();
        self
    }
    /// Set the outer height.
    pub fn height(mut self, v: impl Into<Size>) -> Self {
        self.height = v.into();
        self
    }
    /// Set both outer dimensions.
    pub fn size(self, w: impl Into<Size>, h: impl Into<Size>) -> Self {
        self.width(w).height(h)
    }
    /// Set inner spacing.
    pub fn padding(self, v: impl Into<Insets>) -> Self {
        let v = v.into();
        self.modify(move |n| n.padding(v))
    }
    /// Inset a custom slider's selectable endpoints from its content edges.
    /// Values follow the inline direction, including right-to-left layouts.
    pub fn range_insets(self, leading: u16, trailing: u16) -> Self {
        self.modify(move |mut node| {
            node.range_track = Some(Box::new(crate::RangeTrack::Insets(leading, trailing)));
            node
        })
    }
    /// Set outer spacing.
    pub fn margin(self, v: impl Into<Insets>) -> Self {
        let v = v.into();
        self.modify(move |n| n.margin(v))
    }
    /// Set spacing between children.
    pub fn gap(self, v: impl Into<Gap>) -> Self {
        let v = v.into();
        self.modify(move |n| n.gap(v))
    }
    /// Align children along the cross axis.
    pub fn align(self, v: Align) -> Self {
        self.modify(move |n| n.align(v))
    }
    /// Align children along the main axis.
    pub fn justify(self, v: Align) -> Self {
        self.modify(move |n| n.justify(v))
    }
    /// Set flex growth.
    pub fn grow(self, v: u16) -> Self {
        self.modify(move |n| n.grow(v))
    }
    /// Set the placement policy.
    pub fn position(self, v: Position) -> Self {
        self.modify(move |n| n.position(v))
    }
    /// Place inside a stack.
    pub fn at(self, x: i16, y: i16) -> Self {
        self.position(Position::Absolute(x, y))
    }
    /// Make this a clipped scrolling viewport.
    pub fn scrollable(self, axis: ScrollAxis) -> Self {
        self.modify(move |n| n.scrollable(axis))
    }
    /// Project the background alone onto the viewport.
    pub fn background_viewport(self, fit: crate::ViewportFit) -> Self {
        self.modify(move |n| n.background_viewport(fit))
    }
    /// Set the background paint.
    pub fn background(mut self, bg: impl Into<crate::FillValue>) -> Self {
        let bg = bg.into();
        let resolve = self.resolve;
        self.resolve = Box::new(move |ctx| {
            let bg = bg.resolve(ctx.theme);
            let mut node = resolve(&super::Context {
                background_override: ctx.background_override.or(Some(&bg)),
                ..ctx.clone()
            })?;
            node.style.appearance.background = Some(bg);
            Ok(node)
        });
        self
    }
    /// Apply a local style edit with the nearest theme.
    pub fn style_with(self, edit: impl FnOnce(&crate::Theme, &mut Style) + 'a) -> Self {
        self.try_modify_with(move |ctx, node| Ok(node.with_style(|s| edit(ctx.theme, s))))
    }
    /// Set the inherited text color for this content.
    pub fn foreground(mut self, color: impl Into<crate::ColorValue>) -> Self {
        self.foreground = Some(color.into());
        self
    }
    /// Select a typography role in the current theme.
    pub fn text_style(mut self, role: crate::TextStyle) -> Self {
        self.text_setting = Some(super::TextSetting::Role(role));
        self
    }
    /// Set border thickness and color.
    pub fn border(self, width: u16, color: Rgba) -> Self {
        self.modify(move |n| n.border(width, color))
    }
    /// Set a uniform radius on all four corners.
    pub fn radius(self, v: u16) -> Self {
        self.corners(crate::Corners::uniform(v))
    }
    /// Set radii clockwise from the upper left. Input follows the sampled corners by default.
    pub fn corners(self, corners: crate::Corners) -> Self {
        self.modify(move |n| n.corners(corners))
    }
    /// Override the input outline independently of the painted corners.
    pub fn hit_shape(self, shape: crate::Shape) -> Self {
        self.modify(move |n| n.hit_shape(shape))
    }
    /// Override the font for this subtree without changing the text role.
    pub fn font(mut self, font: crate::Font) -> Self {
        self.font = Some(Box::new(font));
        self
    }
    /// Override the type style.
    pub fn typography(mut self, v: Typography) -> Self {
        self.text_setting = Some(super::TextSetting::Explicit(Box::new(v)));
        self
    }
    /// Use a stronger heading weight and size for packaged text.
    pub fn title(self) -> Self {
        self.text_style(crate::TextStyle::Title)
    }
    /// Record local drawing commands.
    pub fn draw(self, record: impl FnOnce(&mut Painter<'_>) + 'a) -> Self {
        self.modify(move |n| n.draw(record))
    }
    /// Supply an accessible name.
    pub fn label(mut self, v: impl Into<crate::Label<'a>>) -> Self {
        let v = v.into();
        let resolve = self.resolve;
        self.resolve = Box::new(move |ctx| Ok(resolve(ctx)?.named(v.plain(ctx.i18n))));
        self
    }
    /// Supply supporting text.
    pub fn description(mut self, v: impl Into<crate::Label<'a>>) -> Self {
        let v = v.into();
        let resolve = self.resolve;
        self.resolve = Box::new(move |ctx| Ok(resolve(ctx)?.description(v.plain(ctx.i18n))));
        self
    }
    /// Set a language for this subtree. The nearest scope wins.
    pub fn localized(self, locale: crate::Localizer) -> Self {
        self.localization_scope(move |_| locale)
    }
    /// Override inline direction while retaining the inherited language.
    pub fn direction(self, direction: crate::LayoutDirection) -> Self {
        self.localization_scope(move |locale| locale.with_direction(direction))
    }
    fn localization_scope(
        mut self,
        select: impl FnOnce(crate::Localizer) -> crate::Localizer + 'a,
    ) -> Self {
        let resolve = self.resolve;
        self.resolve = Box::new(move |ctx| {
            let i18n = select(ctx.i18n);
            let mut node = resolve(&super::Context {
                i18n,
                ..ctx.clone()
            })?;
            node.inherit_direction(i18n.direction());
            Ok(node)
        });
        self
    }
    /// Override the click sound inherited from this subtree's theme.
    pub fn sound(self, cue: crate::SoundCue) -> Self {
        self.modify(move |node| node.sound(cue))
    }

    /// Link a custom scrollbar thumb to a scrollable view.
    pub fn scroll_thumb(self, viewport: &super::NodeId, axes: [crate::ThumbAxis; 2]) -> Self {
        let key = viewport.to_string();
        self.modify(move |node| node.scroll_thumb(key, axes))
    }

    /// Set semantic role.
    pub fn role(self, v: Role) -> Self {
        self.modify(move |n| n.role(v))
    }
    /// Set emphasis separately from persistent selection.
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }
    /// Set semantic tone.
    pub fn tone(mut self, v: Tone) -> Self {
        self.control.tone = v;
        self
    }
    /// Pass a boolean value to style resolution and semantics.
    pub fn checked(mut self, v: bool) -> Self {
        self.control.checked = v;
        self
    }
    /// Pass disclosure state to style resolution and semantics.
    pub fn expanded(mut self, v: bool) -> Self {
        self.control.expanded = v;
        self
    }
    /// Set persistent selection.
    pub fn selected(mut self, v: bool) -> Self {
        self.control.selected = v;
        self
    }
    /// Set availability for this subtree.
    pub fn enabled(mut self, v: bool) -> Self {
        self.control.availability = Availability::from_enabled(v);
        self
    }
    /// Mark the subtree as pending.
    pub fn loading(mut self, v: bool) -> Self {
        self.loading = v;
        self
    }
    /// Request focus on entry into this page or modal.
    pub fn autofocus(self) -> Self {
        self.modify(|mut n| {
            n.focus.initial = true;
            n
        })
    }
    /// Include or exclude an action from keyboard traversal.
    pub fn focusable(self, v: bool) -> Self {
        self.modify(move |mut n| {
            n.focus.enabled = v;
            n
        })
    }
    /// Group keyboard focus only when the host offers keyboard navigation.
    pub fn optional_focus_group(mut self) -> Self {
        let base = self.resolve;
        self.resolve = Box::new(move |ctx| {
            let mut node = base(ctx)?;
            node.focus.group |= ctx.capabilities.keyboard;
            Ok(node)
        });
        self
    }
    /// Prefer navigation among descendants of this component.
    pub fn focus_group(self) -> Self {
        self.modify(|mut n| {
            n.focus.group = true;
            n
        })
    }
    /// Build a message from the [`Input`] on each primary activation.
    ///
    /// Use this for event-dependent messages or when `M` does not implement
    /// [`Clone`]. The factory can run again while the binding is active.
    pub fn on_input(self, f: impl Fn(&Input) -> M + Send + Sync + 'static) -> Self {
        self.modify(move |n| n.on_click(Binding::new(move |event| Response::Message(f(event)))))
    }
    /// Clone and send the stored message on each primary activation.
    ///
    /// Use [`Self::on_input`] to construct the message when the event arrives.
    pub fn on_press(self, msg: M) -> Self
    where
        M: Clone + Send + Sync,
    {
        self.modify(move |n| n.on_click(Binding::constant(msg)))
    }
    /// Bind a secondary activation.
    pub fn on_secondary(self, msg: M) -> Self
    where
        M: Clone + Send + Sync,
    {
        self.modify(move |n| n.on_secondary(Binding::constant(msg)))
    }
    /// Set the hover cursor without adding an action.
    pub fn cursor(self, cursor: impl Into<crate::Cursor>) -> Self {
        let cursor = cursor.into();
        self.modify(move |n| n.cursor(cursor))
    }

    /// Set the cursor while a drag is captured by this view.
    pub fn drag_cursor(self, cursor: impl Into<crate::Cursor>) -> Self {
        let cursor = cursor.into();
        self.modify(move |n| n.drag_cursor(cursor))
    }

    /// Emit every phase of a captured gesture.
    pub fn on_drag(self, f: impl Fn(crate::DragEvent) -> M + Send + Sync + 'static) -> Self {
        self.modify(move |n| {
            n.on_drag(Binding::new(move |event| match event {
                Input::Drag(d) => Response::Message(f(*d)),
                _ => Response::Ignored,
            }))
        })
    }
    /// Route a completed drag separately from ordinary activation.
    pub fn on_drag_end(self, f: impl Fn([i32; 2], [i32; 2]) -> M + Send + Sync + 'static) -> Self {
        self.modify(move |n| {
            n.on_drag(Binding::new(move |event| match event {
                Input::Drag(d) if d.phase == crate::DragPhase::End => {
                    Response::Message(f(d.start, d.position))
                }
                _ => Response::Ignored,
            }))
        })
    }
    /// Bind a shortcut on a focused control or its ancestors.
    pub fn on_shortcut(self, key: impl Into<Shortcut>, msg: M) -> Self
    where
        M: Clone + Send + Sync,
    {
        let key = key.into();
        self.modify(move |n| n.on_shortcut(key, Binding::constant(msg)))
    }
    /// Add a fallback inside the active page or modal.
    pub fn on_page_shortcut(self, key: impl Into<Shortcut>, msg: M) -> Self
    where
        M: Clone + Send + Sync,
    {
        let key = key.into();
        self.modify(move |n| n.on_page_shortcut(key, Binding::constant(msg)))
    }
    /// Preserve layout while hiding content.
    pub fn visible(self, v: bool) -> Self {
        self.modify(move |n| n.visible(v))
    }
    /// Apply opacity to the subtree.
    pub fn opacity(self, v: u8) -> Self {
        self.modify(move |n| n.opacity(v))
    }
    /// Apply a local transform.
    pub fn transform(self, v: Affine2) -> Self {
        self.modify(move |n| n.with_layer(|layer: &mut Layer| layer.transform = v))
    }
    /// Draw a continuous value in local coordinates.
    pub fn value_paint(self, paint: crate::ValuePaint, value: crate::Progress) -> Self {
        self.modify(move |n| n.value_paint(paint, value))
    }
    /// Bind a value primitive to a fixed or content-relative drawing area.
    pub fn value_target(self, target: crate::ValueTarget, value: crate::Progress) -> Self {
        self.modify(move |n| n.value_target(target, value))
    }
    /// Choose how this layer presents continuous values.
    pub fn interpolation(self, preference: crate::Interpolation) -> Self {
        self.modify(move |n| n.interpolation(preference))
    }
    /// Animate retained changes.
    pub fn transition(self, v: Motion) -> Self {
        self.modify(move |n| n.transition(v))
    }
}
impl From<Rgba> for Background {
    fn from(color: Rgba) -> Self {
        Self::Solid(color)
    }
}
impl<'a, M: 'static> View<'a, M> {
    /// Animate changes to the resolved layout bounds.
    pub fn animate_layout(self, motion: Motion) -> Self {
        self.modify(move |n| n.animate_layout(motion))
    }
    /// Match this layer across declarations by an explicit shared identity.
    pub fn shared_element(self, id: impl Into<std::sync::Arc<str>>) -> Self {
        let id = id.into();
        self.modify(move |n| n.shared_element(id))
    }
    /// Override timing for one property.
    pub fn transition_for(self, key: crate::MotionProperty, motion: Motion) -> Self {
        self.modify(move |n| n.transition_for(key, motion))
    }
    /// Crossfade keyed content using the current theme's presentation timing.
    /// Give each destination a distinct key within a stable parent.
    pub fn crossfade(mut self) -> Self {
        let resolve = self.resolve;
        self.resolve = Box::new(move |ctx| {
            let node = resolve(ctx)?;
            Ok(
                if ctx.capabilities.local_effects
                    && let Some(timing) = ctx.theme.motion_for(crate::MotionRole::Presentation)
                {
                    node.crossfade(timing)
                } else {
                    node
                },
            )
        });
        self
    }
    /// Play a clip while mounted.
    pub fn animate(self, clip: crate::Animation) -> Self {
        self.modify(move |n| n.animate(clip))
    }
    /// Play a finite clip when hiding or removing a node.
    /// The subtree stops accepting input immediately. Removal retains only a drawing snapshot.
    pub fn exit(self, clip: crate::Animation) -> Self {
        self.modify(move |n| n.exit(clip))
    }
    /// Animate a newly mounted element.
    pub fn enter(self, clip: crate::Animation) -> Self {
        self.modify(move |n| n.enter(clip))
    }
}

impl<'a, M: 'static> View<'a, M> {
    /// Set how the viewport follows wheel and keyboard input.
    pub fn scroll_behavior(self, behavior: crate::ScrollBehavior) -> Self {
        self.modify(move |node| node.scroll_behavior(behavior))
    }
}

impl<'a, M: 'static> View<'a, M> {
    /// Map a clip's terminal outcome to a program message.
    pub fn on_animation(
        self,
        f: impl Fn(crate::AnimationOutcome) -> M + Send + Sync + 'static,
    ) -> Self {
        self.modify(move |node| {
            node.on_animation(Binding::new(move |input| match input {
                Input::Animation(event) => Response::Message(f(*event)),
                _ => Response::Ignored,
            }))
        })
    }
}
