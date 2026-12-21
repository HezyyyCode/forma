//! Identity and origin supplied by the host.
use crate::{MountId, SurfaceId};
use forma_model::{Input, SessionId};
/// Persistent player UUID, independent of a login.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlayerId(pub u128);
/// One connection to a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnectionId(pub u64);

/// One opening of a surface, scoped to the login that owns its input.
/// A restored session may appear in a new window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId {
    /// Login that owns the presentation.
    pub connection: ConnectionId,
    /// Current opening within the login.
    pub mount: MountId,
}

/// Identity supplied to a personal surface builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Viewer {
    /// Persistent identity.
    pub player: PlayerId,
    /// Current login.
    pub connection: ConnectionId,
}

impl Viewer {
    /// Identify a window within this viewer's current login.
    pub const fn window(self, mount: MountId) -> WindowId {
        WindowId {
            connection: self.connection,
            mount,
        }
    }
}

/// Origin of an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateSource {
    /// A mounted animation finished or was cancelled.
    Animation,
    /// A delayed message.
    Timer,
    /// A native form submission or cancellation. Dialog buttons use `Input`.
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
    /// Identify the originating window, if this update came from a mount.
    pub fn window(&self) -> Option<WindowId> {
        match self {
            Self::Direct => None,
            Self::Mounted { viewer, mount, .. } => Some(viewer.window(*mount)),
        }
    }

    /// Get the initiating viewer for a mounted update.
    pub fn viewer(&self) -> Option<Viewer> {
        match self {
            Self::Direct => None,
            Self::Mounted { viewer, .. } => Some(*viewer),
        }
    }
}
