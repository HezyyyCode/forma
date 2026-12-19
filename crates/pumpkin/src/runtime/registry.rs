use super::ActivePage;
use crate::{Connection, Error, PageId, lock};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, RwLock},
};

pub(super) enum SlotState<Action> {
    Opening,
    Active(ActivePage<Action>),
    Closing(ActivePage<Action>),
    Retired,
}

type Slot<Action> = Arc<Mutex<SlotState<Action>>>;
type Connections<Action> = HashMap<Connection, Slot<Action>>;

pub(crate) struct Registry<Action>(RwLock<Option<Connections<Action>>>);

impl<Action> Registry<Action> {
    pub(crate) fn new() -> Self {
        Self(RwLock::new(Some(HashMap::new())))
    }

    fn get(&self, user: Connection) -> Result<Slot<Action>, Error> {
        self.0
            .read()
            .map_err(|_| Error::Poisoned("page registry"))?
            .as_ref()
            .and_then(|entries| entries.get(&user))
            .cloned()
            .ok_or(Error::Expired)
    }

    fn reserve(&self, user: Connection) -> Result<Slot<Action>, Error> {
        let mut guard = self
            .0
            .write()
            .map_err(|_| Error::Poisoned("page registry"))?;
        let entries = guard.as_mut().ok_or(Error::Expired)?;
        Ok(Arc::clone(entries.entry(user).or_insert_with(|| {
            Arc::new(Mutex::new(SlotState::Opening))
        })))
    }

    pub(crate) fn with_frame<Output>(
        &self,
        user: Connection,
        operation: impl FnOnce(&mut ActivePage<Action>) -> Result<Output, Error>,
    ) -> Result<Output, Error> {
        let slot = self.get(user)?;
        let mut state = lock(&slot);
        let SlotState::Active(frame) = &mut *state else {
            return Err(Error::Expired);
        };
        operation(frame)
    }

    pub(super) fn present(
        &self,
        user: Connection,
        expected: Option<PageId>,
        operation: impl FnOnce(&mut SlotState<Action>, Option<PageId>) -> Result<PageId, Error>,
    ) -> Result<PageId, Error> {
        let slot = match expected {
            Some(_) => self.get(user)?,
            None => self.reserve(user)?,
        };
        let mut state = lock(&slot);
        let previous = match &*state {
            SlotState::Opening if expected.is_none() => None,
            SlotState::Active(frame) if expected.is_none_or(|id| id == frame.id) => Some(frame.id),
            _ => return Err(Error::Expired),
        };
        let result = operation(&mut state, previous);
        if matches!(*state, SlotState::Opening) {
            *state = SlotState::Retired;
            self.unlink(user, &slot);
        }
        result
    }

    pub(super) fn retire(
        &self,
        user: Connection,
        select: impl Fn(&ActivePage<Action>) -> bool,
        cleanup: impl FnOnce(&mut ActivePage<Action>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let slot = self.get(user)?;
        let mut state = lock(&slot);
        match &*state {
            SlotState::Active(frame) | SlotState::Closing(frame) if select(frame) => {}
            _ => return Err(Error::Expired),
        }
        let (SlotState::Active(mut frame) | SlotState::Closing(mut frame)) =
            std::mem::replace(&mut *state, SlotState::Retired)
        else {
            return Err(Error::Expired);
        };
        let result = cleanup(&mut frame);
        if !matches!(result, Ok(()) | Err(Error::Disconnected)) {
            *state = SlotState::Closing(frame);
            return result;
        }
        drop(state);
        self.unlink(user, &slot);
        result
    }

    pub(crate) fn remove(&self, user: Connection) -> Result<(), Error> {
        let slot = self.get(user)?;
        *lock(&slot) = SlotState::Retired;
        self.unlink(user, &slot);
        Ok(())
    }

    fn unlink(&self, user: Connection, slot: &Slot<Action>) {
        if let Some(entries) = self
            .0
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
            && entries
                .get(&user)
                .is_some_and(|current| Arc::ptr_eq(current, slot))
        {
            entries.remove(&user);
        }
    }
    pub(crate) fn shutdown(
        &self,
        mut cleanup: impl FnMut(&mut ActivePage<Action>) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        let entries = self
            .0
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let Some(entries) = entries else {
            return Ok(false);
        };
        let mut result = Ok(true);
        for slot in entries.into_values() {
            let state = std::mem::replace(&mut *lock(&slot), SlotState::Retired);
            if let SlotState::Active(mut frame) | SlotState::Closing(mut frame) = state
                && let Err(error) = cleanup(&mut frame)
                && result.is_ok()
            {
                result = Err(error);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        FormDialog,
        runtime::{LiveNativeDialog, PageState},
    };
    use std::sync::Weak;
    use std::{sync::mpsc, thread, time::Duration};

    fn send_error() -> Error {
        Error::PacketEncoding(pumpkin_protocol::ser::WritingError::Message(
            "failed to encode packet".into(),
        ))
    }

    #[test]
    fn dialog_only_commits_enqueued_revisions() {
        use crate::{Revision, prelude::*};
        use forma::drawing::*;
        use forma_render::{Atlas, Engine, NativeDialogFrame, NativeDialogSpec};
        let page = |color, action| {
            let view = Node::new("exit").bg_rgb(color).on_click(action);
            std::sync::Arc::new(
                NativeDialogFrame::compile(
                    &Engine::default(),
                    &mut Atlas::default(),
                    NativeDialogSpec::new(
                        forma_model::NativeDialogMode::Live {
                            exit: forma_model::NodeId::from_path("exit"),
                        },
                        view,
                    ),
                )
                .unwrap(),
            )
        };
        let mut dialog = LiveNativeDialog::new(page(1, 1_u8), Weak::new());
        assert!(matches!(
            dialog.commit(page(2, 1), false, |_, _| Err(send_error())),
            Err(Error::PacketEncoding(_))
        ));
        assert_eq!(dialog.revision, Revision::default());
        assert_eq!(
            dialog.commit(page(2, 1), false, |_, _| Ok(())).unwrap(),
            Revision {
                interaction: 0,
                visual: 1
            }
        );
        assert_eq!(
            dialog
                .commit(page(2, 1), false, |_, _| panic!("unchanged frame"))
                .unwrap()
                .visual,
            1
        );
        assert_eq!(
            dialog.commit(page(2, 2), false, |_, _| Ok(())).unwrap(),
            Revision {
                interaction: 1,
                visual: 2
            }
        );
    }

    fn user(id: u64) -> Connection {
        Connection {
            player: uuid::Uuid::nil(),
            id,
        }
    }

    fn open(registry: &Registry<u8>, user: Connection, id: PageId) -> Result<PageId, Error> {
        registry.present(user, None, |state, _| {
            *state = SlotState::Active(ActivePage {
                id,
                state: PageState::NativeForm(FormDialog::new(
                    forma_model::NativeForm::new("title").text("value", "label", "", 24),
                    1,
                    0,
                )?),
            });
            Ok(id)
        })
    }

    #[test]
    fn failed_close_blocks_updates_but_allows_retry_and_shutdown_drains_every_slot() {
        let registry = Registry::<u8>::new();
        let player = user(1);
        let id = open(&registry, player, PageId(7)).unwrap();
        let select = |frame: &ActivePage<u8>| frame.id == id;
        assert!(matches!(
            registry.retire(player, select, |_| Err(send_error())),
            Err(Error::PacketEncoding(_))
        ));
        assert!(matches!(
            registry.with_frame(player, |_| Ok(())),
            Err(Error::Expired)
        ));
        assert!(matches!(
            open(&registry, player, PageId(8)),
            Err(Error::Expired)
        ));
        registry.retire(player, select, |_| Ok(())).unwrap();
        open(&registry, player, PageId(9)).unwrap();
        open(&registry, user(2), PageId(10)).unwrap();
        let mut calls = 0;
        let result = registry.shutdown(|_| {
            calls += 1;
            Err(send_error())
        });
        assert!(matches!(result, Err(Error::PacketEncoding(_))));
        assert_eq!(calls, 2);
        assert!(!registry.shutdown(ActivePage::shutdown).unwrap());
    }

    #[test]
    fn registry_commits_only_successful_opens_and_shutdown_is_terminal() {
        let registry = Registry::<u8>::new();
        let player = user(42);
        let fail = |expected| registry.present(player, expected, |_, _| Err(send_error()));
        assert!(matches!(fail(None), Err(Error::PacketEncoding(_))));
        assert!(registry.get(player).is_err());
        let id = open(&registry, player, PageId(3)).unwrap();
        assert!(matches!(fail(Some(PageId(2))), Err(Error::Expired)));
        assert!(matches!(fail(Some(id)), Err(Error::PacketEncoding(_))));
        assert_eq!(
            registry.with_frame(player, |frame| Ok(frame.id)).unwrap(),
            id
        );
        let old = registry.get(player).unwrap();
        registry.remove(player).unwrap();
        assert!(matches!(*lock(&old), SlotState::Retired));
        open(&registry, player, PageId(4)).unwrap();
        registry.unlink(player, &old);
        let current = registry.get(player).unwrap();
        assert!(registry.shutdown(ActivePage::shutdown).unwrap());
        assert!(matches!(*lock(&current), SlotState::Retired));
        assert!(!registry.shutdown(ActivePage::shutdown).unwrap());
        assert!(matches!(
            open(&registry, player, PageId(5)),
            Err(Error::Expired)
        ));
    }

    #[test]
    fn a_blocked_open_does_not_serialize_other_connections() {
        let registry = Registry::<u8>::new();
        let (started, waiting) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let (done, result) = mpsc::channel();
        thread::scope(|scope| {
            let shared = &registry;
            scope.spawn(move || {
                let _ = shared.present(user(1), None, |_, _| {
                    started.send(()).unwrap();
                    resume.recv().unwrap();
                    Err(Error::Expired)
                });
            });
            waiting.recv().unwrap();
            scope.spawn(move || {
                let player = user(2);
                open(shared, player, PageId(1)).unwrap();
                shared
                    .with_frame(player, |frame| {
                        frame.id = PageId(2);
                        Ok(())
                    })
                    .unwrap();
                shared
                    .retire(player, |frame| frame.id == PageId(2), |_| Ok(()))
                    .unwrap();
                done.send(()).unwrap();
            });
            let progress = result.recv_timeout(Duration::from_secs(3));
            release.send(()).unwrap();
            progress.unwrap();
        });
    }
}
