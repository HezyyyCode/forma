use crate::{
    Key,
    declaration::BoundView,
    lock,
    schedule::{Inbox, Subscribers, Subscription},
};
use forma_model::{EngineError, Node};
use forma_render::HudPlacement;
use std::sync::{Arc, Mutex, Weak};

type Listeners = Mutex<Vec<Weak<Subscribers>>>;

/// An explicitly shared display model. Reads take a snapshot before calling user code.
pub struct State<T> {
    value: Arc<Mutex<Arc<T>>>,
    listeners: Arc<Listeners>,
}
impl<T> Clone for State<T> {
    fn clone(&self) -> Self {
        Self {
            value: Arc::clone(&self.value),
            listeners: Arc::clone(&self.listeners),
        }
    }
}
impl<T> State<T> {
    pub(crate) fn new(value: T) -> Self {
        Self {
            value: Arc::new(Mutex::new(Arc::new(value))),
            listeners: Arc::default(),
        }
    }
    /// Publish a new snapshot and schedule each mounted binding for rendering.
    /// Multiple writes before the next render share one scheduled read.
    pub fn set(&self, value: T) {
        let old = std::mem::replace(&mut *lock(&self.value), Arc::new(value));
        drop(old);
        self.notify();
    }
    // Build outside the lock. Never overwrite a newer snapshot with a stale event.
    pub(crate) fn try_update<R>(
        &self,
        update: impl FnOnce(&mut T) -> Result<R, crate::Error>,
    ) -> Result<R, crate::Error>
    where
        T: Clone,
    {
        let before = Arc::clone(&lock(&self.value));
        let mut next = (*before).clone();
        let result = update(&mut next)?;
        {
            let mut current = lock(&self.value);
            if !Arc::ptr_eq(&current, &before) {
                return Err(crate::Error::Expired);
            }
            *current = Arc::new(next);
        }
        self.notify();
        Ok(result)
    }
    fn notify(&self) {
        lock(&self.listeners).retain(|weak| weak.upgrade().is_some_and(|group| group.invalidate()));
    }
    /// Read a single snapshot without holding the state lock during the callback.
    pub fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let snapshot = Arc::clone(&lock(&self.value));
        f(&snapshot)
    }
}
impl<T: Send + Sync + 'static> State<T> {
    /// Declare a view derived from this model. The mapping runs on mount and after writes.
    pub fn bind<A>(&self, view: impl Fn(&T) -> Node<A> + Send + Sync + 'static) -> Binding<A> {
        self.try_bind(move |state| Ok(view(state)))
    }
    /// Bind a view whose construction can fail, for example when drawing a path.
    pub fn try_bind<A>(
        &self,
        view: impl Fn(&T) -> Result<Node<A>, EngineError> + Send + Sync + 'static,
    ) -> Binding<A> {
        self.bind_snapshot(move |snapshot, placement| BoundView::new(view(snapshot)?, placement))
    }
    pub(crate) fn bind_snapshot<A>(
        &self,
        read: impl Fn(&Arc<T>, Option<HudPlacement>) -> Result<BoundView<A>, EngineError>
        + Send
        + Sync
        + 'static,
    ) -> Binding<A> {
        let value = Arc::clone(&self.value);
        Binding {
            read: Box::new(move |placement| {
                let snapshot = Arc::clone(&lock(&value));
                read(&snapshot, placement)
            }),
            listeners: Some(Arc::clone(&self.listeners)),
        }
    }
}
type Read<A> = dyn Fn(Option<HudPlacement>) -> Result<BoundView<A>, EngineError> + Send + Sync;
/// A deferred view declaration subscribed to one [`State`] while mounted.
pub struct Binding<A> {
    pub(crate) read: Box<Read<A>>,
    listeners: Option<Arc<Listeners>>,
}
impl<A> Binding<A> {
    pub(crate) fn once(mut self) -> Self {
        self.listeners = None;
        self
    }
}
/// The two sources accepted by canvases, dialogs, overlays and world panels.
/// Pass a [`Node`] or a [`Binding`] directly to a surface constructor.
pub enum Content<A> {
    /// A declaration supplied once.
    Static(Box<Node<A>>),
    /// A declaration derived from a shared model.
    Bound(Binding<A>),
}
impl<A> Content<A> {
    pub(crate) fn subscribe(&self, key: Key, inbox: &Arc<Inbox>) -> Option<Subscription> {
        let Self::Bound(binding) = self else {
            return None;
        };
        let mut listeners = lock(binding.listeners.as_ref()?);
        let group = listeners
            .iter()
            .filter_map(Weak::upgrade)
            .find(|group| group.belongs_to(inbox))
            .unwrap_or_else(|| {
                listeners.retain(|group| group.strong_count() > 0);
                let group = Arc::new(Subscribers::new(inbox));
                listeners.push(Arc::downgrade(&group));
                group
            });
        Some(group.subscribe(key))
    }
    pub(crate) fn live(&self) -> bool {
        matches!(self, Self::Bound(binding) if binding.listeners.is_some())
    }
}
impl<A> From<Node<A>> for Content<A> {
    fn from(view: Node<A>) -> Self {
        Self::Static(Box::new(view))
    }
}
impl<A> From<Binding<A>> for Content<A> {
    fn from(value: Binding<A>) -> Self {
        Self::Bound(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PageId, schedule::Task};
    use std::time::Instant;

    #[test]
    fn writes_coalesce_per_inbox_and_private_refresh_stays_local() {
        let first = Arc::new(Inbox::default());
        let second = Arc::new(Inbox::default());
        let state = State::new(0_u32);
        let view = Content::from(state.bind(|_| Node::<()>::new("demo")));
        let keys = (1..=500).map(|i| Key::Page(PageId(i))).collect::<Vec<_>>();
        let subscribers: Vec<_> = keys
            .iter()
            .map(|k| view.subscribe(*k, &first).unwrap())
            .collect();
        let _independent = view.subscribe(keys[0], &second).unwrap();
        assert_eq!(lock(&state.listeners).len(), 2);
        for i in 0..100 {
            state.set(i);
        }
        assert_eq!(first.due(Instant::now()).len(), 500);
        assert_eq!(second.due(Instant::now()), [(keys[0], Task::Render)]);
        first.schedule(keys[0], Task::Render, Instant::now());
        assert_eq!(first.due(Instant::now()), [(keys[0], Task::Render)]);
        assert!(second.due(Instant::now()).is_empty());
        state.set(101);
        drop(subscribers);
        assert!(first.due(Instant::now()).is_empty());
    }
}
