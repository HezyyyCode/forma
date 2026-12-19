//! One Pumpkin runtime for a jointly built set of UI plugins.
pub use entry::FormaHost;
/// Tokio runtime used by Pumpkin to dispatch plugin hooks.
pub use entry::GLOBAL_RUNTIME;

#[expect(
    clippy::async_yields_async,
    reason = "Pumpkin plugin_method returns a boxed PluginFuture from block_on"
)]
#[expect(
    missing_docs,
    reason = "Pumpkin generates GLOBAL_RUNTIME without docs. Its re-export documents it."
)]
mod entry {
    use forma_pumpkin::{Forma, Package};
    use pumpkin::plugin::Context;
    use pumpkin_api_macros::{plugin_impl, plugin_method};
    use std::sync::{Arc, Mutex};

    #[plugin_method]
    async fn on_load(&self, context: Arc<Context>) -> Result<(), String> {
        let package = forma_pumpkin::packaged!()
            .and_then(Package::with_env_url)
            .map_err(|e| e.to_string())?;
        let ui = Forma::host(&context, package)
            .await
            .map_err(|e| e.to_string())?;
        *self.runtime.lock().map_err(|_| "Forma lock poisoned")? = Some(ui);
        Ok(())
    }
    #[plugin_method]
    async fn on_unload(&self, _context: Arc<Context>) -> Result<(), String> {
        if let Some(ui) = self
            .runtime
            .lock()
            .map_err(|_| "Forma lock poisoned")?
            .take()
        {
            ui.shutdown().map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    /// Pumpkin entry point that owns a shared Forma runtime.
    #[plugin_impl]
    #[derive(Default)]
    pub struct FormaHost {
        runtime: Mutex<Option<Forma>>,
    }
    impl FormaHost {
        /// Create an unloaded host with no attached runtime.
        pub const fn new() -> Self {
            Self {
                runtime: Mutex::new(None),
            }
        }
    }
}
