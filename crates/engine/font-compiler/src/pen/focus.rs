//! Camera-independent focus marks for world panels. The same four corners
//! work at every control size. Only the bottom row needs a line offset.
use super::{FlatMetrics, Output};
use crate::GlyphStream;
use forma_assets::{DENSITY, Glyph, GlyphIndex, GlyphPlacement, GlyphTransaction, Ink};
use forma_model::{CursorIcon, CursorPalette, EngineError, Profile, Rect};
use std::sync::{Arc, LazyLock};

const SIDE: u16 = 12;
const STRIDE: u16 = FlatMetrics::World.stride();
/// A camera-independent focus frame and optional semantic badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldMarker {
    /// Visible control or hint bounds in panel coordinates.
    pub bounds: Rect,
    /// Semantic feedback. The center crosshair stays native.
    pub icon: Option<CursorIcon>,
    /// Theme used to tint the focus glyphs.
    pub palette: CursorPalette,
}

fn badge(icon: CursorIcon) -> Glyph {
    static BADGES: LazyLock<[Arc<[u8]>; CursorIcon::ALL.len()]> = LazyLock::new(|| {
        CursorIcon::ALL.map(|icon| forma_assets::cursor::badge(icon, SIDE * DENSITY).into())
    });
    Glyph {
        ink: Ink::Dense(Arc::clone(&BADGES[icon as usize])),
        width: SIDE,
        height: SIDE,
        placement: GlyphPlacement::Flat(0),
    }
}

fn corner(index: usize, top: u16) -> Glyph {
    static CORNERS: LazyLock<[Arc<[u8]>; 4]> = LazyLock::new(|| {
        std::array::from_fn(|corner| {
            let size = SIDE * DENSITY;
            let coord = |i: u16, flip| {
                let i = if flip { size - 1 - i } else { i };
                (f32::from(i) + 0.5) / f32::from(DENSITY)
            };
            let mut pixels = Vec::with_capacity(usize::from(size).pow(2));
            for row in 0..size {
                for column in 0..size {
                    let x = coord(column, corner & 1 != 0);
                    let y = coord(row, corner & 2 != 0);
                    // Distance from a quarter-circle with rounded endpoints.
                    let distance = if x > 10. {
                        (x - 10.).hypot(y - 2.)
                    } else if y > 10. {
                        (x - 2.).hypot(y - 10.)
                    } else {
                        ((x - 10.).hypot(y - 10.) - 8.).abs()
                    };
                    let coverage = ((1.5 - distance) * f32::from(DENSITY) + 0.5).clamp(0., 1.);
                    pixels.push((255. * coverage).round() as u8);
                }
            }
            pixels.into()
        })
    });
    Glyph {
        ink: Ink::Dense(Arc::clone(&CORNERS[index])),
        width: SIDE,
        height: SIDE,
        placement: GlyphPlacement::Flat(top),
    }
}

/// Register reusable corner glyphs for a world panel's focus indicator.
///
/// # Errors
///
/// Propagates atlas allocation and glyph validation failures.
pub fn compile_focus(atlas: &mut GlyphTransaction<'_>) -> Result<(), EngineError> {
    for icon in CursorIcon::ALL {
        if icon != CursorIcon::Arrow {
            atlas.intern(badge(icon))?;
        }
    }
    for side in 0..2 {
        atlas.intern(corner(side, 0))?;
        for top in 0..STRIDE {
            atlas.intern(corner(side + 2, top))?;
        }
    }
    Ok(())
}

/// Build the focus corner profile and glyph stream for a world target.
///
/// # Errors
///
/// Reports missing corner glyphs, invalid placement or exceeded rendering limits.
pub fn world_focus(
    index: &GlyphIndex,
    marker: WorldMarker,
) -> Result<(Profile, GlyphStream), EngineError> {
    let width = (marker.bounds.width.max(0) as u16).max(SIDE);
    let height = (marker.bounds.height.max(0) as u16).max(SIDE);
    let tint = match marker.palette {
        CursorPalette::Light => 0x75ffff,
        CursorPalette::Dark => 0x14395c,
        CursorPalette::HighContrast => 0xffff00,
    };
    let profile = Profile::new(width.saturating_add(SIDE), height.saturating_add(SIDE));
    let mut output = Output::new(profile);
    for (first, offset) in [(0, 0), (2, height % STRIDE)] {
        if first == 2 {
            output.seek(profile.width.into(), tint)?;
            for _ in 0..height / STRIDE {
                output.emit('\n', tint, -output.stream.advance)?;
            }
        }
        for (side, x) in [(first, 0), (first + 1, width)] {
            if side == 1
                && width >= 3 * SIDE
                && height >= 2 * SIDE
                && let Some(icon) = marker.icon.filter(|icon| *icon != CursorIcon::Arrow)
            {
                let (code, advance) = index.measure(&badge(icon))?;
                output.seek(i32::from(width - SIDE - 2), tint)?;
                output.emit(code, tint, advance)?;
            }
            let (code, advance) = index.measure(&corner(side, offset))?;
            output.seek(x.into(), tint)?;
            output.emit(code, tint, advance)?;
        }
    }
    Ok((profile, output.finish(profile.width.into())?))
}
