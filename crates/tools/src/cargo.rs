use std::{
    env,
    error::Error,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(super) fn forma_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// Resolve the caller's workspace, including custom Cargo target directories.
#[derive(serde::Deserialize)]
pub(super) struct Workspace {
    pub workspace_root: PathBuf,
    pub target_directory: PathBuf,
}

pub(super) fn workspace(manifest: &Path) -> Result<Workspace, Box<dyn Error>> {
    let metadata = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--no-deps",
            "--format-version=1",
            "--manifest-path",
        ])
        .arg(manifest)
        .output()?;
    if !metadata.status.success() {
        return Err(format!(
            "cannot locate workspace for {}: {}",
            manifest.display(),
            String::from_utf8_lossy(&metadata.stderr).trim()
        )
        .into());
    }
    Ok(serde_json::from_slice(&metadata.stdout)?)
}

// Rust panic locations survive symbol stripping in both native libraries and WASM.
fn remap_sources(command: &mut Command, workspace: &Path) -> Result<(), Box<dyn Error>> {
    let mut flags = Vec::new();
    for (path, replacement) in [
        (env::home_dir(), "/home/builder"),
        (env::var_os("CARGO_HOME").map(PathBuf::from), "/cargo"),
        (Some(workspace.to_owned()), "/workspace"),
    ] {
        if let Some(path) = path.filter(|p| p.is_absolute() && p.parent().is_some()) {
            flags.push(format!(
                "--remap-path-prefix={}={replacement}",
                path.display()
            ));
        }
    }
    // Preserve Cargo's flag precedence, including paths containing spaces.
    if let Some(mut existing) = env::var_os("CARGO_ENCODED_RUSTFLAGS").or_else(|| {
        env::var("RUSTFLAGS").ok().map(|s| {
            s.split_ascii_whitespace()
                .collect::<Vec<_>>()
                .join("\x1f")
                .into()
        })
    }) {
        if !existing.is_empty() {
            existing.push("\x1f");
        }
        existing.push(flags.join("\x1f"));
        command.env("CARGO_ENCODED_RUSTFLAGS", existing);
    } else {
        command.arg("--config").arg(format!(
            "build.rustflags={}",
            serde_json::to_string(&flags)?
        ));
    }
    Ok(())
}

pub(super) struct CrateSpec {
    pub manifest: PathBuf,
    pub package: String,
    pub target: String,
    pub profile: String,
    pub locked: bool,
    pub no_default_features: bool,
    pub features: Vec<String>,
}

impl CrateSpec {
    pub fn new(manifest: impl Into<PathBuf>, package: impl Into<String>) -> Self {
        let package = package.into();
        Self {
            manifest: manifest.into(),
            target: package.replace('-', "_"),
            package,
            profile: "release".into(),
            locked: false,
            no_default_features: false,
            features: Vec::new(),
        }
    }

    pub fn command(
        &self,
        target_dir: Option<&Path>,
        rustc_args: &[&str],
    ) -> Result<Command, Box<dyn Error>> {
        let manifest = self.manifest.canonicalize().map_err(|error| {
            format!(
                "cannot resolve manifest {}: {error}",
                self.manifest.display()
            )
        })?;
        let mut cargo = Command::new(env!("CARGO"));
        remap_sources(&mut cargo, &workspace(&manifest)?.workspace_root)?;
        cargo
            .arg(if rustc_args.is_empty() {
                "build"
            } else {
                "rustc"
            })
            .arg("--manifest-path")
            .arg(manifest)
            .args(["-p", &self.package, "--profile", &self.profile]);
        if self.no_default_features {
            cargo.arg("--no-default-features");
        }
        if !self.features.is_empty() {
            cargo.arg("--features").arg(self.features.join(","));
        }
        if let Some(dir) = target_dir {
            cargo.arg("--target-dir").arg(dir);
        }
        if self.locked {
            cargo.arg("--locked");
        }
        cargo.args(["--lib", "--message-format=json-render-diagnostics"]);
        // Only the selected library receives these flags. All Cargo options precede them.
        if !rustc_args.is_empty() {
            cargo.arg("--").args(rustc_args);
        }
        Ok(cargo)
    }

    pub fn library(
        &self,
        command: &mut Command,
        extensions: &[&str],
    ) -> Result<PathBuf, Box<dyn Error>> {
        let build = command.stderr(Stdio::inherit()).output()?;
        if !build.status.success() {
            return Err(format!("failed to build {}: {}", self.target, build.status).into());
        }
        std::str::from_utf8(&build.stdout)?
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter(|event| {
                event["reason"] == "compiler-artifact" && event["target"]["name"] == self.target
            })
            .find_map(|event| {
                event["filenames"]
                    .as_array()?
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(Path::new)
                    .find(|path| {
                        path.extension()
                            .and_then(|ext| ext.to_str())
                            .is_some_and(|ext| extensions.contains(&ext))
                    })
                    .map(Path::to_owned)
            })
            .ok_or_else(|| format!("missing {} library artifact", self.target).into())
    }
}
