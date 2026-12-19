use forma_model::EngineError;
use thiserror::Error;

/// Failures during preview preparation, drawing or local serving.
#[derive(Debug, Error)]
pub enum PreviewError {
    /// The resource bundle is malformed or inconsistent.
    #[error("invalid preview bundle")]
    InvalidBundle,
    /// The pixel region or destination buffer has invalid dimensions.
    #[error("invalid preview bounds")]
    InvalidBounds,
    /// A spacing character has no known advance.
    #[error("unknown font space character")]
    UnknownSpace,
    /// A drawing refers to a glyph absent from the bundle.
    #[error("unknown glyph in stream")]
    UnknownGlyph,
    /// A HUD material cannot be resolved.
    #[error("invalid HUD material reference")]
    InvalidMaterial,
    /// The underlying layout, asset or rendering operation failed.
    #[error("{0}")]
    Engine(#[from] EngineError),
    /// A file or local server operation failed.
    #[error("{0}")]
    Io(#[from] std::io::Error),
}
