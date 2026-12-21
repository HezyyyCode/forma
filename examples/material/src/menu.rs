use crate::{
    art,
    model::{Msg, Page, ROUTES, State, app, route_order},
};
use forma::prelude::*;

fn label(s: &str, size: u16, weight: u16) -> View<'_, Msg> {
    text(s).typography(Typography {
        font: Font::baked(),
        size,
        weight,
        line_height: size + 5,
        ..Default::default()
    })
}

fn theme(dark: bool) -> Theme {
    let (theme, bg, panel, control, accent, ink, muted) = if dark {
        (
            Theme::dark(),
            0x201d29,
            0x2e2b39,
            0x403b50,
            0xd4beff,
            0xf9f2ff,
            0xcfc6dc,
        )
    } else {
        (
            Theme::light(),
            0xf3effa,
            0xfffbff,
            0xe9e2f6,
            0x6541ac,
            0x252034,
            0x665e75,
        )
    };
    theme
        .with_font(Font::baked())
        .with_color(Color::Background, bg)
        .with_color(Color::Surface, panel)
        .with_color(Color::Control, control)
        .with_color(Color::Accent, accent)
        .with_color(Color::Text, ink)
        .with_color(Color::Muted, muted)
        .with_color(Color::OnAccent, if dark { 0x321360 } else { 0xffffff })
        .with_style(ButtonStyle::default().radius(22).padding(Insets::xy(20, 7)))
        .with_style(MenuItemStyle {
            item: ChoiceItemStyle {
                radius: Some(23),
                padding: Some(Insets::xy(16, 6)),
                ..Default::default()
            },
        })
        .with_style(SegmentedControlStyle {
            radius: Some(18),
            item: ChoiceItemStyle {
                radius: Some(16),
                ..Default::default()
            },
            ..Default::default()
        })
        .with_style(SwitchStyle {
            track_size: Some([44, 26]),
            inset: Some(4),
            ..Default::default()
        })
        .with_style(CheckboxStyle {
            size: Some(21),
            radius: Some(5),
            ..Default::default()
        })
}

fn rail_icon(page: Page, selected: bool) -> View<'static, Msg> {
    View::compose(move |ctx| {
        let (ink, surface) = if selected {
            (Color::OnAccent, Color::Accent)
        } else {
            (Color::Accent, Color::Background)
        };
        let color = ctx.theme.color(ink);
        let surface = ctx.theme.color(surface);
        Ok(ctx.node().draw(|p| match page {
            Page::Explore => {
                p.circle([10., 10.], 9., color);
                p.circle([10., 10.], 6.5, surface);
                p.circle([12., 8.], 3., color);
            }
            Page::Saved => {
                use forma::drawing::{Fill, Path};
                let mut mark = Path::builder();
                mark.move_to(3., 1.)
                    .line_to(17., 1.)
                    .line_to(17., 19.)
                    .line_to(10., 14.)
                    .line_to(3., 19.)
                    .close();
                p.fill_path(
                    Rect::new(0, 0, 20, 20),
                    std::sync::Arc::new(mark.build()),
                    Fill::solid(color),
                );
            }
            Page::Settings => {
                for (x, y) in [(6, 3), (14, 10), (8, 17)] {
                    p.rounded(Rect::new(1, y - 1, 18, 2), 1, color);
                    p.circle([x as f32, y as f32], 3., color);
                }
            }
        }))
    })
    .size(20, 20)
}

fn rail(s: &State) -> View<'static, Msg> {
    let entry = |page, title: &'static str| {
        let selected = s.page == page;
        let item = menu_item(
            row([rail_icon(page, selected), label(title, 16, 600)])
                .align(Align::Center)
                .gap(12),
        )
        .size(164, 46)
        .label(title);
        (page, item)
    };
    column([
        label("Wayfinder", 23, 750)
            .foreground(Color::Accent)
            .height(64),
        choice_group(
            ChoiceRole::MenuItem,
            [
                entry(Page::Explore, "Explore"),
                entry(Page::Saved, "Saved"),
                entry(Page::Settings, "Settings"),
            ],
            s.page,
            Msg::Page,
        )
        .key("pages")
        .gap(8),
        spacer(),
        button("Resume game")
            .primary()
            .size(164, 46)
            .on_press(Msg::Resume),
    ])
    .size(164, 434)
    .gap(8)
}

fn hero(s: &State) -> View<'static, Msg> {
    let (name, terrain, time) = ROUTES[s.route];
    let saved = s.saved[s.route];
    let action = toggleable(
        ToggleRole::Toggle,
        button(if saved {
            "Remove from saved"
        } else {
            "Save trail"
        }),
        saved,
        Msg::Save,
    )
    .height(38)
    .width(if saved { 194 } else { 122 })
    .customize::<ButtonStyle>(move |style| {
        style.body = PartStyle::default()
            .base(
                PaintPatch::default()
                    .background(if saved { Color::Accent } else { Color::Surface })
                    .foreground(if saved {
                        Color::OnAccent
                    } else {
                        Color::Accent
                    }),
            )
            .hovered(PaintPatch::default().mix_background(Color::Accent, 14))
            .pressed(PaintPatch::default().mix_background(Color::Text, 18));
    });
    stack([
        image(art::RIDGE).size(360, 202).at(300, 0),
        column([
            label("SELECTED TRAIL", 12, 700).foreground(Color::Accent),
            label(name, 30, 750),
            row([label(terrain, 15, 500), label(time, 15, 600)])
                .gap(14)
                .foreground(Color::Muted),
            action,
        ])
        .gap(11)
        .at(26, 22)
        .width(286),
    ])
    .size(660, 202)
    .background(Color::Control)
    .radius(30)
}

fn routes(s: &State) -> View<'_, Msg> {
    let mut entries = route_order(s)
        .map(|i| {
            let (title, detail, time) = ROUTES[i];
            let item = menu_item(
                row([
                    label(title, 16, 650).width(202),
                    label(detail, 14, 450).width(224),
                    label(time, 14, 600),
                ])
                .align(Align::Center),
            )
            .label(title)
            .size(660, 41);
            (i, item)
        })
        .peekable();
    let trails = if entries.peek().is_none() {
        label("Save a trail from Explore to find it here.", 16, 500).height(42)
    } else {
        choice_group(ChoiceRole::MenuItem, entries, s.route, Msg::Route).gap(3)
    };
    let sort = segmented_control(
        [
            (false, label("Featured", 13, 600)),
            (true, label("Shortest", 13, 600)),
        ],
        s.shortest,
        Msg::Shortest,
    )
    .key("sort");
    column([
        row([
            label(
                if s.page == Page::Saved {
                    "Saved trails"
                } else {
                    "All trails"
                },
                21,
                700,
            ),
            spacer(),
            sort,
        ])
        .align(Align::Center)
        .width(660),
        trails,
    ])
    .gap(10)
    .width(660)
}

fn confirmation() -> View<'static, Msg> {
    modal(
        column([
            label("Reset settings?", 24, 700),
            label("Your saved trails will stay here.", 15, 400),
            row([
                button("Cancel").on_press(Msg::Confirm(false)).autofocus(),
                button("Reset").tone(Tone::Danger).on_press(Msg::Reset),
            ])
            .justify(Align::End)
            .gap(12),
        ])
        .padding(28)
        .gap(18)
        .width(354)
        .background(Color::Surface)
        .radius(28),
    )
}

fn view(s: &State) -> View<'_, Msg> {
    let body = match s.page {
        Page::Explore => column([hero(s), routes(s)]).gap(22),
        Page::Saved => routes(s),
        Page::Settings => column([label("Settings", 30, 750), settings(s)]).gap(28),
    };
    let surface = stack([body.at(26, 24)])
        .size(712, 480)
        .radius(36)
        .background(Color::Surface);
    let mut content = vec![rail(s).at(30, 52), surface.at(218, 30)];
    if s.confirming {
        content.push(confirmation());
    }
    stack(content)
        .size(960, 540)
        .background(Color::Background)
        .key("expedition")
}

pub fn program() -> Result<Program<State, Msg>, EngineError> {
    Ok(app()
        .theme(theme(false))
        .theme_preset("dark", theme(true))
        .theme_for_viewer(|s, _| ThemePreferences {
            preset: s.dark.then(|| "dark".into()),
            accessibility: Accessibility {
                reduced_motion: s.reduced,
                high_contrast: s.contrast,
            },
            ..Default::default()
        })
        .screen("menu", view))
}

fn settings(s: &State) -> View<'static, Msg> {
    let volume = slider(0..=100, s.volume, Msg::Volume)
        .width(246)
        .label("Music volume")
        .customize::<SliderStyle>(|style| {
            style.height = Some(7);
            style.hit_height = Some(35);
            style.track_radius = Some(4);
            style.thumb_size = Some([18, 18]);
            style.thumb =
                Some(PartStyle::default().base(PaintPatch::default().background(Color::Accent)));
        });
    column([
        switch("Dark theme", s.dark, Msg::Dark).height(34),
        switch("Reduce motion", s.reduced, Msg::Reduced).height(34),
        checkbox("High contrast", s.contrast, Msg::Contrast).height(34),
        row([label("Music", 15, 600), volume])
            .align(Align::Center)
            .gap(22),
        button("Reset settings")
            .on_press(Msg::Confirm(true))
            .height(38),
    ])
    .gap(10)
    .width(358)
    .key("settings")
}
