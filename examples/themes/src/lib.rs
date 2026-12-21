//! Run with `cargo run -p forma-themes -- preview`.
//! Each preview player can switch the preset independently.
use forma::{
    drawing::{Image, ImageFit, ImageSpec},
    prelude::*,
    preview::Workbench,
};
use std::collections::BTreeSet;

#[derive(Clone, Default)]
struct MeterStyle {
    fill: Option<Color>,
    height: Option<u16>,
}

fn meter<'a>() -> View<'a, ()> {
    View::compose(|ctx| {
        let style = ctx.style::<MeterStyle>();
        Ok(ctx
            .node()
            .size(Size::Percent(65), style.height.unwrap_or(6))
            .rounded(3)
            .bg_rgb(ctx.theme.color(style.fill.unwrap_or(Color::Accent))))
    })
}

#[derive(Clone, Default)]
struct PresetName(&'static str);

fn palette<'a>() -> View<'a, ()> {
    View::compose(|ctx| {
        let name = ctx.style::<PresetName>().0;
        let swatch = |color| {
            View::compose(move |ctx| {
                Ok(ctx
                    .node()
                    .size(20, 20)
                    .rounded(5)
                    .bg_rgb(ctx.theme.color(color)))
            })
        };
        ctx.child(
            0,
            row([
                text(name),
                spacer(),
                swatch(Color::Accent),
                swatch(Color::Success),
                swatch(Color::Warning),
                swatch(Color::Error),
            ])
            .align(Align::Center)
            .gap(8),
        )
    })
}

const STRIPES: ImageRef = ImageRef::new("example:stripes", 8, 8);
/// A program with a shared model and per-player choices.
pub fn program() -> Program<BTreeSet<PlayerId>, ()> {
    let hover = Background::Image(ImageSpec::new(STRIPES).fit(ImageFit::Fill));
    let light = Theme::light()
        .with_style(PresetName("Daylight"))
        .with_motion_for(
            forma::model::MotionRole::Interaction,
            Motion::ease_out_ms(100),
        )
        .with_style(MeterStyle {
            fill: Some(Color::Success),
            height: Some(8),
        })
        .with_style(
            ButtonStyle::default()
                .hovered(PaintPatch::default().background(hover).foreground(0xffffff))
                .pressed(
                    PaintPatch::default()
                        .background(0x263043)
                        .foreground(0xffffff),
                ),
        );
    Program::<BTreeSet<PlayerId>, ()>::with_context(BTreeSet::new, |day, (), ctx| {
        if let Some(viewer) = ctx.viewer()
            && !day.remove(&viewer.player)
        {
            day.insert(viewer.player);
        }
    })
    .theme(Theme::dark().with_style(PresetName("Dark")))
    .theme_preset("day", light)
    .theme_for_viewer(|day, viewer| {
        if day.contains(&viewer.player) {
            ThemePreferences::preset("day")
        } else {
            ThemePreferences::default()
        }
    })
    .screen("theme", |_| {
        stack([card(
            column([
                text("Appearance").title(),
                palette(),
                meter(),
                button("Change theme")
                    .height(38)
                    .customize::<ButtonStyle>(|s| s.radius = Some(6))
                    .on_press(()),
            ])
            .gap(16),
        )
        .padding(20)
        .width(360)])
        .align(Align::Center)
        .justify(Align::Center)
    })
}

/// Register the texture used by the day preset.
///
/// # Errors
///
/// Reports invalid declarations or image data.
pub fn workbench() -> Result<Workbench, EngineError> {
    let pixels = (0..64)
        .flat_map(|i| {
            if (i + i / 8) % 4 == 0 {
                [32, 93, 109, 255]
            } else {
                [23, 72, 86, 255]
            }
        })
        .collect();
    Workbench::program("Themes", program())?.image(&STRIPES, Image::from_rgba(8, 8, pixels)?)
}

#[cfg(target_arch = "wasm32")]
forma::preview::export_wasm!(Workbench, workbench);
