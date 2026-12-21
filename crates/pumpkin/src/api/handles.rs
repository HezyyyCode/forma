use super::{Client, Forma, Page};
use crate::{Audience, Error, Key, lock, schedule::Task, world::Point};
use forma_model::{Input, SoundCue};
use forma_render::FramePatch;
use pumpkin::entity::player::Player;
use pumpkin_data::sound::SoundCategory;
use std::{
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

/// The acting player, logical input and originating mount for one callback.
pub struct EventContext<'a> {
    pub(super) client: &'a Arc<Client>,
    pub(crate) key: Key,
    /// Player responsible for this event.
    pub player: &'a Player,
    pub(super) input: &'a Input,
    /// Time since the first frame was presented, excluding the resource download.
    pub elapsed: Duration,
}
impl EventContext<'_> {
    /// Monotonic host clock shared across mounts for Progress::at.
    pub fn motion_time(&self) -> Duration {
        self.client.start.elapsed()
    }

    pub(crate) fn with_input<'a>(&'a self, input: &'a Input) -> EventContext<'a> {
        EventContext {
            client: self.client,
            key: self.key,
            player: self.player,
            elapsed: self.elapsed,
            input,
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.client
            .runtime()
            .and_then(|rt| rt.route(self.key))
            .is_ok()
    }

    pub(crate) fn check_delay(&self, delay: Duration) -> Result<(), Error> {
        let slot = self.client.get(self.key)?;
        let start = lock(&slot).phase.started().ok_or(Error::Expired)?;
        self.elapsed
            .checked_add(delay)
            .and_then(|at| start.checked_add(at))
            .ok_or(Error::InvalidInput("deadline exceeds clock range"))?;
        Ok(())
    }

    pub(crate) fn viewport_session(
        &self,
        shared: &mut Arc<forma_runtime::Session>,
    ) -> Result<Option<Arc<forma_runtime::Session>>, Error> {
        let user = crate::Connection::of(self.player)?;
        let rt = self.client.runtime()?;
        match self.key {
            Key::WorldPanel(id) => rt.panels.session(id, user, shared),
            Key::Page(id) => rt.pages.with_frame(user, |page| {
                if page.id != id {
                    return Err(Error::Expired);
                }
                if let crate::runtime::PageState::Screen(screen) = &page.state {
                    screen.remember(Arc::make_mut(shared));
                }
                Ok(None)
            }),
            Key::Hud(_) => Ok(None),
        }
    }
    pub(crate) fn save_session(
        &self,
        previous: &Arc<forma_runtime::Session>,
        session: Arc<forma_runtime::Session>,
    ) -> Result<(), Error> {
        if Arc::ptr_eq(previous, &session) {
            return Ok(());
        }
        let Key::WorldPanel(id) = self.key else {
            return Err(Error::Expired);
        };
        let user = crate::Connection::of(self.player)?;
        self.client
            .runtime()?
            .panels
            .save(id, user, previous, session)?;
        lock(&self.client.pending_viewers).insert((id, user));
        Ok(())
    }
    pub(crate) fn request_render(&self) {
        if let Key::WorldPanel(id) = self.key
            && self
                .client
                .runtime()
                .is_ok_and(|rt| rt.panels.per_viewer(id))
        {
            return;
        }
        self.client
            .inbox
            .schedule(self.key, Task::Render, Instant::now());
    }
    /// The same logical event delivered by the preview host.
    pub fn input(&self) -> &Input {
        self.input
    }
    /// Return the local press point or current drag position, if present.
    pub fn local(&self) -> Option<[i32; 2]> {
        self.input.local()
    }
    /// Play the cue for the acting player at their current position.
    pub fn play_sound(&self, cue: &SoundCue) {
        self.player.play_custom_sound(
            &cue.id,
            SoundCategory::Master,
            &self.player.position(),
            cue.volume_f32(),
            cue.pitch_f32(),
        );
    }
    /// Close the originating surface, including all viewers of a shared panel.
    ///
    /// # Errors
    ///
    /// Reports failures while releasing the surface or its presentation.
    pub fn close(&self) -> Result<(), Error> {
        self.client.close(self.key)
    }
    /// Clone the plugin's [`Forma`] client for subsequent operations.
    pub fn ui(&self) -> Forma {
        Forma(Arc::clone(self.client))
    }
    /// Open a foreground page for the acting player.
    ///
    /// # Errors
    ///
    /// Rejects a superseded originating page or a failure to prepare or mount the replacement.
    pub fn open_page<A: PartialEq + Send + Sync + 'static>(
        &self,
        page: impl Into<Page<A>>,
    ) -> Result<(), Error> {
        let expected = match self.key {
            Key::Page(id) => Some(id),
            _ => None,
        };
        self.ui()
            .present(self.player, page.into(), expected)
            .map(drop)
    }
    /// Return a handle when the event came from a foreground page.
    pub fn page(&self) -> Option<PageHandle> {
        matches!(self.key, Key::Page(_)).then(|| PageHandle::new(self.client, self.key))
    }
}

macro_rules! handle {
    ($name:ident) => {
        /// A weak reference to a mount. Dropping the handle leaves the mount running.
        #[derive(Clone)]
        pub struct $name {
            client: Weak<Client>,
            key: Key,
        }
        impl $name {
            pub(super) fn new(client: &Arc<Client>, key: Key) -> Self {
                Self {
                    client: Arc::downgrade(client),
                    key,
                }
            }
            fn client(&self) -> Result<Arc<Client>, Error> {
                self.client.upgrade().ok_or(Error::Expired)
            }
            /// Whether the runtime still has a route for this mount.
            pub fn is_open(&self) -> bool {
                self.client.upgrade().is_some_and(|client| {
                    client.runtime().and_then(|rt| rt.route(self.key)).is_ok()
                })
            }
            /// Release the mount if it is still present. Repeated calls are harmless.
            ///
            /// # Errors
            ///
            /// Reports failures while removing the presentation from the runtime.
            pub fn close(&self) -> Result<(), Error> {
                if let Some(client) = self.client.upgrade() {
                    client.close(self.key)?;
                }
                Ok(())
            }
            /// An explicit patch lasts until the next declaration.
            ///
            /// # Errors
            ///
            /// Reports expired mounts and patches the current frame cannot apply.
            pub fn patch(&self, patch: FramePatch) -> Result<(), Error> {
                let client = self.client()?;
                let slot = client.get(self.key)?;
                lock(&slot).patch(&client, patch)
            }
        }
    };
}
handle!(PageHandle);
handle!(HudHandle);
handle!(WorldPanelHandle);
macro_rules! visibility {
    ($name:ident) => {
        impl $name {
            /// Stop displaying the mount while retaining its state.
            ///
            /// # Errors
            ///
            /// Reports an expired mount or a failed visibility change.
            pub fn hide(&self) -> Result<(), Error> {
                self.visibility(false)
            }
            /// Resume displaying a previously hidden mount.
            ///
            /// # Errors
            ///
            /// Reports an expired mount or a failed visibility change.
            pub fn show(&self) -> Result<(), Error> {
                self.visibility(true)
            }
            fn visibility(&self, shown: bool) -> Result<(), Error> {
                let client = self.client()?;
                let slot = client.get(self.key)?;
                lock(&slot).visibility(&client, shown)
            }
        }
    };
}
visibility!(HudHandle);
visibility!(WorldPanelHandle);
impl PageHandle {
    pub(crate) fn wake_at(
        &self,
        elapsed: Duration,
        callback: impl FnOnce(&EventContext<'_>) -> Result<(), Error> + Send + 'static,
    ) -> Result<(), Error> {
        let client = self.client()?;
        let slot = client.get(self.key)?;
        let mut mount = lock(&slot);
        let due = mount.phase.schedule_at(elapsed, Box::new(callback))?;
        client.inbox.schedule(self.key, Task::Wake, due);
        Ok(())
    }

    /// Replace the current page and return a handle to its successor.
    ///
    /// # Errors
    ///
    /// Rejects a stale handle, missing player or invalid replacement.
    pub fn replace<A: PartialEq + Send + Sync + 'static>(
        &self,
        page: impl Into<Page<A>>,
    ) -> Result<Self, Error> {
        let client = self.client()?;
        let slot = client.get(self.key)?;
        let player = lock(&slot).player.upgrade().ok_or(Error::Disconnected)?;
        let Key::Page(id) = self.key else {
            return Err(Error::Expired);
        };
        Forma(client).present(&player, page.into(), Some(id))
    }
}
macro_rules! timer {
    ($name:ident) => {
        impl $name {
            /// Cancel the outstanding wake callback for this mount.
            ///
            /// # Errors
            ///
            /// Returns an error if the mount or its runtime has expired.
            pub fn cancel_after(&self) -> Result<(), Error> {
                let client = self.client()?;
                let slot = client.get(self.key)?;
                let mut mount = lock(&slot);
                mount.phase.cancel();
                client.inbox.unschedule(self.key, Task::Wake);
                Ok(())
            }
            /// Schedule one domain update, replacing the previous one. The clock starts
            /// when the mount is presented. A HUD keeps its timer while a menu
            /// hides the layer. Closing the mount discards the callback.
            ///
            /// # Errors
            ///
            /// Rejects expired mounts, static dialogs and forms, or a delay outside the clock's
            /// range.
            pub fn after(
                &self,
                delay: Duration,
                wake: impl FnOnce(&EventContext<'_>) -> Result<(), Error> + Send + 'static,
            ) -> Result<(), Error> {
                let client = self.client()?;
                let slot = client.get(self.key)?;
                let mut m = lock(&slot);
                if matches!(
                    m.surface,
                    super::spec::Surface::NativeForm(_)
                        | super::spec::Surface::NativeDialog {
                            mode: forma_model::NativeDialogMode::Snapshot,
                            ..
                        }
                ) {
                    return Err(Error::Unavailable("static dialogs have no clock"));
                }
                m.phase.schedule(Instant::now(), delay, Box::new(wake))?;
                if let Some(due) = m.phase.next_wake() {
                    client.inbox.schedule(self.key, Task::Wake, due);
                }
                Ok(())
            }
        }
    };
}
timer!(PageHandle);
timer!(HudHandle);

impl WorldPanelHandle {
    fn configure(&self, change: impl FnOnce(&mut crate::world::Options)) -> Result<(), Error> {
        let Key::WorldPanel(id) = self.key else {
            return Err(Error::Expired);
        };
        let client = self.client()?;
        let slot = client.get(self.key)?;
        let _guard = lock(&slot);
        client.runtime()?.panels.configure(id, change)
    }
    /// Move the center of this panel in its world.
    ///
    /// # Errors
    ///
    /// Rejects an expired panel or invalid coordinates.
    pub fn set_position(&self, p: Point) -> Result<(), Error> {
        self.configure(|o| o.position = p)
    }
    /// Set the panel's yaw and pitch in degrees.
    ///
    /// # Errors
    ///
    /// Rejects an expired panel or invalid rotation.
    pub fn set_rotation(&self, yaw: f32, pitch: f32) -> Result<(), Error> {
        self.configure(|o| {
            o.yaw = yaw;
            o.pitch = pitch;
        })
    }
    /// Change the physical width while retaining the logical canvas size.
    ///
    /// # Errors
    ///
    /// Rejects an expired panel or invalid width.
    pub fn set_width_blocks(&self, width: f64) -> Result<(), Error> {
        self.configure(|options| options.width = width)
    }
    /// Change how the panel faces viewers.
    ///
    /// # Errors
    ///
    /// Rejects an expired panel or a facing incompatible with its input bindings.
    pub fn set_facing(&self, facing: crate::Facing) -> Result<(), Error> {
        self.configure(|options| options.facing = facing)
    }
    /// Change the viewing radius in blocks.
    ///
    /// # Errors
    ///
    /// Rejects an expired panel or invalid viewing distance.
    pub fn set_view_distance(&self, distance: f64) -> Result<(), Error> {
        self.configure(|o| o.distance = distance)
    }
    /// Change visibility and input permissions together in a single panel update.
    ///
    /// # Errors
    ///
    /// Returns an error if the panel has expired.
    pub fn set_access(&self, audience: Audience, operators: Audience) -> Result<(), Error> {
        self.configure(|options| {
            options.audience = audience;
            options.operators = operators;
        })
    }
    /// Replace the set of players allowed to see the panel.
    ///
    /// # Errors
    ///
    /// Returns an error if the panel or its runtime has expired.
    pub fn set_audience(&self, audience: Audience) -> Result<(), Error> {
        self.configure(|o| o.audience = audience)
    }
    /// Replace the set of viewers allowed to activate controls.
    ///
    /// # Errors
    ///
    /// Returns an error if the panel or its runtime has expired.
    pub fn set_operators(&self, operators: Audience) -> Result<(), Error> {
        self.configure(|o| o.operators = operators)
    }
    /// Set the maximum interaction distance in blocks.
    ///
    /// # Errors
    ///
    /// Rejects an expired panel or invalid interaction distance.
    pub fn set_interaction_distance(&self, distance: f64) -> Result<(), Error> {
        self.configure(|o| o.reach = Some(distance))
    }
}
impl WorldPanelHandle {
    fn panels(
        &self,
        f: impl FnOnce(&crate::world::Panels, crate::WorldPanelId) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let Key::WorldPanel(id) = self.key else {
            return Err(Error::Expired);
        };
        let client = self.client()?;
        f(&client.runtime()?.panels, id)
    }
    /// Current authoritative pose.
    /// # Errors
    /// Returns an error after removal.
    pub fn pose(&self) -> Result<crate::PanelPose, Error> {
        let Key::WorldPanel(id) = self.key else {
            return Err(Error::Expired);
        };
        self.client()?.runtime()?.panels.pose(id)
    }
    /// Move a read-only panel to an absolute pose.
    /// # Errors
    /// Rejects invalid poses and interactive or expired panels.
    pub fn animate_to(
        &self,
        pose: crate::PanelPose,
        motion: forma_model::Motion,
    ) -> Result<(), Error> {
        self.play_motion(crate::PanelMotion::to(pose, motion))
    }
    /// Replace the current path starting at the last published pose.
    /// # Errors
    /// Rejects invalid destinations and interactive or expired panels.
    pub fn play_motion(&self, path: crate::PanelMotion) -> Result<(), Error> {
        self.panels(|p, id| p.animate(id, path))
    }
    /// Freeze movement or continue from the frozen pose.
    /// # Errors
    /// Returns an error after removal.
    pub fn set_motion_paused(&self, paused: bool) -> Result<(), Error> {
        self.panels(|p, id| p.control_move(id, Some(paused)))
    }
    /// Stop at the last published pose.
    /// # Errors
    /// Returns an error after removal.
    pub fn cancel_motion(&self) -> Result<(), Error> {
        self.panels(|p, id| p.control_move(id, None))
    }
}
