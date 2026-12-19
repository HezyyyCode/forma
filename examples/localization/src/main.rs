//! Native preview, validation and resource-pack CLI.
#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use forma_tools::{PreviewExport, Project};

    Project::workbench(forma_localization::workbench()?)
        .wasm_export(
            PreviewExport::new(env!("CARGO_MANIFEST_PATH"), env!("CARGO_PKG_NAME"))
                .profile("wasm")
                .locked(true),
        )
        .run_cli()
}

#[cfg(target_arch = "wasm32")]
fn main() {}
