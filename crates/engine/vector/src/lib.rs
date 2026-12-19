//! Convert vector paths to tiles for the Minecraft text renderer.
//!
//! [`classify`] converts a [`forma_model::VectorGraphic`] into [`CellOp`]s.
//! Solid cells carry a color and coverage. Edge cells refer to a template in
//! [`codebook`]. The [`reference`](mod@reference) module renders a software image
//! for checking the result.
//!
//! The `svg` feature enables SVG documents and path data as input.

/// Adaptive subdivision of vector graphics into solid and edge tiles.
pub mod cells;
/// Half-plane templates, carrier encoding and shader constants.
pub mod codebook;
/// Expansion of gradients into discrete paint bands.
pub mod gradient;
/// Curve flattening and polygon winding tests.
pub mod path;
/// Software reference rendering for comparison with the classifier.
pub mod reference;
/// Expansion of stroked paths into filled outlines.
pub mod stroke;
#[cfg(feature = "svg")]
pub mod svg;

pub use cells::{CellOp, VectorConfig, classify};
pub use codebook::{
    CODEBOOK_HEIGHT, CODEBOOK_WIDTH, HalfPlane, OPACITY_LEVELS, TEMPLATE_COUNT,
    build_codebook_rgba, decode_char, decode_texel, encode_char, encode_texel, eval_half_plane,
    generate_glsl, opacity_from_level, provider_char_rows, quantize_opacity,
};
#[cfg(feature = "svg")]
pub use svg::{parse_path_data, parse_svg};
