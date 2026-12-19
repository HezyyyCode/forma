use crate::{EngineError, Rect};
use serde::{Deserialize, Serialize};

/// Number of high-resolution samples per logical pixel along each axis.
pub const DENSITY: u16 = 3;
/// Logical width of the HUD canvas.
pub const CANVAS_WIDTH: u16 = 960;
/// Logical height of the HUD canvas.
pub const CANVAS_HEIGHT: u16 = 540;

/// Limits applied to the glyph stream and its encoded component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderBudget {
    /// Maximum number of glyphs.
    pub glyphs: usize,
    /// Maximum encoded component size in bytes.
    pub component_bytes: usize,
}

impl Default for RenderBudget {
    fn default() -> Self {
        Self {
            glyphs: 8192,
            component_bytes: 24 * 1024,
        }
    }
}

/// Logical surface dimensions and rendering limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// Available width in logical pixels.
    pub width: u16,
    /// Available height in logical pixels.
    pub height: u16,
    /// Line width used for client text wrapping.
    pub line_width: u16,
    /// Resource limits applied to the rendered output.
    pub budget: RenderBudget,
}

impl Profile {
    /// Create a surface with the default budget and one extra pixel of line width.
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            width,
            height,
            line_width: width.saturating_add(1),
            budget: RenderBudget::default(),
        }
    }
    /// Resize the surface and its default line width while keeping the render budget.
    #[must_use]
    pub fn size(self, width: u16, height: u16) -> Self {
        Self {
            budget: self.budget,
            ..Self::new(width, height)
        }
    }

    /// Return the full surface rectangle starting at the origin.
    pub fn bounds(self) -> Rect {
        Rect::new(0, 0, self.width.into(), self.height.into())
    }
    /// Check one measured quantity against an inclusive limit.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Budget`] with the supplied name and counts on overflow.
    pub fn check_budget(
        self,
        kind: &'static str,
        actual: usize,
        limit: usize,
    ) -> Result<(), EngineError> {
        if actual > limit {
            return Err(EngineError::Budget {
                kind,
                actual,
                limit,
            });
        }
        Ok(())
    }
}
