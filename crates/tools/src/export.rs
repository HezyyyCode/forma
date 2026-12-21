use crate::cargo::CrateSpec;
use forma_assets::Atlas;
use forma_preview::{PreviewBundle, web};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

/// Build a standalone HTML workbench for a crate using `forma_preview::export_wasm!`.
#[must_use]
pub struct PreviewExport {
    pub(super) spec: CrateSpec,
}

impl PreviewExport {
    /// Select the Cargo manifest and package containing the browser player.
    pub fn new(manifest: impl Into<PathBuf>, package: impl Into<String>) -> Self {
        Self {
            spec: CrateSpec::new(manifest, package),
        }
    }

    /// Override the Cargo library target name used for artifact lookup.
    pub fn target(mut self, name: impl Into<String>) -> Self {
        self.spec.target = name.into();
        self
    }

    /// Select the Cargo profile, defaulting to `release`.
    pub fn profile(mut self, name: impl Into<String>) -> Self {
        self.spec.profile = name.into();
        self
    }

    /// Require Cargo to use the existing lockfile when enabled.
    pub fn locked(mut self, locked: bool) -> Self {
        self.spec.locked = locked;
        self
    }

    /// Pass `--no-default-features` to the browser build when enabled.
    pub fn no_default_features(mut self, enabled: bool) -> Self {
        self.spec.no_default_features = enabled;
        self
    }

    /// Replace the list of Cargo features enabled for the browser build.
    pub fn features(mut self, features: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.spec.features = features.into_iter().map(Into::into).collect();
        self
    }

    /// Compile the player, embed the atlas and return the generated HTML path.
    ///
    /// # Errors
    ///
    /// Reports resource encoding, Cargo build, WebAssembly binding and filesystem failures.
    pub fn write(
        &self,
        atlas: &mut Atlas,
        output: impl AsRef<Path>,
    ) -> Result<PathBuf, Box<dyn Error>> {
        self.write_with_assets(
            atlas,
            output,
            crate::PackAssets::default(),
            &Default::default(),
        )
    }

    pub(super) fn write_with_assets(
        &self,
        atlas: &mut Atlas,
        output: impl AsRef<Path>,
        assets: crate::PackAssets,
        post: &forma_preview::post::Resources,
    ) -> Result<PathBuf, Box<dyn Error>> {
        let output = output.as_ref();
        if output.join("forma.zip").try_exists()?
            && !atlas
                .prepare_pack()?
                .with_assets(assets)
                .stage_client_archive(output)?
                .matches_existing_archive()?
        {
            return Err(
                "forma.zip differs from the current atlas, rebuild with `pack --with-preview`"
                    .into(),
            );
        }
        let bytes = PreviewBundle::encode_with_post(atlas, post)?;
        let html = self.document(&bytes)?;
        PreviewBundle::verify_html(&html, &atlas.index().encode()?, Some(&bytes))?;
        fs::create_dir_all(output)?;
        let staging = tempfile::tempdir_in(output)?;
        let staged = staging.path().join("index.html");
        fs::write(&staged, html)?;
        let file = output.join("index.html");
        fs::rename(staged, &file)?;
        Ok(file)
    }

    pub(super) fn document(&self, resources: &[u8]) -> Result<String, Box<dyn Error>> {
        let mut command = self.spec.command(None, &[])?;
        command.args(["--target", "wasm32-unknown-unknown"]);
        let wasm = self.spec.library(&mut command, &["wasm"])?;
        Ok(web::offline_html(&wasm, resources)?)
    }
}
