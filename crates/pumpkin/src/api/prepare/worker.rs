//! One bounded render queue per plugin. Completion and capacity notifications
//! carry only mount keys, so a queued job never keeps a mount alive.
use super::{Frames, Prepared};
use crate::{
    Key, lock,
    schedule::{Inbox, Subscribers, Subscription},
};
use forma_render::GlyphIndex;
use std::{
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

impl Prepared {
    // Only the job and callers registering a waiter own the completion
    // token. The subscription keeps the keys alive, never the job itself.
    pub(in crate::api) fn join(&self, key: Key) -> Option<Subscription> {
        let job = self.queued.get()?.upgrade()?;
        let subscription = job.0.subscribe(key);
        // If the worker has already published, use the result now. Otherwise
        // the token cannot send its final wake until registration is complete.
        (!self.ready()).then_some(subscription)
    }
}

impl Frames {
    /// Subscribe once to the shared job or to the next available queue slot.
    /// The worker sees only the numeric declaration and resource index.
    pub(in crate::api) fn defer(
        &self,
        index: &Arc<GlyphIndex>,
        entry: &Arc<Prepared>,
        inbox: &Arc<Inbox>,
        key: Key,
    ) -> Option<Subscription> {
        if entry.ready() || entry.view.as_ref().is_none_or(|v| v.custom) {
            return None;
        }
        let mut slot = lock(&self.worker);
        if entry.ready() || self.stopped.load(Ordering::Acquire) {
            return None;
        }
        if slot.is_none() {
            *slot = Worker::start(inbox);
        }
        let worker = slot.as_ref()?;
        if worker
            .thread
            .as_ref()
            .is_none_or(thread::JoinHandle::is_finished)
        {
            return None;
        }
        // Another producer may have queued the frame during the view diff.
        if entry.queued.get().is_some() {
            drop(slot);
            return entry.join(key);
        }
        let completed = Arc::new(Notify::new(inbox));
        let job = Work {
            index: Arc::clone(index),
            frame: Arc::downgrade(entry),
            completed: Arc::clone(&completed),
        };
        match worker.sender.try_send(job) {
            Ok(()) => {}
            Err(mpsc::TrySendError::Disconnected(_)) => return None,
            Err(mpsc::TrySendError::Full(job)) => {
                let space = worker.space.subscribe(key);
                // Retry once in case capacity became available before subscription.
                match worker.sender.try_send(job) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(_)) => return Some(space),
                    Err(mpsc::TrySendError::Disconnected(_)) => return None,
                }
            }
        }
        // Only producers take the worker lock. Joiners read the token directly.
        let _ = entry.queued.set(Arc::downgrade(&completed));
        drop(slot);
        entry.join(key)
    }
    pub(in crate::api) fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        let worker = lock(&self.worker).take();
        drop(worker);
        self.entries.clear();
    }
}

// Dropped after publication of the OnceLock result, including render
// errors. An interrupted worker also releases its queued waiters.
pub(super) struct Notify(Arc<Subscribers>);
impl Notify {
    pub(super) fn new(inbox: &Arc<Inbox>) -> Self {
        Self(Arc::new(Subscribers::new(inbox)))
    }
}
impl Drop for Notify {
    fn drop(&mut self) {
        self.0.wake();
    }
}

struct Work {
    index: Arc<GlyphIndex>,
    frame: Weak<Prepared>,
    completed: Arc<Notify>,
}

pub(super) struct Worker {
    sender: mpsc::SyncSender<Work>,
    space: Arc<Subscribers>,
    thread: Option<thread::JoinHandle<()>>,
    stop: Arc<AtomicBool>,
}
impl Worker {
    fn start(inbox: &Arc<Inbox>) -> Option<Self> {
        let space = Arc::new(Subscribers::new(inbox));
        let available = Notify(Arc::clone(&space));
        let (sender, receiver) = mpsc::sync_channel::<Work>(8);
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("forma-render".into())
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    available.0.wake();
                    if cancelled.load(Ordering::Acquire) {
                        break;
                    }
                    if let Some(entry) = job.frame.upgrade() {
                        let _ = entry.finish(&job.index, &[], None);
                    }
                    drop(job.completed);
                }
            })
            .ok()?;
        Some(Self {
            sender,
            space,
            thread: Some(thread),
            stop,
        })
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let (closed, _) = mpsc::sync_channel(0);
        drop(std::mem::replace(&mut self.sender, closed));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
