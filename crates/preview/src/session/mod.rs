//! A session owns the last published application and at most one staged change.

mod frame;
mod input;
mod pixels;

#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub(crate) use pixels::PixelRequest;

use crate::{PreviewApp, PreviewBundle, PreviewEntry, PreviewSurface};
use forma_assets::Atlas;
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SessionInfo<Title> {
    pub players: usize,
    pub title: Title,
    pub entries: Vec<PreviewEntry>,
}

/// Local input changes commit together with the candidate application.
enum Change {
    Feedback,
    Refresh,
    Activate(usize),
    Remount,
}

struct Pending<A> {
    app: A,
    change: Change,
}

impl<A> Pending<A> {
    fn refresh(app: A) -> Self {
        Self {
            app,
            change: Change::Refresh,
        }
    }
}

struct Capture {
    generation: u32,
    index: usize,
    drag: forma_runtime::input::DragCapture,
    start: [i32; 2],
}
struct Parked<A: PreviewApp> {
    app: A,
    frozen: Option<PreviewSurface<A::Action>>,
    pointer: Option<[i32; 2]>,
    hover: Option<String>,
}
/// Interactive preview session managing state transitions, damage tracking, and pixel output.
pub struct PreviewSession<A: PreviewApp> {
    visual_time: Duration,
    capture: Option<Capture>,
    pressed: Option<usize>,
    parked: std::collections::BTreeMap<usize, Parked<A>>,
    player: usize,
    connection: u64,
    default_app: A,
    app: A,
    pending: Option<Pending<A>>,
    failed: bool,
    bundle: Arc<PreviewBundle>,
    scene: Option<PreviewSurface<A::Action>>,
    revision: forma_runtime::Revision,
    encoder: crate::snapshot::Encoder,
    focus: Option<usize>,
    memory: forma_runtime::FocusMemory,
    pointer: Option<[i32; 2]>,
    world_hover: Option<crate::WorldHover>,
    restore_hover: Option<String>,
    world_alpha_cutoff: bool,
    carrier_grid: bool,
}

impl<A: PreviewApp + Default> PreviewSession<A> {
    /// Decode bundled resources and start with the default application.
    ///
    /// # Errors
    ///
    /// Returns the decoding error if the bundle is invalid.
    pub fn from_bundle_bytes(bytes: &[u8]) -> Result<Self, String> {
        let bundle = PreviewBundle::decode(bytes).map_err(|error| error.to_string())?;
        Ok(Self::from_bundle(bundle))
    }

    /// Start with the default application and a decoded bundle.
    pub fn from_bundle(bundle: PreviewBundle) -> Self {
        Self::with_app(A::default(), bundle)
    }

    /// Prepare preview resources from an atlas and use the default application.
    ///
    /// # Errors
    ///
    /// Reports failures while preparing the glyph index or drawing resources.
    pub fn from_atlas(atlas: &Atlas) -> Result<Self, String> {
        let bundle = PreviewBundle::from_atlas(atlas).map_err(|error| error.to_string())?;
        Ok(Self::from_bundle(bundle))
    }
}

impl<A: PreviewApp> PreviewSession<A> {
    /// Pair an application with its resources and keep an initial snapshot for reset.
    pub fn with_app(mut app: A, bundle: PreviewBundle) -> Self {
        let default_app = app.clone();
        if let Some(viewer) = app.viewer() {
            app.connect(viewer);
        }
        Self {
            visual_time: Duration::ZERO,
            capture: None,
            pressed: None,
            parked: Default::default(),
            player: 0,
            connection: 1,
            default_app,

            app,
            pending: None,
            failed: false,
            bundle: Arc::new(bundle),
            scene: None,
            revision: forma_runtime::Revision::default(),
            encoder: crate::snapshot::Encoder::default(),
            focus: None,
            memory: forma_runtime::FocusMemory::default(),
            pointer: None,
            world_hover: None,
            restore_hover: None,
            world_alpha_cutoff: true,
            carrier_grid: false,
        }
    }

    /// Active zero-based player slot.
    pub fn player(&self) -> usize {
        self.player
    }
    /// Switch a live or offline workbench to another independent connection.
    ///
    /// # Errors
    /// Rejects unknown players and outstanding staged frames.
    pub fn switch_player(&mut self, slot: usize) -> Result<(), String> {
        self.select_player(slot, false)
    }
    /// End a connection and discard its local navigation and timers. If this
    /// is the active player, move to another slot first.
    ///
    /// # Errors
    /// Rejects unknown slots, pending updates and disconnecting the only slot.
    pub fn disconnect(&mut self, slot: usize) -> Result<(), String> {
        if self.pending.is_some() || slot >= self.app.player_count() {
            return Err("invalid player disconnect".into());
        }
        if slot == self.player {
            let next = self
                .parked
                .keys()
                .next()
                .copied()
                .or_else(|| (0..self.app.player_count()).find(|&s| s != slot))
                .ok_or("no other player slot")?;
            self.switch_player(next)?;
        }
        self.parked.remove(&slot);
        Ok(())
    }

    /// Discard a player's local state and start a new connection.
    ///
    /// # Errors
    /// Rejects unknown players and outstanding staged frames.
    pub fn reconnect(&mut self, slot: usize) -> Result<(), String> {
        self.select_player(slot, true)
    }
    fn select_player(&mut self, slot: usize, reconnect: bool) -> Result<(), String> {
        if self.pending.is_some() || slot >= self.app.player_count() {
            return Err("invalid player switch".into());
        }
        if slot == self.player && !reconnect {
            return Ok(());
        }
        if reconnect {
            self.parked.remove(&slot);
        }
        let mut next = self.parked.remove(&slot).unwrap_or_else(|| {
            self.connection += 1;
            let mut app = self.default_app.clone();
            app.connect(forma_runtime::Viewer {
                player: forma_runtime::PlayerId(slot as u128 + 1),
                connection: forma_runtime::ConnectionId(self.connection),
            });
            Parked {
                app,
                frozen: None,
                pointer: None,
                hover: None,
            }
        });
        next.app.sync_shared(&self.app);
        let old = std::mem::replace(&mut self.app, next.app);
        let hover = match &self.scene {
            Some(PreviewSurface::WorldPanel(frame)) => self
                .world_hover
                .and_then(crate::WorldHover::control)
                .and_then(|id| frame.target(id))
                .map(|hit| hit.area.key.to_string()),
            _ => self.restore_hover.take(),
        };
        let frozen = self.scene.take().filter(|s| {
            matches!(s, PreviewSurface::NativeForm(_))
                || matches!(s,PreviewSurface::NativeDialog(f) if f.exit().is_none())
        });
        if slot != self.player {
            self.parked.insert(
                self.player,
                Parked {
                    app: old,
                    frozen,
                    pointer: self.pointer,
                    hover,
                },
            );
        }
        self.capture = None;
        self.pressed = None;
        self.scene = next.frozen;
        self.pointer = next.pointer;
        self.restore_hover = next.hover;
        self.world_hover = None;
        self.player = slot;
        self.focus = None;
        self.memory = Default::default();
        self.revision
            .bump_interaction()
            .map_err(|e| e.to_string())?;
        self.failed = true;
        Ok(())
    }
    /// Borrow the last accepted application, excluding staged changes.
    pub fn app(&self) -> &A {
        &self.app
    }

    /// Serialize the application title and selectable entries as JSON.
    ///
    /// # Errors
    ///
    /// Reports failure to encode the application metadata.
    pub fn info(&self) -> Result<String, String> {
        serde_json::to_string(&self.describe::<&str>()).map_err(|error| error.to_string())
    }

    // The wire encoder borrows the title. A local workbench owns it for its lifetime.
    pub(crate) fn describe<'a, Title: From<&'a str>>(&'a self) -> SessionInfo<Title> {
        SessionInfo {
            players: self.app.player_count(),
            title: self.app.title().into(),
            entries: self.app.entries(),
        }
    }

    /// Toggle the vector carrier grid for subsequent pixel requests.
    pub fn set_carrier_grid(&mut self, enabled: bool) {
        self.carrier_grid = enabled;
    }

    /// Stage a fresh mount of a sidebar entry for the next [`Self::render`].
    ///
    /// # Errors
    ///
    /// Propagates the application's error if the entry cannot be opened.
    pub fn open(&mut self, index: usize) -> Result<(), String> {
        let mut next = self.app.clone();
        next.open(index)?;
        self.pending = Some(Pending {
            app: next,
            change: Change::Remount,
        });
        Ok(())
    }

    /// Stage a clock advance in milliseconds for the next [`Self::render`].
    ///
    /// # Errors
    ///
    /// Rejects a second advance while a frame is pending.
    pub fn advance(&mut self, millis: u32) -> Result<(), String> {
        if self.pending.is_some() {
            return Err("pending frame".into());
        }
        let mut next = self.app.clone();
        let delta = Duration::from_millis(millis.into());
        self.visual_time = self.visual_time.saturating_add(delta);
        next.advance(delta);
        for player in self.parked.values_mut() {
            player.app.sync_shared(&next);
            let before = player.app.interaction_revision();
            player.app.advance_background(delta);
            if before.map(|r| r.0) != player.app.interaction_revision().map(|r| r.0) {
                player.frozen = None;
            }
            next.sync_shared(&player.app);
        }
        let feedback = self.scene.as_ref().is_some_and(|s| match s {
            PreviewSurface::Screen(frame) => frame.next_interaction_change().is_some(),
            PreviewSurface::WorldPanel(frame) => frame.next_interaction_change().is_some(),
            _ => false,
        });
        let mut pending = Pending::refresh(next);
        if feedback
            && self.app.interaction_revision().is_some()
            && self.app.interaction_revision() == pending.app.interaction_revision()
            && self.app.meta().next_update.is_none()
            && pending.app.meta().next_update.is_none()
        {
            pending.change = Change::Feedback;
        }
        self.pending = Some(pending);
        Ok(())
    }

    /// Change the local client's language without resetting the mounted state.
    ///
    /// # Errors
    /// Rejects malformed requests and changing an open native form snapshot.
    pub fn set_client_locale(&mut self, tag: &str) -> Result<(), String> {
        if tag.len() > 128 || !tag.is_ascii() {
            return Err("invalid language tag".into());
        }
        if matches!(self.scene, Some(crate::PreviewSurface::NativeForm(_))) {
            return Err("close the form before changing language".into());
        }
        let next = self
            .pending
            .get_or_insert_with(|| Pending::refresh(self.app.clone()));
        if matches!(next.change, Change::Feedback) {
            next.change = Change::Refresh;
        }
        next.app.set_client_locale(tag);
        Ok(())
    }
    /// Stage the reduced-motion preference for the next render.
    pub fn reduce_motion(&mut self, reduced: bool) {
        let next = self
            .pending
            .get_or_insert_with(|| Pending::refresh(self.app.clone()));
        if matches!(next.change, Change::Feedback) {
            next.change = Change::Refresh;
        }
        next.app.set_reduced_motion(reduced);
    }

    /// Toggle the world transparency threshold and return whether the setting changed.
    pub fn set_world_alpha_cutoff(&mut self, enabled: bool) -> bool {
        let changed = self.world_alpha_cutoff != enabled;
        self.world_alpha_cutoff = enabled;
        changed
    }

    /// Request an image by download ID from the published application.
    ///
    /// # Errors
    ///
    /// Propagates application export errors. An unavailable image returns `Ok(None)`.
    pub fn export_rgba(&self, download_id: &str) -> Result<Option<(u16, u16, Vec<u8>)>, String> {
        self.app.export_rgba(download_id)
    }

    /// Stage the original application state and invoke [`PreviewApp::on_reset`].
    pub fn reset(&mut self) {
        self.parked.clear();
        self.restore_hover = None;
        self.capture = None;
        self.pressed = None;
        self.player = 0;
        let mut next = self.default_app.clone();
        next.on_reset();
        if let Some(mut viewer) = next.viewer() {
            self.connection += 1;
            viewer.connection = forma_runtime::ConnectionId(self.connection);
            next.connect(viewer);
        }
        self.pending = Some(Pending {
            app: next,
            change: Change::Remount,
        });
    }
}
