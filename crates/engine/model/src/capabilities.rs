//! Input and paint capabilities of the Java client surfaces.
use crate::{Effect, EngineError, HitBehavior, Node, Overflow, Role, ZLayer};

/// How the client reports primary activation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activation {
    /// Passive content or native form fields.
    None,
    /// Native confirmation with no coordinates.
    Confirm,
    /// A press with local coordinates.
    Pointer,
}

/// Live object rendering path selected by the presentation surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeImages {
    /// Resource-pack shader.
    Hud,
    /// Independent text display geometry.
    World,
    /// Fixed 8 by 8 text object.
    Inline8,
    /// The final destination decides.
    Deferred,
    /// No drawing surface.
    None,
}
/// A host-independent description of what a surface can present.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// Client object rendering path.
    pub native_images: NativeImages,
    /// Surface name used in validation errors.
    pub name: &'static str,
    /// Accepts primary activation and its sound cue.
    pub activation: Activation,
    /// Accepts secondary activation.
    pub secondary: bool,
    /// Routes keyboard shortcuts.
    pub keyboard: bool,
    /// Reports captured drag phases.
    pub drag: bool,
    /// Supports interactive scroll regions and linked scrollbars.
    pub scroll: bool,
    /// Can display hover content.
    pub tooltip: bool,
    /// Supports drawing effects that run on the client.
    pub local_effects: bool,
    /// Can deliver completion events from mounted clips.
    pub animation_events: bool,
}
impl Capabilities {
    /// Interactive foreground canvas with all input routes.
    pub const SCREEN: Self = Self {
        name: "screen",
        native_images: NativeImages::Hud,
        activation: Activation::Pointer,
        secondary: true,
        keyboard: true,
        drag: true,
        scroll: true,
        tooltip: true,
        local_effects: true,
        animation_events: true,
    };
    /// Native dialog with primary actions.
    pub const NATIVE_DIALOG: Self = Self {
        name: "native dialog",
        native_images: NativeImages::Inline8,
        activation: Activation::Confirm,
        secondary: false,
        keyboard: false,
        drag: false,
        scroll: false,
        tooltip: false,
        local_effects: false,
        animation_events: false,
    };
    /// A dialog with a host clock and explicit exit.
    pub const LIVE_NATIVE_DIALOG: Self = Self {
        animation_events: true,
        ..Self::NATIVE_DIALOG
    };
    /// World panel with primary and secondary actions.
    pub const WORLD_PANEL: Self = Self {
        name: "world panel",
        native_images: NativeImages::World,
        animation_events: true,
        activation: Activation::Pointer,
        scroll: true,
        tooltip: true,
        secondary: true,
        ..Self::NATIVE_DIALOG
    };
    /// Billboard or explicitly read-only panel.
    pub const READ_ONLY_WORLD_PANEL: Self = Self {
        name: "read-only world panel",
        native_images: NativeImages::World,
        ..Self::STATIC_LAYER
    };
    /// Native fields use submit and cancel, never node activations.
    pub const NATIVE_FORM: Self = Self {
        name: "native form",
        native_images: NativeImages::None,
        ..Self::STATIC_LAYER
    };

    /// Passive HUD that can draw local effects.
    pub const HUD: Self = Self {
        name: "HUD",
        native_images: NativeImages::Hud,
        activation: Activation::None,
        local_effects: true,
        ..Self::NATIVE_DIALOG
    };

    /// Passive hover content inherits local effect support from its surface.
    pub const TOOLTIP: Self = Self {
        name: "tooltip",
        ..Self::HUD
    };
    /// Fixed decoration has no input route or clock.
    pub const STATIC_LAYER: Self = Self {
        name: "static layer",
        native_images: NativeImages::Deferred,
        local_effects: false,
        ..Self::HUD
    };

    pub(crate) fn for_tooltip(self) -> Self {
        Self {
            local_effects: self.local_effects,
            native_images: self.native_images,
            ..Self::TOOLTIP
        }
    }

    /// Inspect every branch before registering assets or dispatching any actions.
    ///
    /// # Errors
    ///
    /// Identifies the first unsupported feature and the target surface.
    pub fn validate<A>(self, root: &Node<A>) -> Result<(), EngineError> {
        let mut nodes = vec![root];
        while let Some(n) = nodes.pop() {
            if let Some(spec) = &n.transition {
                for a in spec.animation.iter().chain(&spec.enter).chain(&spec.exit) {
                    a.validate()?;
                }
                if spec
                    .enter
                    .iter()
                    .chain(&spec.exit)
                    .any(|a| a.length() == std::time::Duration::MAX)
                {
                    return Err(EngineError::Field("unbounded presence animation".into()));
                }
            }
            let feature = if n.animation_action.is_some() && !self.animation_events {
                "animation events"
            } else if n.animation_action.is_some()
                && n.transition
                    .as_ref()
                    .is_none_or(|spec| spec.animation.is_none())
            {
                return Err(EngineError::Field(format!(
                    "animation event on '{}' requires a mounted clip",
                    n.key
                )));
            } else if self.activation == Activation::None && n.action.is_some() {
                "activation"
            } else if self.activation == Activation::None && n.sound.is_some() {
                "interaction sound"
            } else if !self.keyboard
                && (n.focus.group || n.focus.initial || n.focus.request.is_some())
            {
                "focus"
            } else if self.activation == Activation::None
                && (n.hit == HitBehavior::Block
                    || n.role == Role::Modal
                    || n.style.z_layer == Some(ZLayer::Modal))
            {
                "input blocking"
            } else if !self.secondary && n.secondary_action.is_some() {
                "secondary activation"
            } else if !self.keyboard && (!n.shortcuts.is_empty() || !n.page_shortcuts.is_empty()) {
                "keyboard shortcuts"
            } else if !self.drag && n.drag_action.is_some() {
                "drag"
            } else if self.activation != Activation::Pointer && n.cursor != crate::Cursor::Auto {
                "cursor"
            } else if !self.drag && n.drag_cursor != crate::Cursor::Auto {
                "drag cursor"
            } else if !self.scroll
                && (n.scroll.is_some() || matches!(n.style.overflow, Overflow::Scroll(_)))
            {
                "scroll"
            } else if !self.tooltip && n.tooltip.is_some() {
                "tooltip"
            } else if !self.local_effects
                && let Some(reason) = unsupported_paint(n)
            {
                reason
            } else {
                if let Some(tip) = &n.tooltip {
                    self.for_tooltip().validate(tip)?;
                }
                nodes.extend(&n.children);
                nodes.extend(n.variants.iter().map(|(_, child)| child));
                continue;
            };
            return Err(EngineError::Unsupported {
                feature,
                surface: self.name,
                node: n.key.clone(),
            });
        }
        Ok(())
    }
}

fn unsupported_paint<A>(node: &Node<A>) -> Option<&'static str> {
    use crate::{Background, Paint, UnsupportedPolicy, ViewportFit};
    fn check(draws: &[crate::Draw], fit: ViewportFit, effect: bool) -> Option<&'static str> {
        draws.iter().find_map(|draw| {
            let fit = draw.viewport_fit.unwrap_or(fit);
            let effect = effect || draw.effect != Effect::NONE;
            let allowed = |spec: &crate::ImageSpec| match spec.unsupported {
                UnsupportedPolicy::Hide => true,
                UnsupportedPolicy::IgnoreEffects => fit == ViewportFit::Contain,
                UnsupportedPolicy::Error => false,
            };
            match &draw.paint {
                Paint::Group(_, children) => return check(children, fit, effect),
                Paint::Image(spec) if allowed(spec) => return None,
                Paint::Text(t)
                    if !t.runs.is_empty()
                        && t.runs
                            .iter()
                            .all(|r| matches!(r,crate::TextRun::Image(i) if allowed(&i.image))) =>
                {
                    return None;
                }
                _ => {}
            }
            if fit != ViewportFit::Contain {
                Some("viewport mapping")
            } else {
                effect.then_some("local effects")
            }
        })
    }
    let appearance = &node.style.appearance;
    if appearance.background_viewport != ViewportFit::Contain
        && !matches!(&appearance.background,Some(Background::Image(spec)) if spec.unsupported==UnsupportedPolicy::Hide)
    {
        return Some("viewport mapping");
    }
    check(&node.draws, ViewportFit::Contain, false)
        .or_else(|| check(&node.foregrounds, ViewportFit::Contain, false))
}

#[test]
fn animation_events_require_a_clip_and_a_message_route() {
    let listener = Node::new("notice").on_animation(());
    assert!(Capabilities::SCREEN.validate(&listener).is_err());
    let clip = listener.animate(crate::Animation::fade_in());
    assert!(Capabilities::SCREEN.validate(&clip).is_ok());
    assert!(Capabilities::WORLD_PANEL.validate(&clip).is_ok());
    assert!(Capabilities::READ_ONLY_WORLD_PANEL.validate(&clip).is_err());
    assert!(Capabilities::HUD.validate(&clip).is_err());
    assert!(Capabilities::NATIVE_DIALOG.validate(&clip).is_err());
    assert!(Capabilities::LIVE_NATIVE_DIALOG.validate(&clip).is_ok());
    assert!(Capabilities::TOOLTIP.validate(&clip).is_err());
}

#[test]
fn cursor_declarations_require_a_surface_with_pointer_feedback() {
    let view = Node::<()>::new("swatch").cursor(crate::CursorIcon::Crosshair);
    for surface in [
        Capabilities::HUD,
        Capabilities::NATIVE_DIALOG,
        Capabilities::STATIC_LAYER,
        Capabilities::TOOLTIP,
        Capabilities::READ_ONLY_WORLD_PANEL,
        Capabilities::NATIVE_FORM,
    ] {
        assert!(matches!(
            surface.validate(&view),
            Err(EngineError::Unsupported {
                feature: "cursor",
                ..
            })
        ));
    }
    assert!(Capabilities::WORLD_PANEL.validate(&view).is_ok());
    let handle = view.drag_cursor(crate::CursorIcon::Move);
    assert!(Capabilities::WORLD_PANEL.validate(&handle).is_err());
    assert!(Capabilities::SCREEN.validate(&handle).is_ok());
}
