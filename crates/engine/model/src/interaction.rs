//! Pointer input and control activation feedback.

use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// Pointer button associated with an activation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MouseButton {
    /// Main action, normally a left click.
    #[default]
    Primary,
    /// Alternate action, normally a right click.
    Secondary,
}

/// Modifier state captured when the pointer was pressed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Modifiers {
    /// Whether Shift was held.
    pub shift: bool,
}

/// Optional Minecraft sound cue triggered when a control is activated.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SoundCue {
    /// Namespaced Minecraft sound event identifier.
    pub id: Cow<'static, str>,
    /// Fixed-point volume percentage (`100` = `1.0`).
    pub volume: u16,
    /// Fixed-point pitch percentage (`100` = `1.0`).
    pub pitch: u16,
}

impl SoundCue {
    /// Standard Minecraft button sound at normal volume and pitch.
    pub const UI_BUTTON_CLICK: Self = Self {
        id: Cow::Borrowed("minecraft:ui.button.click"),
        volume: 100,
        pitch: 100,
    };

    /// Create a cue with unit volume and pitch.
    pub fn new(id: impl Into<Cow<'static, str>>) -> Self {
        Self {
            id: id.into(),
            volume: 100,
            pitch: 100,
        }
    }

    /// Return the volume multiplier as a floating-point value.
    #[must_use]
    pub const fn volume_f32(&self) -> f32 {
        self.volume as f32 / 100.0
    }

    /// Return the pitch multiplier as a floating-point value.
    #[must_use]
    pub const fn pitch_f32(&self) -> f32 {
        self.pitch as f32 / 100.0
    }

    /// Clamp the volume multiplier to 0–4 and round to hundredths.
    #[must_use]
    pub fn volume(mut self, value: f32) -> Self {
        self.volume = (value.clamp(0.0, 4.0) * 100.0).round() as u16;
        self
    }

    /// Clamp the pitch multiplier to 0.5–2 and round to hundredths.
    #[must_use]
    pub fn pitch(mut self, value: f32) -> Self {
        self.pitch = (value.clamp(0.5, 2.0) * 100.0).round() as u16;
        self
    }
}
