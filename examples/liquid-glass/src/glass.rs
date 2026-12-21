//! Logical HUD coordinates shared by the menu and the world post effect.
use forma::prelude::{ImageRef, Rect};

#[derive(Clone, Copy)]
pub struct Pane {
    name: &'static str,
    pub rect: Rect,
    pub radius: u16,
}

impl Pane {
    pub fn tint(self) -> ImageRef {
        let side = self.radius * 2 + 1;
        ImageRef::new(self.name, side, side)
    }
}

pub const TOOLBAR: Pane = Pane {
    name: "expedition:toolbar",
    rect: Rect::new(288, 30, 384, 58),
    radius: 29,
};
pub const PANEL: Pane = Pane {
    name: "expedition:panel",
    rect: Rect::new(199, 108, 562, 328),
    radius: 38,
};
pub const RESUME: Pane = Pane {
    name: "expedition:resume",
    rect: Rect::new(376, 456, 208, 54),
    radius: 27,
};
pub const PANES: [Pane; 3] = [TOOLBAR, PANEL, RESUME];

/// All three panes sample one blurred scene. The HUD supplies the sharp rims.
pub const GLASS: forma::post::PostEffect = forma::post::PostEffect::new("expedition:glass", |fx| {
    use forma::post::{Blur, Mask, Pass};
    let mask = PANES.into_iter().fold(Mask::default(), |mask, pane| {
        mask.union(pane.rect, pane.radius.into())
    });
    let soft = fx.source().blur(Blur::new(3.230_769).resolution(480, 270));
    fx.pass(
        Pass::new("glass", include_str!("glass.fsh"))
            .linear("In", fx.source())
            .linear("Blur", soft)
            .regions(mask),
    )
});
