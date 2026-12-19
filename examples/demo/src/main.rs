//! Native preview, validation and packaging CLI.
#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use forma_demo::{DemoPreview, pack_atlas, validate_pack};
    use forma_tools::{Plugin, PreviewExport, Project};

    Project::<DemoPreview>::new("Demo")
        .atlas(|| Ok(pack_atlas()?))
        .validate(|index| Ok(validate_pack(index)?))
        .preview(DemoPreview::default)
        .wasm_export(
            PreviewExport::new(env!("CARGO_MANIFEST_PATH"), env!("CARGO_PKG_NAME"))
                .profile("wasm")
                .no_default_features(true)
                .locked(true),
        )
        .plugin(
            Plugin::new(env!("CARGO_MANIFEST_PATH"), env!("CARGO_PKG_NAME"))
                .profile("distribution")
                .no_default_features(true)
                .features(["plugin"])
                .locked(true),
        )
        .run_cli()
}

#[cfg(target_arch = "wasm32")]
fn main() {}
