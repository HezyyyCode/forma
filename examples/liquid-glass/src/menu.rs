use crate::{
    art, glass,
    model::{Msg, Page, ROUTES, State, app, route_order},
};
use forma::prelude::*;

fn label(s: &str, size: u16, weight: u16) -> View<'_, Msg> {
    text(s).typography(Typography {
        font: Font::baked(),
        size,
        weight,
        line_height: size + 4,
        ..Default::default()
    })
}

fn artwork(asset: impl Into<ImageSpec>) -> Background {
    Background::Image(asset.into().fit(ImageFit::Fill))
}

fn icon(asset: ImageRef, size: u16) -> View<'static, Msg> {
    image(asset).size(size, size)
}

fn wash(alpha: u8) -> PaintPatch {
    PaintPatch::default().background(Rgba::rgba(0xffffff, alpha))
}

fn handle(opaque: bool) -> PartStyle {
    let part = PartStyle::default().base(PaintPatch::default().background(artwork(art::HANDLE)));
    if opaque {
        part
    } else {
        part.pressed(PaintPatch::default().background(artwork(art::LENS)))
    }
}

fn theme(opaque: bool) -> Result<Theme, EngineError> {
    Ok(Theme::dark()
        .with_font(Font::baked())
        .with_motion_for(
            MotionRole::State,
            Motion::new().duration_ms(310).easing(Easing::EaseInOut),
        )
        .with_color(Color::Surface, 0x172939)
        .with_color(Color::Control, 0x304962)
        .with_color(Color::Accent, 0xa3e1ff)
        .with_color(Color::OnAccent, 0x082234)
        .with_color(Color::Text, 0xffffff)
        .with_color(Color::Muted, 0xd6e7f5)
        .with_style(ButtonStyle {
            body: PartStyle::default()
                .base(wash(if opaque { 45 } else { 34 }).foreground(Color::Text))
                .hovered(wash(69))
                .pressed(wash(102)),
            radius: Some(24),
            ..Default::default()
        })
        .with_style(SliderStyle {
            track: PartStyle::default().base(wash(66)),
            fill: PartStyle::default().base(PaintPatch::default().background(0x319aff)),
            thumb: Some(handle(opaque)),
            thumb_size: Some([40, 30]),
            height: Some(7),
            hit_height: Some(40),
            ..Default::default()
        })
        .with_style(TabsStyle {
            track: wash(0),
            indicator: PaintPatch::default()
                .background(if opaque {
                    Background::solid(0x505054)
                } else {
                    artwork(PixelSheet::new(art::tab(), 1, art::FRAMES).travel()?)
                })
                .border(0, Rgba::rgb(0)),
            item: ChoiceItemStyle {
                body: PartStyle::default()
                    .hovered(wash(14))
                    .pressed(wash(33))
                    .focused(PaintPatch::default().background(artwork(art::tab_focus()))),
                radius: Some(24),
                padding: Some(Insets::xy(6, 13)),
                ..Default::default()
            },
            gap: Some(2),
            inset: Some(0),
            radius: Some(24),
        })
        .with_style(MenuItemStyle {
            item: ChoiceItemStyle {
                radius: Some(16),
                padding: Some(Insets::xy(12, 4)),
                selected: PartStyle::default().base(
                    PaintPatch::default()
                        .background(artwork(art::SELECTION))
                        .foreground(Color::Text),
                ),
                ..Default::default()
            },
        }))
}

fn surface(pane: glass::Pane, body: View<'_, Msg>, solid: bool) -> View<'_, Msg> {
    let rect = pane.rect;
    let surface = stack([body])
        .size(rect.width as u16, rect.height as u16)
        .at(rect.left as i16, rect.top as i16)
        .align(Align::Center)
        .justify(Align::Center);
    if solid {
        surface
            .radius(pane.radius)
            .background(0x08182d)
            .border(1, Rgba::rgb(0x92a0ad))
    } else {
        surface.background(artwork(
            PixelImage::new(pane.tint()).nine_slice(Insets::all(pane.radius)),
        ))
    }
}

fn routes(s: &State) -> View<'_, Msg> {
    let mut entries = route_order(s)
        .map(|i| {
            let (name, terrain, time) = ROUTES[i];
            let tint = [0xffbf98, 0x90dbff, 0x99e2c5][i];
            let mark =
                stack([image(ImageSpec::new(art::TRAILS[i].clone()).tint(0x152739)).size(21, 21)])
                    .size(34, 34)
                    .radius(17)
                    .background(tint)
                    .align(Align::Center)
                    .justify(Align::Center);
            let selected = if s.route == i {
                icon(art::CHECK, 18)
            } else {
                stack([]).size(18, 18)
            };
            let item = menu_item(
                row([
                    mark,
                    column([
                        label(name, 16, 650),
                        label(terrain, 13, 450).foreground(Color::Muted),
                    ]),
                    spacer(),
                    label(time, 14, 500),
                    selected,
                ])
                .width(470)
                .align(Align::Center)
                .gap(13),
            )
            .label(name)
            .size(494, 54);
            (i, item)
        })
        .peekable();
    let trails = if entries.peek().is_none() {
        column([label("Save a trail from Explore to see it here.", 16, 500).height(95)])
    } else {
        choice_group(ChoiceRole::MenuItem, entries, s.route, Msg::Route).gap(2)
    };
    let title = if s.page == Page::Saved {
        "Saved trails"
    } else {
        "Choose a trail"
    };
    let saved = s.saved[s.route];
    let action = if saved { "Unsave" } else { "Save trail" };
    let save = toggle_button(
        row([
            icon(if saved { art::CHECK } else { art::BOOKMARK }, 16),
            label(action, 15, 600),
        ])
        .align(Align::Center)
        .gap(6),
        saved,
        Msg::Save,
    )
    .label(action);
    column([
        row([
            label(title, 29, 700),
            spacer(),
            glass_switch(
                "Shortest first",
                label("Shortest first", 15, 550),
                s.shortest,
                Msg::Shortest,
                solid_panes(s),
            )
            .height(42),
        ])
        .width(494)
        .align(Align::Center),
        trails.height(166),
        row([
            label(ROUTES[s.route].0, 15, 500).foreground(Color::Muted),
            spacer(),
            save.height(36).radius(18),
        ])
        .width(494)
        .align(Align::Center),
    ])
    .gap(14)
}

fn glass_switch(
    name: &'static str,
    caption: View<'static, Msg>,
    checked: bool,
    change: fn(bool) -> Msg,
    solid: bool,
) -> View<'static, Msg> {
    // The handle has room to rise above the rail inside a fixed hit target.
    let content = View::compose(move |ctx| {
        use forma::model::Node;
        let checked = ctx.control.checked;
        let track = if checked {
            Rgba::rgb(0x34c759)
        } else {
            Rgba::rgb(0x65738b)
        };
        let timing = ctx.theme.motion_for(MotionRole::State);
        let x = if checked != ctx.i18n.direction().is_rtl() {
            22
        } else {
            0
        };
        let rail = Node::new(ctx.id.part("rail").to_string())
            .at(6, 6)
            .size(62, 30)
            .rounded(15)
            .bg(track);
        let knob = Node::new(ctx.id.part("thumb").to_string())
            .size(52, 42)
            .with_layer(|layer| {
                layer.snap_translation = true;
                layer.transform = Affine2::translation(x, 0);
            });
        let (rail, knob) = match timing {
            Some(timing) => (rail.transition(timing), knob.transition(timing)),
            None => (rail, knob),
        };
        let sheet = PixelSheet::new(art::KNOB, 1, art::FRAMES);
        let knob = if solid {
            knob.background(artwork(sheet.frame(0)?))
        } else {
            let base = if timing.is_some() {
                sheet.travel()?
            } else {
                sheet.frame(0)?
            };
            let held = sheet.frame(usize::from(art::FRAMES - 1))?;
            PartStyle::default()
                .pressed(PaintPatch::default().background(artwork(held)))
                .apply(ctx, knob.background(artwork(base)))
        };
        let indicator = Node::stack(ctx.id.part("indicator").to_string())
            .size(74, 42)
            .children([rail, knob]);
        Ok(ctx
            .node()
            .layout(forma::drawing::Layout::Row)
            .gap(4)
            .align(Align::Center)
            .children([ctx.child(0, caption)?, indicator]))
    });
    toggleable(ToggleRole::Switch, content, checked, change).label(name)
}

fn settings(s: &State) -> View<'static, Msg> {
    let option = |name, checked, change| {
        glass_switch(
            name,
            label(name, 17, 500).width(408),
            checked,
            change,
            solid_panes(s),
        )
        .height(42)
    };
    column([
        row([
            label("Settings", 29, 700),
            spacer(),
            button(label("Reset settings", 14, 600))
                .height(36)
                .on_press(Msg::Confirm(true)),
        ])
        .align(Align::Center)
        .width(486),
        option(
            "Reduce transparency",
            s.reduce_transparency,
            Msg::ReduceTransparency,
        ),
        option("Reduce motion", s.reduced, Msg::Reduced),
        option("High contrast", s.contrast, Msg::Contrast),
        row([
            label("Music", 17, 500),
            spacer(),
            slider(0..=100, s.volume, Msg::Volume)
                .label("Music volume")
                .width(345),
        ])
        .align(Align::Center)
        .width(486),
    ])
    .gap(13)
    .key("settings")
}

fn solid_panes(state: &State) -> bool {
    state.reduce_transparency || state.contrast
}

fn confirmation() -> View<'static, Msg> {
    modal(
        column([
            label("Reset settings?", 19, 700),
            label("Your saved trails will stay here.", 14, 450).foreground(Color::Muted),
            row([
                button("Cancel")
                    .width(132)
                    .on_press(Msg::Confirm(false))
                    .autofocus(),
                button("Reset")
                    .width(132)
                    .tone(Tone::Danger)
                    .on_press(Msg::Reset),
            ])
            .gap(8),
        ])
        .align(Align::Center)
        .padding(22)
        .gap(12)
        .background(Color::Surface)
        .radius(32),
    )
    .theme_with(|theme| theme.with_motion_for(MotionRole::Presentation, Motion::immediate()))
}

fn view(s: &State) -> View<'_, Msg> {
    let solid = solid_panes(s);
    let tab = |symbol, title: &'static str| {
        row([icon(symbol, 19), label(title, 15, 600)])
            .gap(7)
            .align(Align::Center)
            .justify(Align::Center)
            .size(110, 22)
            .label(title)
    };
    let navigation = tabs(
        [
            (Page::Explore, tab(art::COMPASS, "Explore")),
            (Page::Saved, tab(art::BOOKMARK, "Saved")),
            (Page::Settings, tab(art::ADJUST, "Settings")),
        ],
        s.page,
        Msg::Page,
    )
    .key("navigation");
    let content = if s.page == Page::Settings {
        settings(s)
    } else {
        routes(s)
    };
    let resume = button(
        row([icon(art::PLAY, 16), label("Resume game", 17, 650)])
            .align(Align::Center)
            .gap(9),
    )
    .label("Resume game")
    .customize::<ButtonStyle>(|style| {
        style.variant = Some(ButtonVariant::Text);
        style.body = style.body.clone().base(wash(0));
    })
    .foreground(Color::Text)
    .size(198, 44)
    .on_press(Msg::Resume);
    let mut layers = vec![
        surface(glass::TOOLBAR, navigation, solid).key("toolbar"),
        surface(glass::PANEL, content, solid).key("panel"),
        surface(glass::RESUME, resume, solid).key("resume"),
    ];
    if s.confirming {
        layers.push(confirmation());
    }
    stack(layers).size(960, 540).key("expedition")
}

pub fn program() -> Result<Program<State, Msg>, EngineError> {
    let menu = ScreenSpec::new("menu").post_effect_if(glass::GLASS, |state, _| !solid_panes(state));
    Ok(app()
        .theme(theme(false)?)
        .theme_preset("opaque", theme(true)?)
        .theme_for_viewer(|s, _| ThemePreferences {
            preset: solid_panes(s).then(|| "opaque".into()),
            accessibility: Accessibility {
                reduced_motion: s.reduced,
                high_contrast: s.contrast,
            },
            ..Default::default()
        })
        .screen(menu, view))
}

#[test]
fn glass_is_scoped_to_the_menu_and_respects_each_preference() {
    let app = program().unwrap();
    let screen = app.surface("menu").unwrap();
    for reduce_transparency in [false, true] {
        for contrast in [false, true] {
            for reduced in [false, true] {
                let state = State {
                    reduce_transparency,
                    contrast,
                    reduced,
                    ..State::default()
                };
                let expected = if reduce_transparency || contrast {
                    None
                } else {
                    Some("expedition:glass")
                };
                let effects = screen.post_effects(
                    &state,
                    ScreenContext {
                        viewer: Viewer {
                            player: PlayerId(1),
                            connection: ConnectionId(1),
                        },
                        preferences: &ThemePreferences::default(),
                        accessibility: app.appearance().accessibility(),
                    },
                );
                assert_eq!(
                    effects.as_slice().first().map(PostEffectId::as_str),
                    expected
                );
            }
        }
    }
}

#[test]
fn switch_artwork_follows_the_effective_value_and_state_timing() {
    use forma::model::Response;
    for animated in [true, false] {
        let mut theme = theme(false).unwrap();
        if !animated {
            theme = theme.with_motion_for(MotionRole::State, Motion::immediate());
        }
        let view = glass_switch("Audio", text("Audio"), false, Msg::Reduced, false)
            .checked(true)
            .resolve(&theme)
            .unwrap();
        let root = view.tree();
        assert_eq!(root.role, Role::Switch);
        assert!(root.state.checked);
        let parts = &root.children[1].children;
        assert_eq!(
            parts[0].style.appearance.background,
            Some(Background::solid(0x34c759))
        );
        assert_eq!(
            parts[1].layer.as_ref().unwrap().transform,
            Affine2::translation(22, 0)
        );
        for part in parts {
            assert_eq!(
                part.transition.as_ref().and_then(|spec| spec.default),
                theme.motion_for(MotionRole::State)
            );
        }
        let action = view.bindings().get(root.action.unwrap()).unwrap();
        assert!(matches!(
            action.dispatch(&Input::Confirm),
            Response::Message(Msg::Reduced(false))
        ));
    }
}
