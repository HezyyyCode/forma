//! Liquid Glass expedition menu for the offline workbench and Pumpkin.
mod art;
mod glass;
mod menu;
mod model;

#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
mod plugin;
#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
pub use plugin::{ExpeditionPlugin, GLOBAL_RUNTIME};
#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
const COMMAND: &str = "glassmenu";

#[cfg(any(feature = "build", target_arch = "wasm32"))]
use forma::{model::EngineError, preview::Workbench};

/// Build the interactive preview and declare its resources.
///
/// # Errors
/// Reports invalid screens or artwork dimensions.
#[cfg(any(feature = "build", target_arch = "wasm32"))]
pub fn workbench() -> Result<Workbench, EngineError> {
    let app = Workbench::program("Liquid Glass", menu::program()?)?.players(1);
    #[cfg(not(target_arch = "wasm32"))]
    let app = art::register(app.font(include_bytes!("../fonts/NotoSansSC.otf").to_vec()))?;
    Ok(app)
}

#[cfg(target_arch = "wasm32")]
forma::preview::export_wasm!(Workbench, workbench);
