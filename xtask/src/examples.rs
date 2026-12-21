use crate::{cargo, root, run};
use anyhow::{Context, Result, ensure};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use serde::Deserialize;

use std::{
    env::consts::{DLL_PREFIX, DLL_SUFFIX},
    fs,
    io::{self, BufReader},
    path::{Path, PathBuf},
    process::Stdio,
};

#[derive(Deserialize)]
pub(super) struct Workspace {
    pub(super) packages: Vec<Package>,
    target_directory: PathBuf,
}

#[derive(Deserialize)]
pub(super) struct Package {
    pub(super) name: String,
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
    targets: Vec<Target>,
}

#[derive(Deserialize)]
struct Target {
    name: String,
    crate_types: Vec<String>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    features: Vec<String>,
}

impl Package {
    fn slug(&self) -> Result<&str> {
        let slug = self
            .name
            .strip_prefix("forma-")
            .context("expected a forma- example package")?;
        ensure!(
            self.manifest_path == root().join("examples").join(slug).join("Cargo.toml"),
            "expected {} in examples/{slug}",
            self.name
        );
        Ok(slug)
    }

    fn plugin(&self) -> Result<Option<String>> {
        if !self
            .dependencies
            .iter()
            .any(|dep| dep.name == "forma-pumpkin")
        {
            return Ok(None);
        }
        let library = self
            .targets
            .iter()
            .find(|target| target.crate_types.iter().any(|ty| ty == "cdylib"))
            .with_context(|| format!("{} needs a cdylib target for Pumpkin", self.name))?;
        Ok(Some(format!("{DLL_PREFIX}{}{DLL_SUFFIX}", library.name)))
    }
}

pub(super) fn discover() -> Result<Workspace> {
    let metadata = cargo()
        .args(["metadata", "--locked", "--no-deps", "--format-version", "1"])
        .output()?;
    ensure!(
        metadata.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&metadata.stderr)
    );
    let mut workspace: Workspace = serde_json::from_slice(&metadata.stdout)?;
    let examples = root().join("examples");
    workspace.packages.retain(|package| {
        package.manifest_path.starts_with(&examples)
            && package.dependencies.iter().any(|dep| {
                dep.name == "forma" && dep.features.iter().any(|feature| feature == "preview-wasm")
            })
    });
    ensure!(!workspace.packages.is_empty(), "no WASM examples found");
    Ok(workspace)
}

#[derive(Clone, Copy)]
pub(super) enum Task<'a> {
    Parity,
    Dist(Option<&'a str>),
}

fn offline_bundle(html: &str) -> Result<Vec<u8>> {
    let (_, data) = html
        .split_once(r#"data-module="data:application/wasm;base64,"#)
        .context("missing embedded WASM module")?;
    let (encoded, _) = data.split_once('"').context("unterminated WASM data URL")?;
    let bytes = BASE64_STANDARD
        .decode(encoded)
        .map_err(|error| anyhow::anyhow!("invalid WASM base64: {error}"))?;
    use wasmparser::types::EntityType;
    let module = wasmparser::validate(&bytes)?;
    let exports: std::collections::BTreeMap<_, _> = module
        .as_ref()
        .core_exports()
        .context("expected a core WebAssembly module")?
        .collect();
    if !matches!(exports.get("memory"), Some(EntityType::Memory(_))) {
        anyhow::bail!("missing exported player memory");
    }
    for name in [
        "__wbindgen_start",
        "previewwasm_new",
        "previewwasm_info",
        "previewwasm_render",
        "previewwasm_request",
        "previewwasm_pixels_hd",
    ] {
        if !matches!(
            exports.get(name),
            Some(EntityType::Func(_) | EntityType::FuncExact(_))
        ) {
            anyhow::bail!("missing player function {name}");
        }
    }
    let (_, resources) = html
        .split_once(r#"id="resources""#)
        .context("missing resources")?;
    let (_, body) = resources
        .split_once('>')
        .context("missing resources body")?;
    let (encoded, _) = body.split_once('<').context("unterminated resources")?;
    BASE64_STANDARD
        .decode(encoded)
        .map_err(|error| anyhow::anyhow!("invalid resources base64: {error}"))
}

pub(super) fn verify(task: Task<'_>) -> Result<()> {
    let mut workspace = discover()?;
    if let Task::Dist(Some(example)) = task {
        let names = workspace
            .packages
            .iter()
            .map(Package::slug)
            .collect::<Result<Vec<_>>>()?;
        ensure!(
            names.contains(&example),
            "unknown example '{example}', choose from {}",
            names.join(", ")
        );
        workspace
            .packages
            .retain(|package| package.name.strip_prefix("forma-") == Some(example));
    }
    let target = workspace.target_directory;
    let staging = match task {
        Task::Parity => None,
        Task::Dist(_) => Some(tempfile::tempdir_in(&target)?),
    };
    let output = staging
        .as_ref()
        .map_or_else(|| target.join("parity"), |dir| dir.path().to_owned());
    let mut files = Vec::new();
    for package in &workspace.packages {
        let name = package.slug()?;
        let dir = output.join(name);
        let mut build = cargo();
        build.args(["run", "--locked", "--quiet", "-p", &package.name, "--"]);
        let mut test = cargo();
        test.args(["test", "--locked", "-p", &package.name, "--test", "offline"]);
        match task {
            Task::Parity => run(build.arg("export-html").arg(&dir))?,
            Task::Dist(_) => {
                let plugin = package.plugin()?;
                let command = if plugin.is_some() { "package" } else { "pack" };
                println!("Building {name}…");
                build
                    .args([command, "--with-preview", "--with-index"])
                    .arg(&dir);
                // The CLI reports temporary paths. Show only the final destinations on success.
                let result = build.stderr(Stdio::inherit()).output()?;
                ensure!(
                    result.status.success(),
                    "{name} build failed: {}",
                    String::from_utf8_lossy(&result.stdout)
                );
                let hash = verify_pack(&dir)
                    .with_context(|| format!("invalid resource pack for {name}"))?;
                if let Some(library) = plugin {
                    let path = dir.join(&library);
                    ensure!(
                        path.is_file() && forma_assets::verify::plugin(&path, hash, false).is_ok(),
                        "missing or mismatched Pumpkin plugin {}",
                        path.display()
                    );
                    files.push(Path::new(name).join(library));
                }
            }
        }
        let bundle = offline_bundle(&fs::read_to_string(dir.join("index.html"))?)
            .with_context(|| format!("invalid offline player for {name}"))?;
        let file = tempfile::NamedTempFile::new_in(&target)?;
        fs::write(file.path(), bundle)?;
        run(test.env("FORMA_PREVIEW_BUNDLE", file.path()))?;
        if let Task::Dist(_) = task {
            let dest = Path::new("dist").join(name);
            forma_assets::verify::check_plugins(&dest, |p| {
                files.iter().any(|f| Path::new("dist").join(f) == p)
            })?;
            if dest.join("asset-lock.json").is_file() || dest.join("forma.zip.sha1").is_file() {
                files.extend(
                    ["asset-lock.json", "forma.zip.sha1"].map(|file| Path::new(name).join(file)),
                );
            }
            files.extend(["forma.zip", "index.html"].map(|file| Path::new(name).join(file)));
        }
    }
    if let Task::Dist(_) = task {
        let dist = Path::new("dist");
        publish(&output, dist, &files)?;
        println!("Published");
        for file in files {
            println!("  {}", dist.join(file).display());
        }
    }
    Ok(())
}

fn verify_pack(dir: &Path) -> Result<forma_assets::PackHash> {
    let (index, hash) = forma_assets::verify::directory(dir)?;
    forma_assets::GlyphIndex::decode(&index)?;
    forma_preview::PreviewBundle::verify_html(
        &fs::read_to_string(dir.join("index.html"))?,
        &index,
        None,
    )?;
    forma_native_fonts::verify_pack(&dir.join("forma.zip"), BufReader::new(index.as_slice()))?;
    Ok(hash)
}

// Prepare every replacement on the destination filesystem before changing a release.
// Preserve files we do not own, including a separately built shared runtime.
fn publish(source: &Path, dest: &Path, files: &[PathBuf]) -> Result<()> {
    fs::create_dir_all(dest)?;
    let staging = tempfile::tempdir_in(dest)?;
    let mut changes = Vec::with_capacity(files.len());
    for (i, relative) in files.iter().enumerate() {
        let target = dest.join(relative);
        let parent = target.parent().context("missing example directory")?;
        ensure!(
            !parent.is_symlink(),
            "linked output folder {}",
            parent.display()
        );
        fs::create_dir_all(parent)?;
        let backup = match target.symlink_metadata() {
            Ok(metadata) => {
                ensure!(
                    metadata.is_file(),
                    "not a regular file: {}",
                    target.display()
                );
                let backup = staging.path().join(format!("{i}.old"));
                link_or_copy(&target, &backup)?;
                Some(backup)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let staged = staging.path().join(i.to_string());
        link_or_copy(&source.join(relative), &staged)?;
        changes.push((staged, target, backup));
    }
    for (index, (staged, target, _)) in changes.iter().enumerate() {
        if let Err(error) = fs::rename(staged, target) {
            let mut failure = None;
            for (_, path, backup) in changes[..index].iter().rev() {
                let restored = match backup {
                    Some(old) => fs::rename(old, path),
                    None => fs::remove_file(path),
                };
                if let Err(err) = restored {
                    failure = Some(err);
                }
            }
            if let Some(err) = failure {
                let backups = staging.keep();
                anyhow::bail!(
                    "cannot publish {}: {error}, rollback failed: {err}, backups at {}",
                    target.display(),
                    backups.display()
                );
            }
            return Err(error).with_context(|| format!("cannot publish {}", target.display()));
        }
    }
    Ok(())
}

fn link_or_copy(source: &Path, dest: &Path) -> io::Result<()> {
    fs::hard_link(source, dest).or_else(|_| fs::copy(source, dest).map(|_| ()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishes_only_selected_files_after_every_replacement_is_ready() -> Result<()> {
        let build = tempfile::tempdir()?;
        let dest = tempfile::tempdir()?;
        let files = ["demo/forma.zip", "demo/plugin", "quickstart/index.html"].map(PathBuf::from);
        fs::create_dir(build.path().join("demo"))?;
        fs::create_dir(build.path().join("quickstart"))?;
        fs::create_dir_all(dest.path().join("demo/shared"))?;
        let keep = dest.path().join("demo/shared/forma.zip");
        fs::write(&keep, b"shared")?;
        fs::write(dest.path().join(&files[0]), b"old")?;
        fs::write(build.path().join(&files[0]), b"new")?;
        fs::write(build.path().join(&files[1]), b"library")?;
        fs::write(build.path().join("demo/asset-lock.json"), b"index")?;

        assert!(publish(build.path(), dest.path(), &files).is_err());
        assert_eq!(fs::read(dest.path().join(&files[0]))?, b"old");
        assert!(!dest.path().join(&files[1]).exists());

        fs::write(build.path().join(&files[2]), b"image")?;
        publish(build.path(), dest.path(), &files)?;
        for path in files {
            assert_eq!(
                fs::read(dest.path().join(&path))?,
                fs::read(build.path().join(&path))?
            );
        }
        assert_eq!(fs::read(keep)?, b"shared");
        assert!(!dest.path().join("demo/asset-lock.json").exists());
        assert!(!dest.path().join("demo/pack").exists());
        Ok(())
    }

    #[test]
    fn invalid_hash_cannot_pass_verification() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let mut atlas = forma_assets::Atlas::default();
        atlas.stage_hud_archive(dir)?.publish()?;
        forma_assets::verify::directory(dir)?;
        fs::write(dir.join("forma.zip.sha1"), "0".repeat(40))?;
        assert!(
            forma_assets::verify::directory(dir)
                .unwrap_err()
                .to_string()
                .contains("hash mismatch")
        );
        Ok(())
    }
}
