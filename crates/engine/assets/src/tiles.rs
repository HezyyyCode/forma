//! Procedural rectangles have stable identities independent of custom glyph allocation.
use crate::{Glyph, GlyphPlacement, Ink, MaterialId, Sample};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Permitted dimensions of a procedural rectangle.
pub const TILE_SIZES: [u16; 5] = [1, 4, 16, 64, 256];
const BASE: u32 = 0xf0000;
/// Complete sampling capability requested by a surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SamplingTarget {
    /// Nine dialog line offsets.
    Dialog,
    /// Ten world display offsets.
    World,
    /// One registered HUD material.
    Hud(MaterialId),
}
#[derive(Debug, Clone, Copy)]
pub(crate) struct TileKey(u16);
impl TileKey {
    pub fn from_glyph(g: &Glyph) -> Option<Self> {
        let slot = match g.placement {
            GlyphPlacement::Flat(top @ 0..10) => top,
            GlyphPlacement::Hud(m) => 10 + u16::from(m.raw()),
            GlyphPlacement::Flat(_) => return None,
        };
        let coverage = match g.ink {
            Ink::Solid => 3,
            Ink::Coverage(64) => 0,
            Ink::Coverage(128) => 1,
            Ink::Coverage(192) => 2,
            _ => return None,
        };
        let dim = |v| TILE_SIZES.iter().position(|&x| x == v).map(|x| x as u16);
        Some(Self(
            slot * 100 + coverage * 25 + dim(g.width)? * 5 + dim(g.height)?,
        ))
    }
    pub fn code(self) -> char {
        char::from_u32(BASE + u32::from(self.0)).unwrap_or(char::REPLACEMENT_CHARACTER)
    }
    fn decode(code: char) -> Option<Glyph> {
        let id = u32::from(code).checked_sub(BASE)? as usize;
        let placement = match id / 100 {
            n @ 0..10 => GlyphPlacement::Flat(n as u16),
            n => GlyphPlacement::Hud(MaterialId::try_from(n - 10).ok()?),
        };
        Some(Glyph {
            placement,
            width: TILE_SIZES[id / 5 % 5],
            height: TILE_SIZES[id % 5],
            ink: match id / 25 % 4 {
                3 => Ink::Solid,
                n => Ink::Coverage((n as u8 + 1) * 64),
            },
        })
    }
}
#[derive(Default, Clone, Debug)]
pub(super) struct TileCatalog {
    pub entries: BTreeMap<char, (Glyph, Sample)>,
    pub order: Vec<char>,
}
impl TileCatalog {
    pub fn insert(&mut self, code: char) -> bool {
        let Some(g) = TileKey::decode(code) else {
            return false;
        };
        if self.entries.contains_key(&code) {
            return false;
        }
        let uniform = match g.ink {
            Ink::Coverage(a) => Some(a),
            _ => Some(255),
        };
        self.entries.insert(
            code,
            (
                g.clone(),
                Sample {
                    width: g.width,
                    height: g.height,
                    solid: g.ink == Ink::Solid,
                    uniform,
                    pixels: None,
                },
            ),
        );
        self.order.push(code);
        true
    }
    pub fn truncate(&mut self, len: usize) {
        for c in self.order.drain(len..) {
            self.entries.remove(&c);
        }
    }
}
/// Rectangle shapes needed by a drawing operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileSet {
    /// Single-row spans with all four coverage levels.
    Strips,
    /// Opaque fills at every tile size.
    Opaque,
    /// All rectangle dimensions and coverage levels.
    Full,
}
impl TileSet {
    pub(crate) fn glyphs(self, placement: GlyphPlacement) -> impl Iterator<Item = Glyph> {
        let heights: &[u16] = if self == Self::Strips {
            &[1]
        } else {
            &TILE_SIZES
        };
        heights.iter().copied().flat_map(move |height| {
            TILE_SIZES.into_iter().flat_map(move |width| {
                [
                    Ink::Solid,
                    Ink::Coverage(64),
                    Ink::Coverage(128),
                    Ink::Coverage(192),
                ]
                .into_iter()
                .take(if self == Self::Opaque { 1 } else { 4 })
                .map(move |ink| Glyph {
                    ink,
                    width,
                    height,
                    placement,
                })
            })
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_rectangle_has_a_unique_code() {
        for id in 0..7200 {
            let code = char::from_u32(BASE + id).unwrap();
            let glyph = TileKey::decode(code).unwrap();
            assert_eq!(TileKey::from_glyph(&glyph).unwrap().code(), code);
        }
        assert!(TileKey::decode(char::from_u32(BASE + 7200).unwrap()).is_none());
    }
}
