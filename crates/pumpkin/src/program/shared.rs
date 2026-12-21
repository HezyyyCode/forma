//! A host may share pure declarations, never a ProgramMount or its event handler.
use crate::{
    declaration::{BoundView, Declaration},
    lock,
};
use forma_model::EngineError;
use forma_render::HudPlacement;
use forma_runtime::{Session, Store, SurfaceId};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock, Weak},
};

type Build<A> = OnceLock<Result<BoundView<A>, EngineError>>;
struct Entry<S, A> {
    snapshot: Weak<Store<S>>,
    session: Weak<Session>,
    id: SurfaceId,
    locale: Option<forma_i18n::Localizer>,
    preferences: forma_model::ThemePreferences,
    placement: Option<HudPlacement>,
    pending: Weak<Build<A>>,
    view: Weak<Declaration>,
    values: Option<Weak<Vec<A>>>,
}

pub(super) struct Views<S, A> {
    entries: Mutex<VecDeque<Entry<S, A>>>,
    empty: Arc<Vec<A>>,
}
impl<S, A> Default for Views<S, A> {
    fn default() -> Self {
        Self {
            entries: Mutex::default(),
            empty: Arc::default(),
        }
    }
}
impl<S, A> Views<S, A> {
    pub fn resolve(
        &self,
        id: &SurfaceId,
        (preferences, locale): (
            &forma_model::ThemePreferences,
            Option<forma_i18n::Localizer>,
        ),
        snapshot: &Arc<Store<S>>,
        session: &Arc<Session>,
        placement: Option<HudPlacement>,
        build: impl FnOnce() -> Result<BoundView<A>, EngineError>,
    ) -> Result<BoundView<A>, EngineError> {
        let pending = {
            let mut slots = lock(&self.entries);
            if slots
                .front()
                .is_some_and(|e| e.snapshot.as_ptr() != Arc::as_ptr(snapshot))
            {
                slots.retain(|e| e.snapshot.strong_count() > 0);
            }
            let found = slots.iter_mut().find(|e| {
                e.snapshot.as_ptr() == Arc::as_ptr(snapshot)
                    && e.id == *id
                    && e.locale == locale
                    && e.preferences == *preferences
                    && e.placement == placement
                    && e.session
                        .upgrade()
                        .is_some_and(|s| Arc::ptr_eq(&s, session) || s.same_view(session))
            });
            if let Some(entry) = found {
                if let Some(view) = entry.view.upgrade()
                    && let Some(values) = entry
                        .values
                        .as_ref()
                        .map_or_else(|| Some(Arc::clone(&self.empty)), Weak::upgrade)
                {
                    entry.session = Arc::downgrade(session);
                    return Ok(BoundView {
                        view,
                        values,
                        post_effects: Default::default(),
                        publication: None,
                    });
                }
                if let Some(active) = entry.pending.upgrade() {
                    active
                } else {
                    let next = Arc::new(OnceLock::new());
                    entry.pending = Arc::downgrade(&next);
                    next
                }
            } else {
                if slots.len() >= 64 {
                    slots.retain(|e| {
                        e.snapshot.strong_count() > 0
                            && (e.view.strong_count() > 0 || e.pending.strong_count() > 0)
                    });
                    if slots.len() >= 64 {
                        slots.pop_back();
                    }
                }
                let pending = Arc::new(OnceLock::new());
                slots.push_front(Entry {
                    snapshot: Arc::downgrade(snapshot),
                    session: Arc::downgrade(session),
                    id: id.clone(),
                    locale,
                    preferences: preferences.clone(),
                    placement,
                    pending: Arc::downgrade(&pending),
                    view: Weak::new(),
                    values: None,
                });
                pending
            }
        };
        // Concurrent readers join just this build. No registry lock spans user code.
        let bound = pending
            .get_or_init(|| {
                let mut bound = build()?;
                if let Some(view) = Arc::get_mut(&mut bound.view) {
                    view.shared = true;
                }
                Ok(bound)
            })
            .as_ref()
            .map_err(Clone::clone)?;
        if let Some(entry) = lock(&self.entries)
            .iter_mut()
            .find(|e| e.pending.as_ptr() == Arc::as_ptr(&pending))
        {
            entry.view = Arc::downgrade(&bound.view);
            entry.values = (!bound.values.is_empty()).then(|| Arc::downgrade(&bound.values));
        }
        Ok(bound.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProgramHost;
    use forma_model::{Node, NodeId, Visual};
    use forma_runtime::{Program, SurfaceSpec};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn local_commands_and_rejected_writes_leave_other_mounts_idle() {
        use crate::{Content, Key, PageId, schedule::Inbox};
        use forma_runtime::{
            Command, ConnectionId, Effects, MountId, PlayerId, UpdateContext, UpdateSource, Viewer,
        };
        use std::time::Instant;

        #[derive(Clone)]
        enum Msg {
            Focus,
            Add,
            Invalid,
        }
        let program = Program::<u32, Msg>::with_model(
            || 0,
            |model, message, _| match message {
                Msg::Focus => Effects::from(Command::Focus(NodeId::new("label"))),
                Msg::Add => {
                    *model.write() += 1;
                    Effects::none()
                }
                Msg::Invalid => {
                    *model.write() += 1;
                    Effects::from(Command::Back).then(Command::ClosePage)
                }
            },
        )
        .screen(SurfaceSpec::memoized("common"), |n| {
            forma_model::View::from_node(Node::text("label", n.to_string()))
        });
        let host = ProgramHost::new(program, |_, never| match never {}).unwrap();
        let inbox = Arc::new(Inbox::default());
        let mounts: Vec<_> = (1..=512)
            .map(|id| {
                let mount = host.mount(
                    "common".into(),
                    Default::default(),
                    Arc::clone(&host.initial),
                );
                mount
                    .viewer
                    .set(Viewer {
                        player: PlayerId(id.into()),
                        connection: ConnectionId(id),
                    })
                    .unwrap();
                let subscription = Content::from(mount.content())
                    .subscribe(Key::Page(PageId(id)), &inbox)
                    .unwrap();
                (mount, subscription)
            })
            .collect();
        let first = &mounts[0].0;
        let other = &mounts[1].0;
        let event = || UpdateContext::Mounted {
            viewer: *first.viewer.get().unwrap(),
            surface: first.id.clone(),
            mount: MountId(1),
            session: lock(&first.session).id(),
            source: UpdateSource::Input,
        };
        let before = (first.content().read)(None).unwrap();
        let effects = host.reduce(Msg::Focus, event(), |_| Ok(())).unwrap();
        assert!(matches!(
            effects.into_iter().next(),
            Some(Command::Focus(_))
        ));
        assert!(host.reduce(Msg::Invalid, event(), |_| Ok(())).is_err());
        assert!(matches!(
            host.reduce(Msg::Add, event(), |_| Err(crate::Error::Expired)),
            Err(crate::Error::Expired)
        ));
        assert_eq!(host.read(|n| *n), 0);
        assert!(inbox.due(Instant::now()).is_empty());
        let unchanged = (other.content().read)(None).unwrap();
        assert!(Arc::ptr_eq(&before.view, &unchanged.view));
        let first_pass = before.publication.as_ref().unwrap();
        let other_pass = unchanged.publication.as_ref().unwrap();
        assert!(Arc::ptr_eq(&first_pass.session, &first.session));
        assert!(Arc::ptr_eq(&other_pass.session, &other.session));
        assert_ne!(first_pass.sample, other_pass.sample);

        for _ in 0..2 {
            let _ = host.reduce(Msg::Add, event(), |_| Ok(())).unwrap();
        }
        assert_eq!(host.read(|n| *n), 2);
        assert_eq!(inbox.due(Instant::now()).len(), mounts.len());
        let after = (first.content().read)(None).unwrap();
        assert!(!Arc::ptr_eq(&before.view, &after.view));
        assert!(Arc::ptr_eq(
            &after.view,
            &(other.content().read)(None).unwrap().view
        ));
    }

    #[test]
    fn shared_inputs_build_once_across_concurrent_mounts_and_expire() {
        let views = Views::<(), u32>::default();
        let model = Arc::new(Store::new(()));
        let session = Arc::new(Session::default());
        let id = SurfaceId::from("page");
        let count = AtomicUsize::new(0);
        let read = |snapshot: &Arc<Store<()>>, session: &Arc<Session>| {
            views
                .resolve(
                    &id,
                    (&Default::default(), None),
                    snapshot,
                    session,
                    None,
                    || {
                        count.fetch_add(1, Ordering::Relaxed);
                        BoundView::new(Node::new("ok").on_click(7), None)
                    },
                )
                .unwrap()
        };
        let mounts = std::thread::scope(|scope| {
            let work: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| read(&model, &session)))
                .collect();
            work.into_iter()
                .map(|t| t.join().unwrap())
                .collect::<Vec<_>>()
        });
        for mount in &mounts {
            assert!(Arc::ptr_eq(&mount.view, &mounts[0].view));
            assert!(Arc::ptr_eq(&mount.values, &mounts[0].values));
        }
        assert_eq!(count.load(Ordering::Relaxed), 1);
        let mut focused = Session::default();
        focused.request_focus(NodeId::new("ok"));
        let local = read(&model, &Arc::new(focused));
        assert!(!Arc::ptr_eq(&local.view, &mounts[0].view));
        let another = read(&Arc::new(Store::new(())), &session);
        assert!(!Arc::ptr_eq(&another.view, &mounts[0].view));
        let weak = Arc::downgrade(&mounts[0].view);
        let actions = Arc::downgrade(&mounts[0].values);
        drop(mounts);
        assert!(weak.upgrade().is_none() && actions.upgrade().is_none());
    }

    #[test]
    fn memoized_declarations_share_only_equivalent_player_themes() {
        use forma_model::{CursorPalette, CursorStyle, Theme, ThemePreferences, View};
        use forma_runtime::{ConnectionId, PlayerId, Viewer};
        let day = Theme::light().with_cursor(CursorStyle {
            palette: CursorPalette::Dark,
            ..Default::default()
        });
        let program = Program::<bool, ()>::new(|| false, |_, ()| {})
            .theme_preset("day", day.clone())
            .theme_for_viewer(|all_day, viewer| {
                if *all_day || viewer.player == PlayerId(1) {
                    ThemePreferences::preset("day")
                } else {
                    ThemePreferences::default()
                }
            })
            .screen(SurfaceSpec::memoized("page"), |_| {
                View::compose(|ctx| {
                    Ok(ctx
                        .node()
                        .bg_rgb(ctx.theme.color(forma_model::Color::Surface)))
                })
            });
        let host = ProgramHost::new(program, |_, never| match never {}).unwrap();
        let mount = |player| {
            let mount = host.mount("page".into(), Default::default(), Arc::clone(&host.initial));
            mount
                .viewer
                .set(Viewer {
                    player: PlayerId(player),
                    connection: ConnectionId(player as u64),
                })
                .unwrap();
            mount.content()
        };
        let (a, b, c) = (mount(1), mount(2), mount(3));
        let first = (a.read)(None).unwrap();
        let second = (b.read)(None).unwrap();
        let third = (c.read)(None).unwrap();
        assert!(!Arc::ptr_eq(&first.view, &second.view));
        assert!(Arc::ptr_eq(&second.view, &third.view));
        assert_ne!(first.view.style.appearance, second.view.style.appearance);
        assert_eq!(first.view.presentation.unwrap().cursor, day.cursor);
        host.state.set(Store::new(true));
        let next = (b.read)(None).unwrap();
        assert_eq!(first.view.style.appearance, next.view.style.appearance);
        assert_eq!(next.view.presentation, first.view.presentation);
    }

    #[test]
    fn host_binds_pure_views_once_and_regular_views_per_read() {
        let builds = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&builds);
        let program = Program::new(|| 0_u32, |n, ()| *n += 1)
            .screen(SurfaceSpec::memoized("common"), move |n| {
                count.fetch_add(1, Ordering::Relaxed);
                forma_model::View::from_node(Node::text("label", n.to_string()).on_click(()))
            })
            .hud("regular", HudPlacement::default(), |_| {
                Visual::from_node(Node::new("item"))
            });
        let host = ProgramHost::new(program, |_, never| match never {}).unwrap();
        let open = || {
            host.mount(
                "common".into(),
                Default::default(),
                Arc::clone(&host.initial),
            )
        };
        let a = open();
        let b = open();
        let read = |mount: &Arc<super::super::ProgramMount<u32, (), _>>| {
            (mount.content().read)(None).unwrap()
        };
        let first = read(&a);
        let second = read(&b);
        assert!(Arc::ptr_eq(&first.view, &second.view));
        lock(&a.session).clone_from(&Arc::new({
            let mut s = Session::default();
            s.request_focus(NodeId::new("label"));
            s
        }));
        let focused = read(&a);
        assert!(!Arc::ptr_eq(&focused.view, &second.view));
        assert!(Arc::ptr_eq(&second.view, &read(&b).view));
        host.state.set(Store::new(1));
        let next = read(&b);
        assert!(!Arc::ptr_eq(&first.view, &next.view));
        assert_eq!(builds.load(Ordering::Relaxed), 3);
    }
}
