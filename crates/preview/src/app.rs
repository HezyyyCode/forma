use forma_assets::GlyphIndex;
use forma_model::{EngineError, FormValues, Input, MouseButton, NativeForm};
use forma_render::{
    CANVAS_HEIGHT, CANVAS_WIDTH, CanvasFrame, Damage, NativeDialogFrame, PointerHit,
    WorldPanelFrame,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// One selectable view in the workbench sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewEntry {
    /// Stable identifier for this entry.
    pub id: String,
    /// Human-readable name shown in the sidebar.
    pub title: String,
    /// Optional heading shared with related entries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Optional application route for this entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
}

/// An image the current preview can export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewDownload {
    /// Key passed to [`PreviewApp::export_rgba`].
    pub id: String,
    /// Action label shown in the workbench.
    pub label: String,
    /// Suggested filename for the downloaded image.
    pub filename: String,
}

/// A short chord for a browser preview. The player sounds it once per ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewNotes {
    /// A new value retriggers the notes even if their pitches are unchanged.
    pub id: u64,
    /// Output level as a percentage, clamped to 100 by the player.
    pub volume: u8,
    /// MIDI pitches from 0 through 127, with middle C at 60.
    pub pitches: Vec<u8>,
}

/// Status, scheduling hints and inspector data for the current view.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreviewMeta {
    /// Optional human-readable status of the current view.
    pub status: Option<String>,
    /// Suggested delay before the next clock update.
    pub next_update: Option<Duration>,
    /// Minimum interval between scroll and interaction samples. Defaults to the surface cadence.
    pub frame_interval: Option<Duration>,
    /// Whether the app is currently reducing animation.
    pub reduced_motion: bool,
    /// Name and value pairs displayed by the inspector.
    pub properties: Vec<(String, String)>,
    /// Image exports available in the current state.
    pub downloads: Vec<PreviewDownload>,
}

/// A rendered surface or a native field description ready for preview.
#[derive(Debug, Clone)]
pub enum PreviewSurface<Action> {
    /// Interactive screen with a captured pointer.
    Screen(CanvasFrame<Action>),
    /// Passive viewport layer.
    Hud(CanvasFrame<Action>),
    /// Rendered dialog with clickable hotspots.
    NativeDialog(NativeDialogFrame<Action>),
    /// World panel composed of one or more depth planes.
    WorldPanel(WorldPanelFrame<Action>),
    /// Native fields awaiting submission or cancellation.
    NativeForm(NativeForm),
}

impl<Action> PreviewSurface<Action> {
    pub(crate) fn pick_pixel(
        &self,
        left: i32,
        top: i32,
        button: MouseButton,
    ) -> Option<PointerHit<'_, Action>> {
        let x = f64::from(left) + 0.5;
        let y = f64::from(top) + 0.5;
        match self {
            Self::Screen(frame) => frame.pick_for(x, y, button),
            Self::WorldPanel(frame) => frame.pick_for(x, y, button),
            Self::Hud(_) | Self::NativeDialog(_) | Self::NativeForm(_) => None,
        }
    }

    pub(crate) fn action_for(&self, index: usize, button: MouseButton) -> Option<&Action> {
        match self {
            Self::Screen(frame) => frame.action_for(index, button),
            Self::WorldPanel(frame) => frame.action_for(index, button),
            Self::NativeDialog(frame) if button == MouseButton::Primary => frame.action(index),
            Self::Hud(_) | Self::NativeDialog(_) | Self::NativeForm(_) => None,
        }
    }

    pub(crate) fn dimensions(&self) -> Option<(u16, u16)> {
        match self {
            Self::Screen(_) | Self::Hud(_) => Some((CANVAS_WIDTH, CANVAS_HEIGHT)),
            Self::NativeDialog(frame) => Some((frame.width(), frame.height())),
            Self::WorldPanel(frame) => {
                let profile = frame.profile();
                Some((profile.width, profile.height))
            }
            Self::NativeForm(_) => None,
        }
    }
}

/// Application adapter driving `PreviewSession` across all five surface kinds.
pub trait PreviewApp: Clone + 'static {
    /// Payload attached to an interactive target and passed to [`Self::input`].
    type Action: Clone;

    /// Checkpoint render-local state before a session attempts to encode a frame.
    fn begin_frame(&self) {}
    /// Commit render-local state on success or restore the checkpoint on failure.
    /// Accepted model changes survive either outcome.
    fn end_frame(&self, _published: bool) {}

    /// Time until the next background message.
    fn next_timer(&self) -> Option<Duration> {
        None
    }
    /// Available languages for simulated Minecraft clients.
    fn catalog(&self) -> Option<&'static forma_i18n::Catalog> {
        None
    }
    /// Selected language and direction for the current surface.
    fn content_locale(&self) -> forma_i18n::Localizer {
        self.catalog()
            .map_or_else(Default::default, forma_i18n::Catalog::default_locale)
    }
    /// Simulated client language before an application override.
    fn client_locale(&self) -> forma_i18n::Localizer {
        self.content_locale()
    }
    /// Change the simulated client setting without reconnecting the player.
    fn set_client_locale(&mut self, _tag: &str) {}
    /// Number of simulated players available in the workbench.
    fn player_count(&self) -> usize {
        1
    }
    /// Identity of this presentation.
    fn viewer(&self) -> Option<forma_runtime::Viewer> {
        None
    }
    /// Initialize a fresh login.
    fn connect(&mut self, _viewer: forma_runtime::Viewer) {}
    /// Adopt shared model and panel changes while keeping local interaction state.
    fn sync_shared(&mut self, _other: &Self) {}
    /// Borrow the application title shown by the workbench.
    fn title(&self) -> &str;
    /// List the selectable views in stable index order.
    fn entries(&self) -> Vec<PreviewEntry>;
    /// Return the index of the selected view in [`Self::entries`].
    fn active_entry(&self) -> usize;
    /// Hosts can preserve accepted input across purely visual frames.
    fn interaction_revision(&self) -> Option<(forma_runtime::MountId, u64)> {
        None
    }
    /// Local mount state, when the application uses the shared program runtime.
    fn session(&self) -> Option<&forma_runtime::Session> {
        None
    }
    /// Update local offsets and focus without copying the application model.
    fn session_mut(&mut self) -> Option<&mut forma_runtime::Session> {
        None
    }
    /// Dismiss a live native dialog without firing its exit button handler.
    ///
    /// # Errors
    ///
    /// Applications presenting live native dialogs must implement dismissal.
    fn exit_native_dialog(&mut self) -> Result<(), String> {
        Err("native dialog dismissal is unavailable".into())
    }
    /// Select the entry at the given zero-based index.
    ///
    /// # Errors
    ///
    /// Return an error if the entry is unavailable or cannot be initialized.
    fn open(&mut self, index: usize) -> Result<(), String>;

    /// Draw this state and report damage relative to the optional previous app and surface.
    ///
    /// # Errors
    ///
    /// Return an [`EngineError`] when layout, resource lookup or rendering fails.
    fn render(
        &self,
        previous: Option<(&Self, &PreviewSurface<Self::Action>)>,
        index: &GlyphIndex,
    ) -> Result<(PreviewSurface<Self::Action>, Damage), EngineError>;

    /// Handle an action and the logical input that triggered it.
    ///
    /// Use [`Input::local`] when only the activation point matters.
    ///
    /// # Errors
    ///
    /// Return an error to discard the staged update and keep the current frame.
    fn input(&mut self, action: Self::Action, input: Input) -> Result<(), String>;

    /// Receive submitted values or `None` on cancellation. The default does nothing.
    ///
    /// # Errors
    ///
    /// Return an error to reject the staged form update.
    fn submit_form(&mut self, _values: Option<FormValues>) -> Result<(), String> {
        Ok(())
    }

    /// Advance the simulation by a duration. The default keeps time fixed.
    fn advance(&mut self, _delta: Duration) {}

    /// Advance a background player's local timers without repeating shared work.
    fn advance_background(&mut self, delta: Duration) {
        self.advance(delta);
    }

    /// Apply the user's animation preference. The default ignores changes.
    fn set_reduced_motion(&mut self, _reduced: bool) {}

    /// Return time used for local effects, defaulting to zero.
    fn elapsed(&self) -> Duration {
        Duration::ZERO
    }

    /// Optional audible feedback. Return the same ID on redraws between notes
    /// and `None` to silence the preview. Start only in response to user input.
    fn notes(&self) -> Option<PreviewNotes> {
        None
    }

    /// Describe the current view for the inspector. The default supplies no extra data.
    fn meta(&self) -> PreviewMeta {
        PreviewMeta::default()
    }

    /// Return width, height and RGBA bytes, or `None` for an unavailable download.
    ///
    /// # Errors
    ///
    /// Return an error if generating the requested image fails.
    fn export_rgba(&self, _download_id: &str) -> Result<Option<(u16, u16, Vec<u8>)>, String> {
        Ok(None)
    }

    /// Describe a binding for the inspector, or return `None` to omit details.
    fn debug_action(&self, _action: &Self::Action) -> Option<serde_json::Value> {
        None
    }

    /// Invoked when the session resets to its initial state; override to clear shared interior state.
    fn on_reset(&mut self) {}
}
