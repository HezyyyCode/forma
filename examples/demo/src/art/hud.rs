//! Passive HUD elements sit directly over the world, including bright skies.
use forma::model::{Painter, Rect, Typography};

pub(crate) const INK: u32 = 0xf6f7f8;
pub(crate) const MUTED: u32 = 0xe2e4e6;
pub(crate) const SHADOW: u32 = 0x393d43;

pub(crate) fn shadow(area: Rect) -> Rect {
    Rect {
        top: area.top + 1,
        ..area
    }
}

pub(crate) fn label(p: &mut Painter<'_>, area: Rect, text: &str, color: u32, font: Typography) {
    p.text(shadow(area), text, SHADOW, font.clone());
    p.text(area, text, color, font);
}
