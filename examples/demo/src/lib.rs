//! Interactive demo, resource pack builder and Pumpkin demo plugin.
//!
//! Run `cargo run -p forma-demo -- preview` from the repository root.
//! The `build` feature provides the browser application and pack checks.
//! The `plugin` feature adds the server entry point on native targets.
#[cfg(any(feature = "build", feature = "plugin", target_arch = "wasm32"))]
mod art;
#[cfg(any(feature = "build", feature = "plugin", target_arch = "wasm32"))]
mod demo;
#[cfg(any(feature = "build", feature = "plugin", target_arch = "wasm32"))]
mod matchday;
#[cfg(any(feature = "build", feature = "plugin", target_arch = "wasm32"))]
mod music;
#[cfg(feature = "build")]
mod pack;
#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
mod plugin;
#[cfg(any(feature = "build", target_arch = "wasm32"))]
mod preview;

#[cfg(feature = "build")]
pub use pack::{pack_atlas, validate_pack};
#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
pub use plugin::{FormaDemo, GLOBAL_RUNTIME};
#[cfg(any(feature = "build", target_arch = "wasm32"))]
pub use preview::DemoPreview;
#[cfg(target_arch = "wasm32")]
pub use preview::PreviewWasm;

#[cfg(any(feature = "build", feature = "plugin", target_arch = "wasm32"))]
forma::i18n::catalog! {
    pub mod msg {
        strict;
        default "en-US" => "locales/en-US.ftl",
        "zh-CN" => "locales/zh-CN.ftl",
    }
}
