use forma_model::EngineError;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Frame<Route> {
    route: Route,
    parent: Option<Arc<Self>>,
    depth: usize,
}

/// A stack of routes with shared history across cloned snapshots.
#[derive(Debug, PartialEq, Eq)]
pub struct Navigator<Route>(Option<Arc<Frame<Route>>>);

impl<Route> Default for Navigator<Route> {
    fn default() -> Self {
        Self(None)
    }
}

impl<Route> Clone for Navigator<Route> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<Route> Navigator<Route> {
    /// Borrow the active route, if the stack is open.
    pub fn current(&self) -> Option<&Route> {
        self.0.as_ref().map(|frame| &frame.route)
    }

    /// Whether the active route has a parent to restore.
    pub fn can_back(&self) -> bool {
        self.0.as_ref().is_some_and(|frame| frame.parent.is_some())
    }

    /// Start a new history with this route as its root.
    pub fn open(&mut self, route: Route) {
        self.0 = Some(Arc::new(Frame {
            route,
            parent: None,
            depth: 0,
        }));
    }

    /// Check whether the next push fits before committing an update that navigates.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Unavailable`] if the depth would exceed 128.
    pub fn check_push(&self) -> Result<(), EngineError> {
        if self.0.as_ref().is_some_and(|frame| frame.depth >= 128) {
            return Err(EngineError::Unavailable("navigation depth"));
        }
        Ok(())
    }

    /// Open a route while retaining the previous route for back navigation.
    ///
    /// # Errors
    ///
    /// Returns the same error as [`Self::check_push`] at the depth limit.
    pub fn push(&mut self, route: Route) -> Result<(), EngineError> {
        self.check_push()?;
        let depth = self.0.as_ref().map_or(0, |frame| frame.depth + 1);
        self.0 = Some(Arc::new(Frame {
            route,
            parent: self.0.take(),
            depth,
        }));
        Ok(())
    }

    /// Replace the active route, preserving any parent history.
    pub fn replace(&mut self, route: Route) {
        let Some(frame) = &self.0 else {
            return self.open(route);
        };
        self.0 = Some(Arc::new(Frame {
            route,
            parent: frame.parent.clone(),
            depth: frame.depth,
        }));
    }

    /// Remove and return the current entry, including a final root entry.
    pub fn pop(&mut self) -> Option<Route>
    where
        Route: Clone,
    {
        let frame = Arc::unwrap_or_clone(self.0.take()?);
        self.0 = frame.parent;
        Some(frame.route)
    }

    /// Restore the immediate parent, leaving a lone root unchanged.
    pub fn back(&mut self) -> Option<&Route> {
        self.pop_to(|_| true)
    }

    /// Restore the nearest matching ancestor, or leave the stack unchanged if none matches.
    pub fn pop_to(&mut self, matches: impl Fn(&Route) -> bool) -> Option<&Route> {
        let mut parent = self.0.as_ref()?.parent.as_ref()?;
        while !matches(&parent.route) {
            parent = parent.parent.as_ref()?;
        }
        self.0 = Some(Arc::clone(parent));
        self.current()
    }

    /// Discard the current route and all its ancestors.
    pub fn close(&mut self) {
        self.0 = None;
    }

    /// Apply a change to a snapshot and commit it on success.
    ///
    /// # Errors
    ///
    /// Propagates the callback error and leaves the original stack intact.
    pub fn try_change<Output, Failure>(
        &mut self,
        change: impl FnOnce(&mut Self) -> Result<Output, Failure>,
    ) -> Result<Output, Failure> {
        let mut candidate = self.clone();
        let output = change(&mut candidate)?;
        *self = candidate;
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_roots_and_failed_changes_leave_no_implicit_parent() {
        let mut navigation = Navigator::default();
        navigation.open(1);
        assert_eq!(navigation.back(), None);
        navigation.push(2).unwrap();
        navigation.replace(3);
        let result = navigation.try_change(|next| {
            assert_eq!(next.back(), Some(&1));
            Err::<(), _>(EngineError::Unavailable("queue"))
        });
        assert!(result.is_err());
        assert_eq!(navigation.current(), Some(&3));
        navigation.push(4).unwrap();
        assert_eq!(navigation.pop_to(|route| *route == 2), None);
        assert_eq!(navigation.pop_to(|route| *route == 1), Some(&1));
        navigation.push(5).unwrap();
        navigation.open(6);
        assert!(!navigation.can_back());
        navigation.close();
        assert_eq!(navigation.current(), None);
    }

    #[test]
    fn popping_moves_unique_routes_and_preserves_shared_ancestors() {
        let mut history = Navigator::default();
        let root = String::from("root");
        let storage = root.as_ptr();
        history.open(root);
        history.push(String::from("panel")).unwrap();
        let mut branch = history.clone();
        assert_eq!(branch.pop().as_deref(), Some("panel"));
        assert_eq!(history.current().map(String::as_str), Some("panel"));
        drop(history);
        let popped = branch.pop().unwrap();
        assert_eq!(popped.as_ptr(), storage);
    }

    #[test]
    fn depth_is_bounded_without_losing_the_current_route() {
        let mut navigation = Navigator::default();
        for index in 0..=128 {
            navigation.check_push().unwrap();
            navigation.push(index).unwrap();
        }
        let failure = navigation.check_push().unwrap_err();
        assert_eq!(navigation.current(), Some(&128));
        assert_eq!(navigation.push(129).unwrap_err(), failure);
        assert_eq!(navigation.current(), Some(&128));
        navigation.pop();
        navigation.check_push().unwrap();
        navigation.push(129).unwrap();
        assert_eq!(navigation.current(), Some(&129));
    }
}
