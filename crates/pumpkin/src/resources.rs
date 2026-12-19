//! Resource packs are built offline. Readiness belongs to one Java connection.
use crate::{Connection, Error, LocalPack, Package, Runtime, lock, schedule::Event, send_packet};
use forma::assets::PackHash;
use pumpkin::{
    entity::player::Player,
    plugin::{BoxFuture, EventRoHandler, events::player::PlayerResourcePackStatusEvent},
    server::Server,
};
use pumpkin_protocol::java::client::play::CAddResourcePack;
use pumpkin_util::text::{TextComponent, click::ClickEvent};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use uuid::Uuid;

forma_i18n::catalog! {
    mod messages {
        strict;
        default "en-US" => "locales/en-US.ftl",
        "zh-CN" => "locales/zh-CN.ftl",
        "ar-EG" => "locales/ar-EG.ftl",
    }
}

fn notify(player: &Player, key: forma_i18n::Key) {
    let locale = messages::CATALOG.resolve(&player.config.load().locale);
    player.send_system_message(&TextComponent::text(locale.text(key)));
}

impl Runtime {
    pub(crate) fn request_pack(&self, player: &Player, local: &LocalPack) -> Result<bool, Error> {
        if self.packs.url.is_none() && matches!(local, LocalPack::OnRequest) {
            let user = Connection::of(player)?;
            if self.packs.mark_ready(user) {
                self.broadcast(|| Event::Ready(user));
            }
            return Ok(true);
        }
        self.packs.request(player, local)
    }
}

const TIMEOUT: Duration = Duration::from_secs(60);
enum Status {
    Awaiting,
    Loading(Uuid, Instant, Weak<Player>),
    Ready(Option<Uuid>),
    Refused,
}
#[derive(Default)]
struct Connections {
    status: HashMap<Connection, Status>,
    // A completed or disconnected request can leave an early wakeup. It never
    // delays a timeout and requires no secondary collection of player IDs.
    next_expiry: Option<Instant>,
}

impl Connections {
    fn start(&mut self, user: Connection, id: Uuid, owner: Weak<Player>, now: Instant) {
        let deadline = now + TIMEOUT;
        self.next_expiry = Some(self.next_expiry.map_or(deadline, |old| old.min(deadline)));
        self.status
            .insert(user, Status::Loading(id, deadline, owner));
    }

    fn expire(&mut self, now: Instant) -> Vec<(Connection, Weak<Player>)> {
        if self.next_expiry.is_none_or(|due| due > now) {
            return Vec::new();
        }
        self.next_expiry = None;
        let mut expired = Vec::new();
        for (&user, status) in &mut self.status {
            let Status::Loading(_, deadline, owner) = status else {
                continue;
            };
            if *deadline <= now {
                expired.push((user, Weak::clone(owner)));
                *status = Status::Refused;
            } else {
                self.next_expiry =
                    Some(self.next_expiry.map_or(*deadline, |old| old.min(*deadline)));
            }
        }
        expired
    }
}

pub(crate) struct Packs {
    hash: PackHash,
    wire_hash: String,
    url: Option<Arc<str>>,
    connections: Mutex<Connections>,
}
impl Packs {
    pub fn new(p: &Package) -> Self {
        Self {
            hash: p.hash,
            wire_hash: p.hash.to_string(),
            url: p.url.clone(),
            connections: Mutex::default(),
        }
    }
    pub fn matches(&self, package: &Package) -> bool {
        self.hash == package.hash && self.url == package.url
    }
    pub fn ready(&self, user: Connection) -> bool {
        matches!(
            lock(&self.connections).status.get(&user),
            Some(Status::Ready(_))
        )
    }
    // Only offer a remote archive once on entering a visible panel's range.
    // An explicit command can retry a refused or expired download.
    pub fn world_access(&self, user: Connection) -> Option<bool> {
        match lock(&self.connections).status.get(&user) {
            Some(Status::Ready(_)) => Some(true),
            None if self.url.is_some() => Some(false),
            _ => None,
        }
    }
    pub fn offer(&self, player: &Player, user: Connection) -> Result<(), Error> {
        let mut states = lock(&self.connections);
        if let Some(url) = &self.url
            && !states.status.contains_key(&user)
        {
            self.download(&mut states, user, player, url)?;
        }
        Ok(())
    }
    fn download(
        &self,
        states: &mut Connections,
        user: Connection,
        player: &Player,
        url: &str,
    ) -> Result<(), Error> {
        let owner = crate::owner(player)?;
        let id = Uuid::new_v4();
        send_packet(
            player,
            &CAddResourcePack::new(&id, url, &self.wire_hash, false, None),
        )?;
        states.start(user, id, owner, Instant::now());
        Ok(())
    }
    pub fn remove(&self, user: Connection) {
        lock(&self.connections).status.remove(&user);
    }
    pub fn request(&self, player: &Player, local: &LocalPack) -> Result<bool, Error> {
        let user = Connection::of(player)?;
        let mut states = lock(&self.connections);
        match states.status.get(&user) {
            Some(Status::Ready(_)) => return Ok(true),
            Some(Status::Loading(..) | Status::Awaiting) => return Ok(false),
            _ => {}
        }
        if let Some(url) = &self.url {
            self.download(&mut states, user, player, url)?;
        } else {
            states.status.insert(user, Status::Awaiting);
            drop(states);
            if let LocalPack::Command(command) = local {
                let locale = messages::CATALOG.resolve(&player.config.load().locale);
                player.send_system_message(
                    &TextComponent::text(locale.plain(messages::enable(command))).click_event(
                        ClickEvent::RunCommand {
                            command: command.to_owned().into(),
                        },
                    ),
                );
            }
        }
        Ok(false)
    }
    pub fn confirm(&self, player: &Player) -> Result<bool, Error> {
        if self.url.is_some() {
            return Err(Error::InvalidInput("local confirmation is disabled"));
        }
        Ok(self.mark_ready(Connection::of(player)?))
    }
    fn mark_ready(&self, user: Connection) -> bool {
        let mut states = lock(&self.connections);
        match states.status.get(&user) {
            Some(Status::Ready(_)) => false,
            _ => matches!(
                states.status.insert(user, Status::Ready(None)),
                Some(Status::Awaiting)
            ),
        }
    }
    pub fn expire(&self, rt: &Runtime) {
        if self.url.is_none() {
            return;
        }
        let expired = lock(&self.connections).expire(Instant::now());
        for (user, owner) in expired {
            if let Some(player) = owner.upgrade() {
                notify(&player, messages::timeout());
            }
            rt.broadcast(|| Event::Failed(user));
        }
    }
}
impl EventRoHandler<PlayerResourcePackStatusEvent> for Runtime {
    fn handle<'a>(
        &'a self,
        _: &'a Arc<Server>,
        event: &'a PlayerResourcePackStatusEvent,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if !event.cancelled && matches!(event.status.as_str(), "Accepted" | "Downloaded") {
                return;
            }
            let (Ok(user), Ok(id)) = (
                Connection::of(&event.player),
                Uuid::parse_str(&event.pack_id),
            ) else {
                return;
            };
            let mut states = lock(&self.packs.connections);
            let Some(status) = states.status.get_mut(&user) else {
                return;
            };
            let ok = !event.cancelled && event.status == "DownloadSuccess";
            match status {
                Status::Loading(current, deadline, _)
                    if id == *current && Instant::now() < *deadline && ok =>
                {
                    *status = Status::Ready(Some(id));
                    drop(states);
                    self.broadcast(|| Event::Ready(user));
                }
                Status::Loading(current, _, _) | Status::Ready(Some(current))
                    if id == *current && !ok =>
                {
                    *status = Status::Refused;
                    drop(states);
                    notify(
                        &event.player,
                        if event.status == "Declined" {
                            messages::declined()
                        } else {
                            messages::failed()
                        },
                    );
                    self.broadcast(|| Event::Failed(user));
                }
                _ => {}
            }
        })
    }
}

pub(crate) fn idle_screen(player: &Player) -> Option<u8> {
    let current = player.current_screen_handler.lock().ok()?;
    std::ptr::addr_eq(
        Arc::as_ptr(&current),
        Arc::as_ptr(&player.player_screen_handler),
    )
    .then(|| {
        player
            .screen_handler_sync_id
            .load(std::sync::atomic::Ordering::Relaxed)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_current_downloads_expire_and_idle_ticks_do_not_scan() {
        let now = Instant::now();
        let mut state = Connections::default();
        let first = Connection {
            player: Uuid::nil(),
            id: 1,
        };
        let second = Connection { id: 2, ..first };
        state.start(first, Uuid::new_v4(), Weak::new(), now);
        state.status.remove(&first);
        state.start(
            second,
            Uuid::new_v4(),
            Weak::new(),
            now + Duration::from_secs(1),
        );
        assert!(state.expire(now + TIMEOUT).is_empty());
        let expired = state.expire(now + TIMEOUT + Duration::from_secs(1));
        assert_eq!(expired.len(), 1);
        assert_eq!(expired[0].0, second);
        assert!(state.next_expiry.is_none());
        assert!(state.expire(now + TIMEOUT * 2).is_empty());
        state.start(second, Uuid::new_v4(), Weak::new(), now);
        state.status.insert(second, Status::Ready(None));
        assert!(state.expire(now + TIMEOUT).is_empty());
    }

    #[test]
    fn local_confirmation_is_idempotent_and_bound_to_one_login() {
        let package = Package::shared(&"0".repeat(40))
            .unwrap()
            .local_pack(LocalPack::OnRequest);
        let packs = Packs::new(&package);
        let user = Connection {
            player: Uuid::nil(),
            id: 1,
        };
        assert_eq!(packs.world_access(user), None);
        lock(&packs.connections)
            .status
            .insert(user, Status::Awaiting);
        assert!(packs.mark_ready(user));
        assert!(!packs.mark_ready(user));
        assert!(packs.ready(user));
        assert!(!packs.ready(Connection { id: 2, ..user }));
        packs.remove(user);
        assert!(!packs.ready(user));
    }
}
