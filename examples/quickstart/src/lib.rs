//! Run the [audio] example in the live workbench or the offline player.
pub mod audio;

use forma::{model::EngineError, preview::Workbench};

/// Create the preview with music initially unmuted.
///
/// # Errors
///
/// Returns an [`EngineError`] if the program has invalid surface names.
pub fn workbench() -> Result<Workbench, EngineError> {
    Workbench::program("Quickstart", audio::program())
}

#[cfg(target_arch = "wasm32")]
forma::preview::export_wasm!(Workbench, workbench);
