//! Match a client archive to the exact bytes loaded by its consumers.
use crate::PackHash;
use sha1::{Digest, Sha1};
use std::{
    fs,
    io::{self, Read, Seek},
    path::Path,
};

/// Read the complete development release.
/// # Errors
/// Fails if the ZIP, its checksum and its companion index do not agree.
pub fn directory(dir: &Path) -> io::Result<(Vec<u8>, PackHash)> {
    let index = fs::read(dir.join("asset-lock.json"))?;
    let expected = fs::read_to_string(dir.join("forma.zip.sha1"))?
        .trim()
        .parse::<PackHash>()
        .map_err(io::Error::other)?;
    let actual = archive(&dir.join("forma.zip"), &index)?;
    if expected != actual {
        return Err(io::Error::other("pack hash mismatch"));
    }
    Ok((index, actual))
}
/// Verify the index marker and hash the same open archive.
/// # Errors
/// Reports missing, damaged or unrelated archives.
fn archive(path: &Path, index: &[u8]) -> io::Result<PackHash> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha1::new();
    let mut buffer = [0; 16384];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    file.rewind()?;
    let mut zip = zip::ZipArchive::new(file)?;
    let mut marker = String::new();
    zip.by_name("forma.index.sha1")?
        .take(41)
        .read_to_string(&mut marker)?;
    if marker != PackHash(Sha1::digest(index).into()).to_string() {
        return Err(io::Error::other("archive index mismatch"));
    }
    Ok(PackHash(hash.finalize().into()))
}
/// Check the role, schema and pack identity embedded by packaged!.
/// # Errors
/// Reports unreadable or mismatched libraries.
pub fn plugin(path: &Path, hash: PackHash, shared: bool) -> io::Result<()> {
    let role = if shared { "shared" } else { "indexed" };
    let marker = format!("forma:bundle/{hash}/{role}/index-{}/", crate::INDEX_VERSION);
    if fs::read(path)?
        .windows(marker.len())
        .any(|w| w == marker.as_bytes())
    {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "mismatched plugin {}, expected {role}, rebuild with `package`",
        path.display()
    )))
}

/// Check only the release directory. An unexpected library with a Forma
/// marker may belong to another deployment and is never removed automatically.
/// # Errors
/// Reports unplanned plugins or unreadable libraries before publication.
pub fn check_plugins(dir: &Path, expected: impl Fn(&Path) -> bool) -> io::Result<()> {
    let files = match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        r => r?,
    };
    for file in files {
        let path = file?.path();
        if !path.extension().is_some_and(|ext| {
            ["so", "dylib", "dll"]
                .iter()
                .any(|suffix| ext.eq_ignore_ascii_case(suffix))
        }) || expected(&path)
            || !path.is_file()
        {
            continue;
        }
        // Older releases advertised only the runtime service.
        let bytes = fs::read(&path)?;
        if [b"forma:bundle/".as_slice(), b"forma:runtime/v"]
            .iter()
            .any(|marker| bytes.windows(marker.len()).any(|w| w == *marker))
        {
            return Err(io::Error::other(format!(
                "unexpected Forma plugin {}, move it or choose a separate package directory",
                path.display()
            )));
        }
    }
    Ok(())
}
