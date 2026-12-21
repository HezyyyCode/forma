use super::*;
use crate::{
    Hud, HudId,
    api::{prepare::Frames, spec::Document},
    lock,
    schedule::Inbox,
};
use forma_model::Node;
use forma_render::GlyphIndex;
use std::sync::Mutex;

fn live_mount(inbox: &Arc<Inbox>) -> Mount {
    let key = Key::Hud(HudId(1));
    let (surface, feed) = Hud::new(Node::new("hud")).prepare(key, inbox).unwrap();
    let mut mount = Mount::new(key, surface, feed, None).unwrap();
    mount.phase.begin(Instant::now()).unwrap();
    mount.phase.presented().unwrap();
    mount
}

fn view(width: u16) -> Arc<Declaration> {
    Arc::new(Declaration::new(Node::new("panel").size(width, 20).into()))
}

#[test]
fn a_reentrant_handle_can_invalidate_a_reader_before_layout() {
    let inbox = Arc::new(Inbox::default());
    let slot = Arc::new(Mutex::new(live_mount(&inbox)));
    let weak = Arc::downgrade(&slot);
    lock(&slot).reader = Some(Arc::new(move || {
        let slot = weak.upgrade().unwrap();
        slot.try_lock().unwrap().interrupt(&inbox);
        Ok(Document {
            post_effects: Default::default(),
            publication: None,
            view: view(10),
            actions: None,
        })
    }));
    assert!(matches!(
        Mount::read(&slot, lock(&slot)),
        Err(Error::Expired)
    ));
    lock(&slot).reader = Some(Arc::new(|| {
        Ok(Document {
            post_effects: Default::default(),
            publication: None,
            view: view(20),
            actions: None,
        })
    }));
    let (_guard, doc) = Mount::read(&slot, lock(&slot)).unwrap();
    assert!(doc.unwrap().view.same(&view(20)));
}

#[test]
fn a_pending_frame_survives_directory_eviction_but_not_a_new_declaration() {
    let inbox = Arc::new(Inbox::default());
    let mut mount = live_mount(&inbox);
    let config = Config::from(&mount.surface);
    let frames = Frames::default();
    let original = view(10);
    let frame = frames.find(config.clone(), Arc::clone(&original));
    frame.finish(&GlyphIndex::default(), &[], None).unwrap();
    mount.pending = Some(Pending {
        frame: Arc::clone(&frame),
        _actions: None,
        _completion: Arc::new(crate::schedule::Subscribers::new(&inbox)).subscribe(mount.key),
    });
    // Fill the same bucket with unequal declarations and keep them live.
    let _other_frames: Vec<_> = (11..20)
        .map(|width| {
            let mut other = view(width);
            Arc::get_mut(&mut other).unwrap().fingerprint = original.fingerprint;
            frames.find(config.clone(), other)
        })
        .collect();
    assert!(!Arc::ptr_eq(&frame, &frames.find(config.clone(), view(10))));
    let selected = mount.select_frame(&frames, &config, &view(10));
    assert!(Arc::ptr_eq(&frame, &selected));
    assert!(selected.ready());
    assert_eq!(mount.superseded, 0);
    mount.pending = Some(Pending {
        frame: selected,
        _actions: None,
        _completion: Arc::new(crate::schedule::Subscribers::new(&inbox)).subscribe(mount.key),
    });
    let changed = mount.select_frame(&frames, &config, &view(25));
    assert!(!Arc::ptr_eq(&changed, &frame));
    assert_eq!(mount.superseded, 1);
    assert!(mount.pending.is_none());
}

#[test]
fn waiting_for_a_static_frame_cancels_only_the_old_animation() {
    let inbox = Arc::new(Inbox::default());
    let mut mount = live_mount(&inbox);
    mount.target = Some(view(10));
    let now = Instant::now();
    inbox.schedule(mount.key, Task::Animation, now);
    inbox.schedule(mount.key, Task::Wake, now);
    let frame = Frames::default().find(Config::from(&mount.surface), view(20));
    let group = Arc::new(crate::schedule::Subscribers::new(&inbox));
    let pending = Pending {
        frame,
        _actions: None,
        _completion: group.subscribe(mount.key),
    };
    mount.wait_for_frame(&inbox, pending);
    assert!(mount.target.is_none());
    assert_eq!(inbox.due(now), [(mount.key, Task::Wake)]);
    group.wake();
    assert_eq!(inbox.due(now), [(mount.key, Task::Render)]);
    mount.suspend();
    group.wake();
    assert!(inbox.due(now).is_empty());
}

#[test]
fn interrupt_releases_the_deferred_frame_and_preserves_the_wake_timer() {
    let inbox = Arc::new(Inbox::default());
    let mut mount = live_mount(&inbox);
    let frames = Frames::default();
    let frame = frames.find(Config::from(&mount.surface), view(10));
    let weak = Arc::downgrade(&frame);
    mount.pending = Some(Pending {
        frame,
        _actions: None,
        _completion: Arc::new(crate::schedule::Subscribers::new(&inbox)).subscribe(mount.key),
    });
    mount.superseded = 1;
    let now = Instant::now();
    for task in [Task::Render, Task::Animation, Task::Wake] {
        inbox.schedule(mount.key, task, now);
    }
    mount.interrupt(&inbox);
    assert!(weak.upgrade().is_none());
    assert_eq!(mount.superseded, 0);
    assert_eq!(inbox.due(now), [(mount.key, Task::Wake)]);
}

#[test]
fn snapshot_dialog_reads_the_latest_content_once_after_waiting_for_resources() {
    use crate::{Page, PageId, State};
    let inbox = Arc::new(Inbox::default());
    let key = Key::Page(PageId(4));
    let state = State::new(1_u8);
    let page = Page::native_dialog(
        forma_model::NativeDialogMode::Snapshot,
        state.bind(|n| Node::new(n.to_string()).on_click(*n)).once(),
    )
    .on_action(|_, _| Ok(()));
    let (surface, feed) = page.prepare(key, &inbox).unwrap();
    assert_eq!(feed.initial.view.key, "1");
    let slot = Mutex::new(Mount::new(key, surface, feed, None).unwrap());
    state.set(2);
    let (mount, latest) = Mount::read(&slot, lock(&slot)).unwrap();
    let mount = Mount::freeze_native(&slot, mount).unwrap();
    assert_eq!(latest.unwrap().view.key, "2");
    assert!(mount.reader.is_none());
    state.set(3);
    assert!(inbox.due(Instant::now()).is_empty());
}

#[test]
fn form_builder_is_validated_once_when_the_mount_is_ready() {
    use crate::{Page, PageId};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let key = Key::Page(PageId(5));
    let calls = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&calls);
    let fields = move || {
        count.fetch_add(1, Ordering::Relaxed);
        Ok(forma_model::NativeForm::new("Ready").toggle("enabled", "Enable", true))
    };
    let page = Page::deferred_form(fields, true, false).on_action(|_, _| Ok(()));
    let (surface, feed) = page.prepare(key, &Arc::default()).unwrap();
    let slot = Mutex::new(Mount::new(key, surface, feed, None).unwrap());
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let mount = Mount::freeze_native(&slot, lock(&slot)).unwrap();
    let mount = Mount::freeze_native(&slot, mount).unwrap();
    assert!(matches!(
        mount.surface,
        Surface::NativeForm(crate::api::spec::FormSource::Ready(_))
    ));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}
