//! A custom host can stage messages using only public runtime APIs.
use forma_model::{EngineError, Node, View};
use forma_runtime::{
    Command, ConnectionId, Effects, MountId, PlayerId, Program, SessionId, UpdateContext,
    UpdateSource, Viewer,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

fn event(connection: u64, mount: u64) -> UpdateContext {
    UpdateContext::Mounted {
        viewer: Viewer {
            player: PlayerId(1),
            connection: ConnectionId(connection),
        },
        surface: "lobby".into(),
        session: SessionId(3),
        mount: MountId(mount),
        source: UpdateSource::Input,
    }
}

#[test]
fn identity_changes_on_reopen_and_reconnect_even_when_restoring_one_session() {
    let original = event(1, 1).window().unwrap();
    assert_eq!(original, event(1, 1).window().unwrap());
    assert_ne!(original, event(1, 2).window().unwrap());
    assert_ne!(original, event(2, 1).window().unwrap());
    assert!(UpdateContext::Direct.window().is_none());
}

struct Counted {
    copies: Arc<AtomicUsize>,
    total: u32,
}

impl Clone for Counted {
    fn clone(&self) -> Self {
        self.copies.fetch_add(1, Ordering::Relaxed);
        Self {
            copies: Arc::clone(&self.copies),
            total: self.total,
        }
    }
}

#[test]
fn read_only_commands_keep_the_snapshot_and_writes_detach_once() {
    #[derive(Clone)]
    enum Msg {
        Inspect,
        Add,
        Invalid,
    }
    let app: Program<Counted, Msg, u32> = Program::with_model(
        || Counted {
            copies: Arc::default(),
            total: 5,
        },
        |model, msg, _| {
            match msg {
                Msg::Inspect => {}
                Msg::Add => {
                    model.write().total += 1;
                    model.write().total += 2;
                }
                Msg::Invalid => {
                    model.write().total = 100;
                    return Effects::from(Command::External(100))
                        .then(Command::Back)
                        .then(Command::ClosePage);
                }
            }
            Effects::from(Command::External(model.read().total))
        },
    )
    .screen("lobby", |_| View::from_node(Node::new("panel")));

    let mut current = app.store();
    let read = current.stage(&app, Msg::Inspect, event(1, 1)).unwrap();
    assert!(read.store.is_none());
    assert!(matches!(
        read.effects.into_iter().next(),
        Some(Command::External(5))
    ));
    assert_eq!(current.model().copies.load(Ordering::Relaxed), 0);

    let write = current.stage(&app, Msg::Add, event(1, 1)).unwrap();
    let next = write.store.unwrap();
    assert_eq!(next.model().total, 8);
    assert_eq!(next.revision(), 1);
    assert_eq!(current.model().copies.load(Ordering::Relaxed), 1);
    assert!(matches!(
        write.effects.into_iter().next(),
        Some(Command::External(8))
    ));

    assert!(matches!(
        current.stage(&app, Msg::Invalid, event(1, 1)),
        Err(EngineError::InvalidState(_))
    ));
    assert_eq!((current.model().total, current.revision()), (5, 0));
    let _ = current.update(&app, Msg::Inspect);
    assert_eq!(current.revision(), 0);
    let _ = current.update(&app, Msg::Add);
    assert_eq!((current.model().total, current.revision()), (8, 1));
    assert_eq!(current.model().copies.load(Ordering::Relaxed), 2);
}

#[test]
fn ordinary_reducers_always_write_and_direct_stores_support_non_clone_models() {
    let app = Program::<u32, ()>::new(|| 0, |_, ()| Command::Back)
        .screen("lobby", |_| View::from_node(Node::new("panel")));
    let store = app.store();
    assert!(store.stage(&app, (), UpdateContext::Direct).is_err());
    let next = store.stage(&app, (), event(1, 1)).unwrap().store.unwrap();
    assert_eq!(next.revision(), 1);

    struct Local(u32);
    let local = Program::<Local, ()>::with_context(|| Local(0), |s, (), _| s.0 += 1);
    let mut store = local.store();
    let _ = store.update(&local, ());
    assert_eq!(store.model().0, 1);
}
