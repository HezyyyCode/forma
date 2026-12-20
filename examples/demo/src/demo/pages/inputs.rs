use super::*;

impl Ui {
    pub(super) fn actions(&self, variant: u8, state: u8, feedback: u8, status: &str) -> Widget {
        let availability = [
            Availability::Ready,
            Availability::Disabled,
            Availability::Loading,
        ][usize::from(state)];
        let color = self
            .theme
            .color([Color::Success, Color::Warning, Color::Error][usize::from(feedback)]);
        let action = |key: &str, label: &str, icon: Option<&str>, width: u16| {
            let primary = variant == 0 && state == 0;
            let ink = if primary {
                self.theme.color(Color::OnAccent)
            } else if state == 0 {
                self.theme.color(Color::Text)
            } else {
                self.theme.color(Color::Muted)
            };
            let mut item = self.surface(
                key,
                Control {
                    availability,
                    ..Control::default()
                },
                primary,
                Action::Press,
            );
            if !item.state.interactive() {
                item = item.bg_rgb(self.theme.color(Color::SurfaceRaised));
            }
            item.named(label).draw(|p| {
                if let Some(symbol) = icon {
                    let x = if width == 46 { 14 } else { 16 };
                    p.image(
                        Rect::new(x, 14, 18, 18),
                        forma::model::ImageSpec::new(forma::model::SpriteRef::new(symbol, 18, 18))
                            .tint(ink),
                    );
                }
                if width > 46 {
                    let pad = if icon.is_some() { 28 } else { 0 };
                    p.text(
                        Rect::new(pad, 13, i32::from(width) - pad, 24),
                        if state == 2 {
                            self.locale.text(msg::loading_alt())
                        } else {
                            label
                        },
                        ink,
                        typeface(15, 630),
                    );
                }
            })
        };
        let mut group = stack(
            "buttons",
            [
                at(
                    self.copy(
                        "text-label",
                        self.locale.text(msg::text_buttons()),
                        self.theme.color(Color::Muted),
                        14,
                        540,
                    ),
                    0,
                    2,
                    200,
                    22,
                ),
                at(
                    self.copy(
                        "icon-label",
                        self.locale.text(msg::with_an_icon()),
                        self.theme.color(Color::Muted),
                        14,
                        540,
                    ),
                    240,
                    2,
                    200,
                    22,
                ),
                at(
                    action("action", self.locale.text(msg::r#continue()), None, 220),
                    0,
                    32,
                    220,
                    46,
                ),
                at(
                    action(
                        "waypoint",
                        self.locale.text(msg::save_waypoint()),
                        Some("check"),
                        220,
                    ),
                    240,
                    32,
                    220,
                    46,
                ),
                at(
                    self.copy(
                        "tools-label",
                        self.locale.text(msg::quick_actions()),
                        self.theme.color(Color::Muted),
                        14,
                        540,
                    ),
                    0,
                    100,
                    220,
                    22,
                ),
                at(
                    self.copy(
                        "response-label",
                        self.locale.text(msg::feedback()),
                        self.theme.color(Color::Muted),
                        14,
                        540,
                    ),
                    240,
                    100,
                    220,
                    22,
                ),
                at(
                    self.text(
                        "response",
                        if status.is_empty() {
                            match availability {
                                Availability::Ready => self.locale.text(msg::choose_an_action()),
                                Availability::Disabled => self.locale.text(msg::unavailable()),
                                Availability::Loading => self.locale.text(msg::in_progress()),
                            }
                        } else {
                            status
                        },
                        if status.is_empty() {
                            self.theme.color(Color::Muted)
                        } else {
                            color
                        },
                    ),
                    240,
                    132,
                    220,
                    46,
                ),
            ],
        );
        for (i, (name, symbol)) in [
            (self.locale.text(msg::favorite()), "star"),
            (self.locale.text(msg::edit()), "pen"),
            (self.locale.text(msg::locate()), "focus"),
            (self.locale.text(msg::map()), "map"),
        ]
        .into_iter()
        .enumerate()
        {
            group = group.child(at(
                action(name, name, Some(symbol), 46),
                i as i16 * 58,
                132,
                46,
                46,
            ));
        }
        group
    }

    pub(super) fn selections(&self, mode: u8, disabled: u8, bits: u8) -> Widget {
        let labels = [
            self.locale.text(msg::lake()),
            self.locale.text(msg::ridge()),
            self.locale.text(msg::pines()),
        ];
        let active = disabled == 0;
        let mut stage = stack(
            "selection",
            [
                at(
                    self.copy(
                        "caption",
                        if !active {
                            self.locale.text(msg::selection_locked())
                        } else if mode == 0 {
                            self.locale.text(msg::choose_one_destination())
                        } else {
                            self.locale.text(msg::choose_your_stops())
                        },
                        self.theme.color(Color::Text),
                        19,
                        650,
                    ),
                    0,
                    0,
                    338,
                    32,
                ),
                at(
                    self.accent(
                        "count",
                        self.locale.plain(msg::selection_count(bits.count_ones())),
                    ),
                    337,
                    0,
                    135,
                    32,
                ),
            ],
        );
        for (index, &label) in labels.iter().enumerate() {
            let picked = bits & (1 << index) != 0;
            let action = Action::Toggle(index as u8);
            let state = Control {
                selected: mode == 0 && picked,
                checked: mode != 0 && picked,
                ..enabled(active)
            };
            let role = if mode == 0 { Role::Tab } else { Role::Toggle };
            let ink = if !active {
                self.theme.color(Color::Muted)
            } else if picked {
                self.theme.color(Color::OnAccent)
            } else {
                self.theme.color(Color::Text)
            };
            let x = index as i16 * 161;
            let card = self
                .surface(format!("selection-{index}"), state, false, action)
                .role(role)
                .named(label)
                .draw(|p| {
                    p.rounded(
                        Rect::new(53, 14, 42, 42),
                        20,
                        if picked && active {
                            self.theme.color(Color::Surface)
                        } else {
                            self.theme.color(Color::SurfaceRaised)
                        },
                    );
                    p.image(
                        Rect::new(65, 26, 18, 18),
                        forma::model::ImageSpec::new(forma::model::SpriteRef::new(
                            ["drop", "compass", "layers"][index],
                            18,
                            18,
                        ))
                        .tint(if picked && active {
                            self.theme.color(Color::Accent)
                        } else {
                            ink
                        }),
                    );
                    p.text(Rect::new(0, 65, 148, 24), label, ink, typeface(16, 640));
                });
            let option = stack(format!("pick-{index}"), [])
                .role(role)
                .on_click(action)
                .state(state)
                .named(label)
                .draw(|p| {
                    let frame = if picked {
                        self.theme.color(Color::Accent)
                    } else {
                        self.theme.color(Color::Muted)
                    };
                    let radius = if mode == 0 { 10 } else { 4 };
                    p.rounded(Rect::new(24, 10, 20, 20), radius, frame);
                    if !picked || mode == 0 {
                        p.rounded(
                            Rect::new(26, 12, 16, 16),
                            if mode == 0 { 8 } else { 4 },
                            self.theme.color(Color::Surface),
                        );
                    }
                    if picked && mode == 0 {
                        p.rounded(Rect::new(29, 15, 10, 10), 4, frame);
                    } else if picked {
                        p.image(
                            Rect::new(25, 11, 18, 18),
                            forma::model::ImageSpec::new(forma::model::SpriteRef::new(
                                "check", 18, 18,
                            ))
                            .tint(self.theme.color(Color::OnAccent)),
                        );
                    }
                    p.text(
                        Rect::new(48, 10, 76, 24),
                        label,
                        if active {
                            self.theme.color(Color::Text)
                        } else {
                            self.theme.color(Color::Muted)
                        },
                        typeface(15, 530),
                    );
                });
            stage = stage
                .child(at(card, x, 50, 148, 102))
                .child(at(option, x, 170, 148, 40));
        }
        stage
    }

    pub(super) fn indicators(&self, value: u8, threshold: u8) -> Widget {
        let percentage = u16::from(value) * 10;
        let threshold = [80, 50, 20][usize::from(threshold)];
        let crossed = percentage >= threshold;
        let color = if crossed {
            self.theme.color(Color::Warning)
        } else {
            self.theme.color(Color::Accent)
        };
        let mut meter = stack(
            "indicators",
            [
                at(
                    self.copy("value", &format!("{percentage}%"), color, 42, 700),
                    14,
                    0,
                    174,
                    60,
                ),
                at(
                    self.copy(
                        "checkpoint",
                        &self
                            .locale
                            .plain(msg::checkpoint_at(f64::from(threshold) / 100.0)),
                        self.theme.color(Color::Text),
                        17,
                        640,
                    ),
                    238,
                    4,
                    224,
                    26,
                ),
                at(
                    self.copy(
                        "threshold",
                        if crossed {
                            self.locale.text(msg::checkpoint_reached())
                        } else {
                            self.locale.text(msg::still_on_the_way())
                        },
                        self.theme.color(Color::Muted),
                        14,
                        480,
                    ),
                    238,
                    32,
                    224,
                    22,
                ),
                at(
                    {
                        let mut bar = self.progress("bar", percentage, 100, 440);
                        if let Some(fill) = bar.children.first_mut() {
                            fill.style.appearance.background = Some(Background::solid(color));
                        }
                        bar
                    },
                    14,
                    84,
                    440,
                    8,
                ),
                at(
                    line("marker", self.theme.color(Color::Text)),
                    13 + (threshold * 44 / 10) as i16,
                    77,
                    2,
                    22,
                ),
                at(
                    self.copy(
                        "steps",
                        self.locale.text(msg::pick_a_step()),
                        self.theme.color(Color::Muted),
                        14,
                        550,
                    ),
                    14,
                    124,
                    244,
                    24,
                ),
            ],
        );
        for i in 0..10 {
            let step = i + 1;
            let mut button = self.choice(
                format!("step-{step}"),
                step.to_string(),
                Action::Set(0, step),
                value == step,
            );
            if step <= value {
                button.style.appearance.background = Some(Background::solid(color));
                if let Some(paint) = &mut button.paint {
                    paint.tint(self.theme.color(Color::OnAccent));
                }
            }
            meter = meter.child(at(button, 14 + i16::from(i) * 45, 158, 36, 44));
        }
        meter
    }
}
