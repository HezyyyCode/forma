use thiserror::Error;

/// Failures while resolving a view, preparing resources or rendering a frame.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum EngineError {
    /// This component never read a locally customized style.
    #[error("component {node} does not use style {style}")]
    UnusedStyle {
        /// Qualified component path.
        node: String,
        /// Rust type name of the unused style.
        style: &'static str,
    },
    /// Geometry or layout constraints are invalid.
    #[error("invalid layout: {0}")]
    Layout(String),
    /// An action has no usable target.
    #[error("unreachable action: {0}")]
    Unreachable(String),
    /// A named field, value or registration is invalid.
    #[error("invalid field: {0}")]
    Field(String),
    /// The compiled pack lacks a glyph required by the current content.
    #[error("missing glyph: {0}")]
    MissingGlyph(String),
    /// A measured resource exceeds the configured budget.
    #[error("{kind} budget: {actual} > {limit}")]
    Budget {
        /// Resource or operation being counted.
        kind: &'static str,
        /// Measured usage.
        actual: usize,
        /// Maximum permitted usage.
        limit: usize,
    },
    /// Animation recipes exceeded the configured transaction budget.
    #[error("image {resource} needs {actual} extra frame recipes, limit {limit}")]
    ImageBudget {
        /// Resource identifier.
        resource: String,
        /// Requested count.
        actual: usize,
        /// Configured limit.
        limit: usize,
    },
    /// A patch names a layer absent from the editable scene.
    #[error("unknown editable layer: {0}")]
    UnknownLayer(String),
    /// The requested operation is invalid for the current render state.
    #[error("invalid render state: {0}")]
    InvalidState(&'static str),
    /// A required resource or runtime facility is unavailable.
    #[error("unavailable: {0}")]
    Unavailable(&'static str),
    /// A declaration requests a feature outside the target's [`crate::Capabilities`].
    #[error("{feature} unsupported on {surface} at {node}")]
    Unsupported {
        /// Input or drawing feature that failed validation.
        feature: &'static str,
        /// Presentation mode being checked.
        surface: &'static str,
        /// Path of the offending node.
        node: String,
    },
}
