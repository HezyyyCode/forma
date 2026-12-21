//! One plugin's public API, mount registry and connection to the shared runtime.
mod driver;
mod handles;
pub(crate) mod locale;
mod mount;
mod phase;
mod prepare;
mod service;
mod spec;
mod wheel;
pub(crate) use wheel::{Dispatch, WheelUpdate};

use crate::{
    Connection, Error, HudId, Key, Package, PageId, Runtime, State, WorldPanelId, lock,
    schedule::{Event, Inbox},
};
pub use handles::{EventContext, HudHandle, PageHandle, WorldPanelHandle};
use mount::Mount;
use phase::Phase;
use pumpkin::{entity::player::Player, plugin::Context};
pub use spec::{FormAction, Hud, NativeDialogPage, NativeFormPage, Page, ScreenPage, WorldPanel};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

/// A cloneable plugin client for mounting surfaces and coordinating resource pack delivery.
#[derive(Clone)]
pub struct Forma(Arc<Client>);

struct Entry {
    user: Option<Connection>,
    slot: Arc<Mutex<Mount>>,
}
struct Client {
    context: Weak<Context>,
    runtime: OnceLock<Arc<Runtime>>,
    package: Package,
    inbox: Arc<Inbox>,
    mounts: Mutex<HashMap<Key, Entry>>,
    pending_viewers: Mutex<std::collections::HashSet<(WorldPanelId, Connection)>>,
    frames: prepare::Frames,
    start: Instant,
    stopped: AtomicBool,
    locales: Arc<locale::Locales>,
    leave: OnceLock<Box<dyn Fn(Connection) + Send + Sync>>,
}

impl Forma {
    /// Create observable state for use with [`State::bind`].
    pub fn state<T>(&self, initial: T) -> State<T> {
        State::new(initial)
    }
    /// Install a callback to release per-connection state when a player leaves.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] if a handler is already registered.
    pub fn on_leave(
        &self,
        handler: impl Fn(Connection) + Send + Sync + 'static,
    ) -> Result<(), Error> {
        self.0
            .leave
            .set(Box::new(handler))
            .map_err(|_| Error::InvalidInput("leave handler already installed"))
    }
    /// Whether this plugin uses local ZIP delivery.
    pub fn local_pack(&self) -> bool {
        self.0.package.url.is_none()
    }
    /// Whether this Java connection is ready to display surfaces.
    pub fn ready(&self, player: &Player) -> bool {
        Connection::of(player)
            .is_ok_and(|user| self.0.runtime().is_ok_and(|rt| rt.packs.ready(user)))
    }
    /// Mark the local pack ready and report whether a request was pending.
    ///
    /// # Errors
    ///
    /// Rejects remote delivery mode, an unavailable runtime or a non-Java connection.
    pub fn confirm_local(&self, player: &Player) -> Result<bool, Error> {
        let rt = self.0.runtime()?;
        let pending = rt.packs.confirm(player)?;
        let user = Connection::of(player)?;
        rt.broadcast(|| Event::Ready(user));
        Ok(pending)
    }
    /// Request pack readiness and return `true` if the player is already ready.
    ///
    /// # Errors
    ///
    /// Reports an unavailable client, runtime or resource pack request.
    pub fn prepare(&self, player: &Player) -> Result<bool, Error> {
        self.0
            .runtime()?
            .request_pack(player, &self.0.package.local)
    }
    /// Mount a foreground page for one player, waiting for pack readiness as needed.
    ///
    /// # Errors
    ///
    /// Reports invalid content, an unavailable connection or failure to register the mount.
    pub fn open_page<A: PartialEq + Send + Sync + 'static>(
        &self,
        player: &Player,
        page: impl Into<Page<A>>,
    ) -> Result<PageHandle, Error> {
        self.present(player, page.into(), None)
    }
    fn present<A: PartialEq + Send + Sync + 'static>(
        &self,
        player: &Player,
        page: Page<A>,
        expected: Option<PageId>,
    ) -> Result<PageHandle, Error> {
        let key = Key::Page(PageId(self.0.runtime()?.next()?));
        let (surface, feed) = page
            .attach(self.0.locales.remember(player)?)?
            .prepare(key, &self.0.inbox)?;
        let mount = Mount::new(key, surface, feed, Some(player))?;
        self.0.mount(mount, expected)?;
        Ok(PageHandle::new(&self.0, key))
    }
    /// Attach a passive HUD layer to one player.
    ///
    /// # Errors
    ///
    /// Reports invalid content, an unavailable connection or failure to register the mount.
    pub fn show_hud(&self, player: &Player, hud: Hud) -> Result<HudHandle, Error> {
        let key = Key::Hud(HudId(self.0.runtime()?.next()?));
        if let Some(slot) = &hud.viewer {
            slot.set(self.0.locales.remember(player)?)
                .map_err(|_| Error::Expired)?;
        }
        let (surface, feed) = hud.prepare(key, &self.0.inbox)?;
        self.0
            .mount(Mount::new(key, surface, feed, Some(player))?, None)?;
        Ok(HudHandle::new(&self.0, key))
    }
    /// Place a panel in its configured world and return a weak handle.
    ///
    /// # Errors
    ///
    /// Reports invalid content, placement or runtime registration failures.
    pub fn place_world_panel<A: PartialEq + Send + Sync + 'static>(
        &self,
        panel: WorldPanel<A>,
    ) -> Result<WorldPanelHandle, Error> {
        let key = Key::WorldPanel(WorldPanelId(self.0.runtime()?.next()?));
        let (surface, feed) = panel.prepare(key, &self.0.inbox)?;
        self.0.mount(Mount::new(key, surface, feed, None)?, None)?;
        Ok(WorldPanelHandle::new(&self.0, key))
    }
    /// Stop this client, close all mounts and release any runtime it owns.
    ///
    /// # Errors
    ///
    /// Reports errors from closing mounts or shutting down the runtime.
    pub fn shutdown(&self) -> Result<(), Error> {
        let client = &self.0;
        if client.stopped.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        client.frames.shutdown();
        let Some(rt) = client.runtime.get() else {
            return Ok(());
        };
        let mounts = std::mem::take(&mut *lock(&client.mounts));
        let mut result = Ok(());
        for (key, Entry { slot: mount, .. }) in mounts {
            client.inbox.cancel(key);
            let close = lock(&mount).close(rt);
            result = result.and(close);
        }
        if client.package.owns_runtime() {
            let shutdown = rt.shutdown();
            result = result.and(shutdown);
        }
        result
    }
}

impl Client {
    fn runtime(&self) -> Result<&Runtime, Error> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(Error::Expired);
        }
        self.runtime
            .get()
            .filter(|rt| !rt.stopped.load(Ordering::Acquire))
            .map(Arc::as_ref)
            .ok_or(Error::Unavailable("Forma host is not connected"))
    }
    fn get(&self, key: Key) -> Result<Arc<Mutex<Mount>>, Error> {
        // A replacement retires its route before the next tick drains Removed.
        self.runtime()?.route(key)?;
        lock(&self.mounts)
            .get(&key)
            .map(|entry| Arc::clone(&entry.slot))
            .ok_or(Error::Expired)
    }
    fn mount(&self, mount: Mount, expected: Option<PageId>) -> Result<(), Error> {
        let rt = self.runtime()?;
        let key = mount.key;
        let slot = Arc::new(Mutex::new(mount));
        let mount = lock(&slot);
        {
            let mut mounts = lock(&self.mounts);
            if self.stopped.load(Ordering::Acquire) {
                return Err(Error::Expired);
            }
            mounts.insert(
                key,
                Entry {
                    user: mount.user,
                    slot: Arc::clone(&slot),
                },
            );
        }
        rt.register(key, &self.inbox);
        let submit = || {
            let ready = match mount.player.upgrade() {
                Some(player) => rt.request_pack(&player, &self.package.local)?,
                None if mount.user.is_some() => return Err(Error::Disconnected),
                None => true,
            };
            let mount = if ready {
                Mount::start(&slot, mount, self, None, expected)?
            } else {
                mount
            };
            if let (Some(user), Key::Page(id)) = (mount.user, key) {
                rt.pending(user, (!ready).then_some(id));
            }
            Ok(())
        };
        let result = submit();
        if result.is_err() {
            if let Err(error) = lock(&slot).close(rt) {
                crate::report(&self.context, "opening cleanup", &error);
            }
            rt.retire_route(key);
            self.forget(key);
        }
        result
    }
    fn for_player(&self, user: Connection) -> Vec<(Key, Arc<Mutex<Mount>>)> {
        lock(&self.mounts)
            .iter()
            .filter(|(_, entry)| entry.user == Some(user))
            .map(|(&key, entry)| (key, Arc::clone(&entry.slot)))
            .collect()
    }
    fn forget(&self, key: Key) {
        let slot = lock(&self.mounts).remove(&key);
        self.inbox.cancel(key);
        if let Some(Entry { slot, .. }) = slot {
            lock(&slot).phase = Phase::Closed;
        }
    }
    fn close(&self, key: Key) -> Result<(), Error> {
        if let Ok(slot) = self.get(key) {
            lock(&slot).close(self.runtime()?)?;
        }
        self.forget(key);
        Ok(())
    }
}
