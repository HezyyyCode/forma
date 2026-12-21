//! Portable inputs and compiled browser resources. No shader compiler runs in the UI loop.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Texture read by one pass. Output indices are local to a single effect.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Input {
    /// Scene color at entry to this effect.
    Source,
    /// Raw, reversed world depth. Zero denotes the far plane.
    Depth,
    /// A texture registered on the effect.
    Texture(String),
    /// A previous pass in this frame.
    Output(usize),
    /// Last completed frame of a pass, initially transparent black.
    History(usize),
}

/// One declared texture binding in shader declaration order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    /// GLSL prefix for the sampler and its size.
    pub name: String,
    /// Texture to bind.
    pub input: Input,
    /// Linear filtering instead of nearest.
    pub linear: bool,
}

/// Full-screen vertex stage shared by the validator and WebGL renderer.
pub const TRIANGLE: &str = include_str!("triangle.vsh");

/// Compiled full-screen draw.
#[derive(Debug, Serialize, Deserialize)]
pub struct Pass {
    /// Diagnostic label. Labels may repeat.
    pub name: String,
    /// Index into the shared shader table.
    pub shader: usize,
    /// Fixed pixel extent or the viewport.
    pub size: Option<[u16; 2]>,
    /// Whether this pass reads the game clock.
    pub clock: bool,
    /// Ordered sampler bindings.
    pub inputs: Vec<Binding>,
}

/// An RGBA8 texture with top-left row order.
#[derive(Debug, Serialize, Deserialize)]
pub struct Texture {
    /// Pixel extent.
    pub size: [u16; 2],
    /// Base64 encoded raw bytes, decoded on first use.
    pub rgba: String,
}

/// Immutable browser resources, loaded once per session.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Resources {
    /// External resources without a browser implementation.
    pub external: std::collections::BTreeSet<String>,
    /// Ordered passes by namespaced ID.
    pub effects: BTreeMap<String, Vec<Pass>>,
    /// Shared programs.
    pub shaders: Vec<String>,
    /// Shared texture data keyed by content.
    pub textures: BTreeMap<String, Texture>,
}

impl Resources {
    /// Whether there are no declared post effects.
    pub fn is_empty(&self) -> bool {
        self.effects.is_empty() && self.external.is_empty()
    }
}
