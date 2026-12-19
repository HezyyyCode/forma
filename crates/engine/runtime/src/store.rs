//! Application model and revision.
use super::{Effects, Program};

/// One independently updatable application model.
#[derive(Debug, Clone)]
pub struct Store<S> {
    model: S,
    revision: u64,
}
impl<S> Store<S> {
    /// Start with the supplied model at revision zero.
    pub const fn new(model: S) -> Self {
        Self { model, revision: 0 }
    }
    /// Borrow the latest model for view construction.
    pub const fn model(&self) -> &S {
        &self.model
    }
    /// Number of completed updates, saturating at [`u64::MAX`].
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Apply one message synchronously. The caller executes any returned commands.
    pub fn update<M, E>(&mut self, program: &Program<S, M, E>, message: M) -> Effects<M, E> {
        self.update_with(program, message, crate::UpdateContext::Direct)
    }
    /// Apply an event with its original host context.
    pub fn update_with<M, E>(
        &mut self,
        program: &Program<S, M, E>,
        message: M,
        context: crate::UpdateContext,
    ) -> Effects<M, E> {
        let effects = (program.update)(&mut self.model, message, context);
        self.revision = self.revision.saturating_add(1);
        effects
    }
}
