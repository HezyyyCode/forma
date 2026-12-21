use super::PANEL;
use forma::post::{Blur, ColorMatrix, Mask, Pass, PostEffect};

pub const FROST: PostEffect = PostEffect::new("studio:frost", |fx| {
    fx.source()
        .blur(Blur::new(5.).resolution(480, 270))
        .color(ColorMatrix::identity().saturation(0.6).brightness(1.25))
        .mask(Mask::rounded_rect(PANEL, 26.))
        .mix(0.85)
});

pub const FOCUS: PostEffect = PostEffect::new("studio:focus", |fx| {
    let soft = fx.source().blur(Blur::new(4.).resolution(320, 180));
    fx.pass(
        Pass::new("focus", include_str!("focus.fsh"))
            .input("World", fx.source())
            .input("Z", fx.depth())
            .linear("Soft", soft),
    )
});

pub const TRAIL: PostEffect = PostEffect::new("studio:trail", |fx| {
    let previous = fx.history();
    let echo = fx.pass(
        Pass::new("echo", include_str!("echo.fsh"))
            .clock()
            .input("World", fx.source())
            .linear("Previous", previous),
    );
    fx.remember(previous, echo);
    echo
});

/// Build all declared effects.
/// # Errors
/// Returns an error for an invalid program declaration.
#[cfg(not(target_arch = "wasm32"))]
pub fn project() -> Result<forma_tools::Project, forma::model::EngineError> {
    Ok(forma_tools::Project::workbench(super::workbench()?))
}
