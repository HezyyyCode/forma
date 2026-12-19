//! Regenerate the preview-only Unifont BMP bitmap.
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path};

const GLYPH_BYTES: usize = 32;
const BMP: usize = 1 << 16;

pub(super) fn prepare(input: &Path, root: &Path) -> Result<()> {
    let source =
        fs::read_to_string(input).with_context(|| format!("cannot read {}", input.display()))?;
    let (bitmap, widths) = parse(&source)?;
    ensure!(
        widths.iter().filter(|&&width| width == 16).count() >= 10_000
            && bitmap[0x4e2d * GLYPH_BYTES..0x4e2e * GLYPH_BYTES]
                .iter()
                .any(|&byte| byte != 0),
        "expected the complete BMP Unifont bitmap"
    );
    let bitmap_path = root.join("crates/preview/fonts/bitmap.deflate");
    // Different DEFLATE encoders can represent exactly the same bitmap.
    let current = fs::read(&bitmap_path).ok().and_then(|bytes| {
        miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes, bitmap.len()).ok()
    });
    if current.as_ref() != Some(&bitmap) {
        fs::write(
            bitmap_path,
            miniz_oxide::deflate::compress_to_vec(&bitmap, 9),
        )?;
    }
    Ok(())
}

fn parse(source: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut bitmap = vec![0; BMP * GLYPH_BYTES];
    let mut widths = vec![0; BMP];
    let mut glyphs = source.split("STARTCHAR ");
    let declared = glyphs
        .next()
        .and_then(|header| header.lines().find_map(|line| line.strip_prefix("CHARS ")))
        .map(str::parse::<usize>)
        .transpose()?;
    let mut count = 0;
    for glyph in glyphs {
        count += 1;
        let mut lines = glyph.lines();
        let encoding = lines
            .find_map(|line| line.strip_prefix("ENCODING "))
            .context("missing BDF encoding")?;
        let Ok(code) = u16::try_from(encoding.parse::<i32>()?) else {
            continue;
        };
        let code = usize::from(code);
        ensure!(widths[code] == 0, "duplicate glyph U+{code:04X}");
        let width = match lines.find(|line| line.starts_with("DWIDTH ")) {
            Some("DWIDTH 8 0") => 8,
            Some("DWIDTH 16 0") => 16,
            _ => anyhow::bail!("unsupported glyph width at U+{code:04X}"),
        };
        ensure!(
            matches!(lines.next(), Some("BBX 8 16 0 -2" | "BBX 16 16 0 -2"))
                && lines.next().is_some_and(|line| line.trim_end() == "BITMAP"),
            "invalid BDF bounds at U+{code:04X}"
        );
        widths[code] = width;
        let start = code * GLYPH_BYTES;
        for row in bitmap[start..start + GLYPH_BYTES].as_chunks_mut::<2>().0 {
            let hex = lines.next().context("truncated BDF bitmap")?;
            ensure!(
                hex.len() == usize::from(width / 4),
                "invalid row at U+{code:04X}"
            );
            let bits = u16::from_str_radix(hex, 16)? << (16 - width);
            row.copy_from_slice(&bits.to_be_bytes());
        }
        ensure!(
            lines.next() == Some("ENDCHAR"),
            "invalid glyph height at U+{code:04X}"
        );
    }
    if let Some(expected) = declared {
        ensure!(
            count == expected,
            "expected {expected} glyphs, found {count}"
        );
    }
    Ok((bitmap, widths))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph(code: u32, width: u8, hex: &str) -> String {
        format!(
            "STARTCHAR test\nENCODING {code}\nSWIDTH 500 0\nDWIDTH {width} 0\nBBX {width} 16 0 -2\nBITMAP\n{}ENDCHAR\n",
            format!("{hex}\n").repeat(16)
        )
    }

    #[test]
    fn packs_bitmap_rows_in_codepoint_order() -> Result<()> {
        let input = glyph(65535, 16, "1234")
            + &glyph(65, 8, "AB")
            + &glyph(65534, 16, "00FF")
            + &glyph(65536, 16, "FFFF");
        let (bitmap, widths) = parse(&input.replace('\n', "\r\n"))?;
        assert_eq!(&bitmap[65 * 32..66 * 32], [0xab, 0].repeat(16));
        assert_eq!(&bitmap[65535 * 32..], [0x12, 0x34].repeat(16));
        assert_eq!(widths[65535], 16);
        Ok(())
    }

    #[test]
    fn rejects_incomplete_input_before_replacing_outputs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("sample.bdf");
        fs::write(&input, glyph(65, 8, "00"))?;
        assert!(
            prepare(&input, dir.path())
                .unwrap_err()
                .to_string()
                .contains("complete BMP")
        );
        assert!(parse(&glyph(65, 8, "FF").replace("ENDCHAR", "")).is_err());
        Ok(())
    }
}
