//! Compile projected drawing commands into signed advances and reusable glyph recipes.
//!
//! [`compile`] records the glyphs needed by a static batch. [`render`] replays
//! the same kind of batch using a packaged index. For a world panel, use
//! [`compile_world`] and [`render_world`] to preserve depth order.
//!
//! [`RecipeRecorder`] records reusable [`GlyphRecipe`]s for retained layers.
//! [`HudWriter`] combines them into a [`GlyphStream`]. Use
//! [`GlyphStream::component_bytes`] for the JSON budget and
//! [`GlyphStream::title_nbt_bytes`] for the encoded title component.

mod pen;
mod stream;

pub use forma_assets::positioning::spacing;
pub use pen::{
    FlatMetrics, GlyphRecipe, HudWriter, LINE_HEIGHT, MAX_RECIPE_STAMPS, RecipeRecorder, Stamp,
    StampKind, TILE_SIZES, WorldMarker, append_rows, append_rows_reusing, assemble, compile,
    compile_dialog_base, compile_focus, compile_in, compile_world, render, render_dialog_base,
    render_world, render_world_at, same_image_row, tile_rect, world_focus,
};
pub use stream::{
    ComponentSize, GlyphRun, GlyphStream, GlyphStyle, RunContent, WorldImage, WorldRow,
};

/// Retry only failures that fewer sampled pixels can resolve.
/// # Errors
/// Returns the first unrelated error or the final budget failure.
pub fn retry_sampling<T>(
    mut draw: impl FnMut(i32) -> Result<T, forma_model::EngineError>,
) -> Result<T, forma_model::EngineError> {
    for step in [1, 2, 4] {
        match draw(step) {
            Err(forma_model::EngineError::Budget {
                kind:
                    "glyphs"
                    | "component JSON"
                    | "recipe stamps"
                    | "flat image glyphs"
                    | "flat tiles"
                    | "world glyphs"
                    | "world component JSON",
                ..
            }) => {}
            result => return result,
        }
    }
    draw(8)
}
