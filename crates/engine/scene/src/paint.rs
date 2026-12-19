use forma_model::{Insets, NativeAsset, Rect, VectorGraphic};
use serde::{Deserialize, Serialize};
use std::{ops::Range, sync::Arc};

/// A resolved paint operation with resources identified for compilation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DrawOp {
    /// Fill the destination with a packed color.
    Fill(u32),
    /// Draw a line prepared by the text provider.
    TextRun {
        /// Identifier of the prepared line.
        id: u32,
        /// Build-time coverage bytes omitted from the serialized operation.
        #[serde(skip)]
        alpha: Option<Arc<[u8]>>,
        /// Text foreground color.
        color: u32,
    },
    /// Emit text for the Minecraft client to draw.
    NativeText {
        /// Fraction of a pixel carried in from the preceding run.
        phase: u16,
        /// Characters sent to the client.
        text: String,
        /// RGB foreground.
        color: u32,
        /// Select the uniform font provider.
        uniform: bool,
        /// Request bold glyphs.
        bold: bool,
        /// Request slanted glyphs.
        italic: bool,
        /// Draw a line beneath the text.
        underline: bool,
        /// Draw a line through the text.
        strikethrough: bool,
    },
    /// Place a client-rendered sprite or player head.
    NativeAsset(NativeAsset),
    /// Draw a named sprite with the given RGB color.
    Sprite(String, u32),
    /// Resize a masked sprite while preserving its corners.
    NineSlice {
        /// Registered sprite name.
        sprite: String,
        /// Source insets separating corners, edges and center.
        border: Insets,
        /// Color applied to the sprite mask.
        color: u32,
    },
    /// Color a supplied coverage bitmap.
    Mask {
        /// One coverage byte per pixel in row-major order.
        alpha: Arc<[u8]>,
        /// RGB color applied through the mask.
        color: u32,
    },
    /// Sample a registered bitmap.
    Image {
        /// Resource name of the source bitmap.
        name: String,
        /// Optional crop in source coordinates.
        source: Option<Rect>,
        /// RGB multiplier applied to the sampled pixels.
        tint: u32,
    },
    /// Resize a bitmap while preserving its corners.
    ImageNineSlice {
        /// Registered bitmap name.
        name: String,
        /// Source insets defining the nine regions.
        border: Insets,
        /// RGB multiplier applied after sampling.
        tint: u32,
    },
    /// Draw vector commands mapped to the destination.
    Vector {
        /// Shared path and paint commands.
        graphic: Arc<VectorGraphic>,
        /// Optional uniform radius and color for a rounded fill.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rounded_fill: Option<(u16, u32)>,
    },
}

/// A paint operation with projected bounds and a clip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Primitive {
    /// Index of the owning layout node.
    pub node: usize,
    /// Whether positioning uses the viewport coordinate space.
    pub local_clip: bool,
    /// Local effect requested by the declaration.
    pub options: forma_model::PaintOptions,
    /// Destination rectangle in logical pixels.
    pub bounds: Rect,
    /// Region in which the operation may draw.
    pub clip: Rect,
    /// Resolved drawing instruction.
    pub op: DrawOp,
}

/// How a span participates in retained rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintKind {
    /// Unchanging commands that can be compiled together.
    Static,
    /// Commands associated with a retained layer index.
    Retained(usize),
    /// Commands replaceable through the indexed layer.
    Editable(usize),
}

/// Ranges of visible and preload commands owned by one node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaintSpan {
    /// Optional paint alternatives keyed by interaction owner.
    pub states: Option<Box<StatePaint>>,
    /// Index of the layout node that emitted this span.
    pub node: usize,
    /// Retention policy and optional layer index.
    pub kind: PaintKind,
    /// Range in [`crate::Projection::display_list`].
    pub items: Range<usize>,
    /// Range in [`crate::Projection::preload`].
    pub preload: Range<usize>,
}

/// Paint alternatives for one fixed part. Bit indices encode focus, hover and press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatePaint {
    /// Per-part interaction timing.
    pub transition: forma_model::Motion,
    /// Animated replacements indexed by unique recipe slot.
    pub sprites: Vec<(u8, forma_model::ImageSource)>,
    /// Resolved input owner.
    pub owner: String,
    /// Map each interaction combination to a distinct recipe. Zero is the base.
    pub slots: [u8; 8],
    /// Unique paint batches and their opacity.
    pub alternatives: Vec<(Vec<Primitive>, u8)>,
}
