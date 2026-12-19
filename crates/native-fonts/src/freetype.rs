//! Safe process boundary for FreeType. Only TTF imports need native tools.
//! Compile the fixed adapter once per import, never any resource-pack content.
use super::*;
use std::process::Command;

#[derive(Default)]
pub(super) struct FreeType(Option<tempfile::TempDir>);

fn location(variable: &str) -> Result<PathBuf> {
    let result = Command::new("pkg-config")
        .args([&format!("--variable={variable}"), "freetype2"])
        .output()
        .context("TTF import requires pkg-config and FreeType development files")?;
    let path = String::from_utf8(result.stdout)?;
    ensure!(
        result.status.success() && !path.trim().is_empty(),
        "pkg-config could not locate FreeType {variable}"
    );
    Ok(path.trim().into())
}

impl FreeType {
    fn build() -> Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("metrics.c");
        fs::write(&source, include_bytes!("freetype.c"))?;
        let library = location("libdir")?;
        let status = Command::new(std::env::var_os("CC").unwrap_or_else(|| "cc".into()))
            .arg(&source)
            .arg("-I")
            .arg(location("includedir")?.join("freetype2"))
            .arg("-L")
            .arg(&library)
            .arg(format!("-Wl,-rpath,{}", library.display()))
            .arg("-lfreetype")
            .arg("-o")
            .arg(dir.path().join("metrics"))
            .status()
            .context("TTF import requires a C compiler")?;
        ensure!(status.success(), "could not build FreeType metrics reader");
        Ok(dir)
    }

    pub(super) fn measure(
        &mut self,
        bytes: &[u8],
        ppem: u32,
        mut insert: impl FnMut(char, f32),
    ) -> Result<()> {
        let dir = match &self.0 {
            Some(dir) => dir,
            None => self.0.insert(Self::build()?),
        };
        let font = dir.path().join("input.ttf");
        fs::write(&font, bytes)?;
        let output = Command::new(dir.path().join("metrics"))
            .arg(font)
            .arg(ppem.to_string())
            .output()?;
        ensure!(
            output.status.success(),
            "FreeType rejected the font or a glyph ({})",
            output.status
        );
        for line in std::str::from_utf8(&output.stdout)?.lines() {
            let (code, width) = line.split_once(' ').context("invalid FreeType metric")?;
            if let Some(ch) = char::from_u32(code.parse()?) {
                insert(ch, width.parse::<i32>()? as f32 / 64.);
            }
        }
        Ok(())
    }
}
