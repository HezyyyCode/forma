//! Identity and origin supplied by the host.
use crate::{MountId, SurfaceId};
use forma_model::{Input, SessionId};
/// Persistent player UUID, independent of a login.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlayerId(pub u128);
/// One connection to a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnectionId(pub u64);
/// Identity supplied to a personal surface builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Viewer {
    /// Persistent identity.
    pub player: PlayerId,
    /// Current login.
    pub connection: ConnectionId,
}
/// Origin of an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateSource {
    /// A mounted animation finished or was cancelled.
    Animation,
    /// A delayed message.
    Timer,
    /// A form or dialog response.
    NativeForm,
    /// A control action.
    Input,
}
impl From<&Input> for UpdateSource {
    fn from(input: &Input) -> Self {
        match input {
            Input::Timer => Self::Timer,
            Input::Animation(_) => Self::Animation,
            Input::Submit(_) | Input::Cancel => Self::NativeForm,
            _ => Self::Input,
        }
    }
}
/// Source of an application message, with no fabricated identity for direct updates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateContext {
    /// A direct call to Store::update.
    Direct,
    /// An event originating from a presentation.
    Mounted {
        /// Initiating viewer.
        viewer: Viewer,
        /// Registered surface.
        surface: SurfaceId,
        /// One presentation of this surface.
        mount: MountId,
        /// Restorable local state.
        session: SessionId,
        /// Event class.
        source: UpdateSource,
    },
}
impl UpdateContext {
    /// Get the initiating viewer for a mounted update.
    pub fn viewer(&self) -> Option<Viewer> {
        match self {
            Self::Direct => None,
            Self::Mounted { viewer, .. } => Some(*viewer),
        }
    }
}
