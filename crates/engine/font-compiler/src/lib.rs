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
    FlatMetrics, GlyphRecipe, HudWriter, LINE_HEIGHT, RecipeRecorder, Stamp, StampKind, TILE_SIZES,
    WorldMarker, append_rows, append_rows_reusing, assemble, compile, compile_dialog_base,
    compile_focus, compile_in, compile_world, render, render_dialog_base, render_world,
    same_image_row, tile_rect, world_focus,
};
pub use stream::{ComponentSize, GlyphRun, GlyphStream, GlyphStyle, RunContent};
