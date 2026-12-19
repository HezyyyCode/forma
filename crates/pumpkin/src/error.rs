use forma_model::EngineError;
use pumpkin::plugin::Context;
use pumpkin_protocol::ser::WritingError;
use std::sync::Weak;
use thiserror::Error;

/// Failures while mounting, updating or delivering a Forma surface on Pumpkin.
#[derive(Debug, Error)]
pub enum Error {
    /// A declaration, layout or rendering step failed.
    #[error("render failed: {0}")]
    Engine(#[from] EngineError),
    /// The Java packet encoder rejected the payload.
    #[error("packet encoding failed: {0}")]
    PacketEncoding(#[from] WritingError),
    /// The referenced runtime, mount or owner is no longer active.
    #[error("screen or interaction has expired")]
    Expired,
    /// The player's connection is no longer available.
    #[error("connection closed")]
    Disconnected,
    /// A caller supplied an invalid setting or operation.
    #[error("invalid input: {0}")]
    InvalidInput(&'static str),
    /// The named service, resource or capability is unavailable.
    #[error("unavailable: {0}")]
    Unavailable(&'static str),
    /// Shared state became inaccessible after a failed operation.
    #[error("lock poisoned: {0}")]
    Poisoned(&'static str),
    /// A bounded identifier or resource pool ran out.
    #[error("{0} exhausted")]
    Exhausted(&'static str),
}

impl Error {
    /// Late events are normal after screen replacement or disconnect.
    pub fn is_obsolete(&self) -> bool {
        matches!(self, Self::Expired | Self::Disconnected)
    }
}

pub(super) fn report(context: &Weak<Context>, operation: &str, error: &Error) {
    if !error.is_obsolete()
        && let Some(context) = context.upgrade()
    {
        context.log(format_args!("Forma {operation}: {error}"));
    }
}
