//! One Leptos client. Native builds package it, WASM builds run it.
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::offline_html;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::{LivePage, live_page};

#[cfg(target_arch = "wasm32")]
mod client;
#[cfg(target_arch = "wasm32")]
pub use client::mount_offline;
