use crate::{CANVAS_HEIGHT, CANVAS_WIDTH};
use forma_model::{EngineError, Node, Position, Size};

pub use forma_model::Anchor;
/// Placement of a passive layer relative to the HUD viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HudPlacement {
    /// Reference point on the viewport.
    pub anchor: Anchor,
    /// Distance from anchored edges in logical pixels.
    pub margin: u16,
    /// Signed horizontal and vertical displacement from the anchored position.
    pub offset: [i16; 2],
}

impl HudPlacement {
    /// Use the same local constraints for preparation, replay and preview.
    ///
    /// # Errors
    ///
    /// Rejects unsupported HUD behavior and dimensions that do not fit inside the
    /// margins.
    pub fn place<A>(self, mut view: Node<A>) -> Result<Node<A>, EngineError> {
        forma_model::Capabilities::HUD.validate(&view)?;
        let axis = |size: Size, extent: u16, edge: i32, offset: i16| {
            let inset = i32::from(self.margin);
            let span = i32::from(extent) - inset * 2;
            let length = match size {
                Size::Px(value) => i32::from(value),
                Size::BasisPoints(value) => {
                    ((i64::from(span) * i64::from(value.min(10000)) + 5000) / 10000) as i32
                }
                Size::Percent(value) => span * i32::from(value) / 100,
                _ => span,
            };
            if length < 1 || span < length {
                return Err(EngineError::Layout("HUD exceeds screen bounds".into()));
            }
            let start = inset + (span - length) * (edge + 1) / 2 + i32::from(offset);
            Ok((
                start.clamp(i16::MIN.into(), i16::MAX.into()) as i16,
                Size::Px(length as u16),
            ))
        };
        let [x, y] = self.anchor.axes();
        view.style.viewport_anchor = self.anchor;
        let (left, width) = axis(view.style.width, CANVAS_WIDTH, x, self.offset[0])?;
        let (top, height) = axis(view.style.height, CANVAS_HEIGHT, y, self.offset[1])?;
        view.style.position = Position::Fixed(left, top);
        view.style.width = width;
        view.style.height = height;
        // A fixed child contributes no intrinsic size when nested in another stack.
        Ok(Node::stack("forma/hud")
            .size(CANVAS_WIDTH, CANVAS_HEIGHT)
            .child(view))
    }
}

#[cfg(test)]
mod native_tests {
    use super::*;
    use forma_assets::positioning::{self, BANK_GAP, BANK_ROWS, STRIDE};
    #[test]
    fn every_hud_bank_retains_half_pixel_advances_and_decodes_every_row() {
        for anchor in [
            Anchor::Center,
            Anchor::TopLeft,
            Anchor::TopRight,
            Anchor::BottomLeft,
            Anchor::BottomRight,
            Anchor::Top,
            Anchor::Bottom,
            Anchor::Left,
            Anchor::Right,
        ] {
            for y in -255..i32::from(CANVAS_HEIGHT) {
                for x in [-255, 0, i32::from(CANVAS_WIDTH) - 1] {
                    let pos = positioning::encode(x, y).unwrap() + crate::viewport_offset(anchor);
                    let pen = pos as f32;
                    assert_eq!((pen + 9.5) - pen, 9.5);
                    let row = pos.div_euclid(STRIDE);
                    let bank = if row > 0 {
                        4 - (BANK_GAP - row - 9).div_euclid(BANK_ROWS)
                    } else {
                        (-row - 9).div_euclid(BANK_ROWS)
                    };
                    assert_eq!(bank, anchor as i32);
                    let local = if row > 0 {
                        row - (bank - 4) * BANK_ROWS - BANK_GAP
                    } else {
                        row + bank * BANK_ROWS
                    };
                    assert_eq!(-local - positioning::ORIGIN_Y, y);
                }
            }
        }
    }
}
