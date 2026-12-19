//! Pointer input preferences and cursor presentation are independent.

use serde::{Deserialize, Serialize};

/// The visual hint requested by a control. This never grants an input binding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Cursor {
    /// Infer from the enabled bindings on the current surface.
    #[default]
    Auto,
    /// Hide the free cursor while retaining normal picking.
    Hidden,
    /// Display an explicit shape.
    Icon(CursorIcon),
}

impl From<CursorIcon> for Cursor {
    fn from(icon: CursorIcon) -> Self {
        Self::Icon(icon)
    }
}

/// Shapes available in the built-in cursor set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum CursorIcon {
    /// Ordinary pointing.
    #[default]
    Arrow,
    /// A clickable target.
    Pointer,
    /// Text selection or editing.
    Text,
    /// Precise positioning.
    Crosshair,
    /// A handle that can be picked up.
    Grab,
    /// A handle currently in use.
    Grabbing,
    /// Unconstrained movement.
    Move,
    /// Adjust width.
    ResizeHorizontal,
    /// Adjust height.
    ResizeVertical,
    /// Adjust along the top-left to bottom-right diagonal.
    ResizeNwSe,
    /// Adjust along the top-right to bottom-left diagonal.
    ResizeNeSw,
    /// The operation is unavailable.
    NotAllowed,
    /// Work is blocking interaction.
    Wait,
    /// Background work permits continued interaction.
    Progress,
}

impl CursorIcon {
    /// Resource order shared by pack generation and host adapters.
    pub const ALL: [Self; 14] = [
        Self::Arrow,
        Self::Pointer,
        Self::Text,
        Self::Crosshair,
        Self::Grab,
        Self::Grabbing,
        Self::Move,
        Self::ResizeHorizontal,
        Self::ResizeVertical,
        Self::ResizeNwSe,
        Self::ResizeNeSw,
        Self::NotAllowed,
        Self::Wait,
        Self::Progress,
    ];
}

/// Logical scale around a fixed hotspot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum CursorSize {
    /// Base size.
    #[default]
    Normal,
    /// One and a half times the base size.
    Large,
    /// Twice the base size.
    ExtraLarge,
}

impl CursorSize {
    /// Scale in logical pixels.
    pub const fn scale(self) -> f32 {
        match self {
            Self::Normal => 1.,
            Self::Large => 1.5,
            Self::ExtraLarge => 2.,
        }
    }
}

/// A contrasting fill and outline for the free cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum CursorPalette {
    /// White with a dark outline.
    #[default]
    Light,
    /// Dark with a white outline.
    Dark,
    /// Yellow with a black outline.
    HighContrast,
}

/// Global visual defaults, independent of control bindings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CursorStyle {
    /// Scale of the free cursor.
    pub size: CursorSize,
    /// Foreground and border colors.
    pub palette: CursorPalette,
}

/// Rotation sensitivity for a canvas pointer. Each axis defaults to 8 logical
/// pixels per degree. Visual prediction never changes the measured input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerSettings {
    sensitivity: [f32; 2],
}

impl Default for PointerSettings {
    fn default() -> Self {
        Self {
            sensitivity: [8.; 2],
        }
    }
}

impl PointerSettings {
    /// Horizontal and vertical logical pixels per degree.
    pub const fn sensitivity(self) -> [f32; 2] {
        self.sensitivity
    }

    /// Set independent horizontal and vertical gains in logical pixels per degree.
    ///
    /// # Errors
    ///
    /// Rejects non-finite or non-positive gains.
    pub fn with_sensitivity(mut self, x: f32, y: f32) -> Result<Self, crate::EngineError> {
        if ![x, y].into_iter().all(|v| v.is_finite() && v > 0.) {
            return Err(crate::EngineError::Field(
                "pointer sensitivity must be finite and positive".into(),
            ));
        }
        self.sensitivity = [x, y];
        Ok(self)
    }
}

#[test]
fn accessibility_preserves_scale_and_resolved_views_keep_both_hints() {
    use crate::{Accessibility, Node, Theme, ThemeLayer, View};
    let player = Accessibility {
        reduced_motion: true,
        high_contrast: true,
    };
    let theme = Theme::default()
        .with_layer(&ThemeLayer {
            cursor: Some(CursorStyle {
                size: CursorSize::Large,
                palette: CursorPalette::Dark,
            }),
            ..Default::default()
        })
        .accessible(&player);
    assert_eq!(theme.cursor.size, CursorSize::Large);
    assert_eq!(theme.cursor.palette, CursorPalette::HighContrast);
    assert!(theme.motion.reduced);
    let resolved = View::from_node(Node::<()>::new("handle"))
        .cursor(CursorIcon::Grab)
        .drag_cursor(Cursor::Hidden)
        .on_drag(|_| ())
        .resolve(&theme)
        .unwrap();
    assert_eq!(resolved.tree().cursor, Cursor::Icon(CursorIcon::Grab));
    assert_eq!(resolved.tree().drag_cursor, Cursor::Hidden);
}
