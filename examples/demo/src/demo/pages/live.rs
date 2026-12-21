use super::super::simulation::{self, CELL, NODES, SnakeState};
use super::*;
use forma::model::Shape;
#[cfg(any(feature = "build", target_arch = "wasm32"))]
use forma::render::FramePatch;
use forma::render::{DisplayList, Painter};

impl Demo {
    fn playback(&self) -> &'static str {
        if self.page() == DemoPage::Snake
            && self
                .live
                .snake
                .as_ref()
                .is_some_and(|s| s.result != SnakeState::Running)
        {
            self.locale.text(msg::play_again())
        } else if self.live.paused {
            self.locale.text(msg::resume())
        } else {
            self.locale.text(msg::pause())
        }
    }

    #[cfg(any(feature = "build", target_arch = "wasm32"))]
    pub(super) fn live_patch(&self, previous: &Self) -> FramePatch {
        let ui = Ui::new(self);
        let mut patch = FramePatch::default();
        let playback_changed = self.playback() != previous.playback();
        if playback_changed {
            let label = self.playback();
            patch = patch
                .redraw("toggle", ui.toggle_text(label))
                .label("toggle", label);
        }
        if self.page() != DemoPage::Motion || playback_changed {
            patch = patch.redraw("field", ui.field(self));
        }
        if self.page() != DemoPage::Motion
            || playback_changed
            || self.live.taps != previous.live.taps
        {
            patch = patch.redraw("readout", ui.readout(self));
        }
        if self.page() == DemoPage::Motion {
            let [left, top] = self.live.motion();
            patch = patch.translate("catch", left, top);
        }
        patch
    }
}

pub(super) fn canvas(key: &str, list: DisplayList) -> Widget {
    Widget::new(key).dynamic().display_list(list)
}

fn value(live: &simulation::Simulation, column: usize) -> i32 {
    let step = ((live.elapsed.as_millis() / 500) % 97) as usize + column;
    28 + ((step * step * 13 + step * 37 + 53) % 97) as i32 * 2
}

impl Ui {
    fn toggle_text(&self, label: &str) -> DisplayList {
        DisplayList::record(|p| {
            p.text(
                Rect::new(0, 14, 268, 24),
                label,
                self.theme.color(Color::OnAccent),
                typeface(16, 640),
            )
        })
    }

    pub(super) fn live(&self, demo: &Demo) -> Widget {
        let page = demo.page();
        let mut field = canvas("field", self.field(demo));
        if page != DemoPage::Motion {
            field = field
                .named(self.locale.text(page.metadata().title))
                .role(Role::Field)
                .on_click(Action::Activate);
        }
        let mut stage = self.glass("stage", Color::Surface);
        if page == DemoPage::Map {
            let terrain = Widget::new("terrain").draw(|p| world::terrain(p, &demo.live));
            stage = stage.child(at(terrain, 28, 16, 512, 320));
        }
        if matches!(page, DemoPage::Snake | DemoPage::Motion | DemoPage::Skills) {
            let dots = Widget::new("grid").paint(Paint::Image(
                forma::model::ImageSpec::new(
                    forma::model::PixelImage::new(forma::model::SpriteRef::new("points", 16, 16))
                        .tiled(),
                )
                .tint(self.theme.color(Color::Muted)),
            ));
            stage = stage.child(at(dots, 28, 16, 512, 320));
        }
        if page == DemoPage::Skills {
            let [x, y] = NODES[demo.live.selected];
            let ring = Widget::new("skill-focus")
                .draw(|p| {
                    p.rounded(Rect::new(0, 0, 52, 52), 26, self.theme.color(Color::Text));
                    p.rounded(
                        Rect::new(3, 3, 46, 46),
                        23,
                        self.theme.color(Color::Surface),
                    );
                })
                .with_layer(|layer| layer.transform = forma::model::Affine2::translation(x, y))
                .transition(forma::model::Motion::ease_out_ms(180));
            stage = stage.child(at(ring, 2, -10, 52, 52));
        }
        stage = stage.child(at(field, 28, 16, 512, 320));
        if page == DemoPage::Motion {
            let [left, top] = demo.live.motion();
            let mut button = Widget::new("catch")
                .layer(forma::model::Layer {
                    transform: forma::model::Affine2::translation(left, top),
                    ..Default::default()
                })
                .role(Role::Button)
                .named(self.locale.text(msg::catch_me()))
                .on_click(Action::Activate)
                .draw(|painter| {
                    painter.rounded(
                        Rect::new(0, 0, 136, 48),
                        12,
                        self.theme.color(Color::Accent),
                    );
                    painter.text(
                        Rect::new(0, 14, 136, 24),
                        self.locale.text(msg::catch_me()),
                        self.theme.color(Color::OnAccent),
                        typeface(16, 650),
                    );
                });
            button.hit_shape = Some(Shape::rounded(12));
            stage = stage.child(at(button, 44, 218, 136, 48));
        }
        let (title, hint) = match page {
            DemoPage::Snake => (
                self.locale.text(msg::score()),
                self.locale.text(msg::eat_the_fruit_to_grow_avoid_the()),
            ),
            DemoPage::Skills => (
                self.locale.text(msg::skills_unlocked()),
                self.locale
                    .text(msg::start_with_pathfinder_follow_the_highlighted_paths()),
            ),
            DemoPage::Chart => (
                self.locale.text(msg::sample_value()),
                self.locale.text(msg::select_a_bar_to_inspect_it_pause()),
            ),
            DemoPage::Motion if demo.reduced_motion() => (
                self.locale.text(msg::targets_caught()),
                self.locale
                    .text(msg::reduced_motion_is_on_step_forward_to()),
            ),
            DemoPage::Motion => (
                self.locale.text(msg::targets_caught()),
                self.locale.text(msg::the_hit_area_follows_the_target_as()),
            ),
            _ => (
                self.locale.text(msg::coordinates()),
                self.locale.text(msg::place_a_pin_then_choose_an_endpoint()),
            ),
        };
        let (label, action) = match page {
            DemoPage::Skills => (
                self.locale.text(msg::unlock_selected()),
                Action::ApplySelection,
            ),
            DemoPage::Map => (self.locale.text(msg::mark_center()), Action::ApplySelection),
            DemoPage::Motion if demo.reduced_motion() => {
                (self.locale.text(msg::step_forward()), Action::Step)
            }
            _ => (demo.playback(), Action::Pause),
        };
        let toggle = if action == Action::Pause {
            self.surface("toggle", Control::default(), true, action)
                .dynamic()
                .named(label)
                .display_list(self.toggle_text(label))
        } else {
            self.primary("toggle", label, action)
        };
        let panel = self
            .glass("stats", Color::Surface)
            .child(placed(
                self.icon(
                    "symbol",
                    page.metadata().icon,
                    self.theme.color(Color::Accent),
                ),
                24,
                28,
            ))
            .child(at(self.heading("metric", title, 19), 56, 20, 232, 32))
            .child(at(canvas("readout", self.readout(demo)), 24, 72, 264, 96))
            .child(at(
                line("divider", self.theme.color(Color::Control)),
                24,
                180,
                264,
                1,
            ))
            .child(at(
                self.copy("hint", hint, self.theme.color(Color::Muted), 15, 500),
                24,
                194,
                264,
                68,
            ))
            .child(at(toggle, 22, 280, 268, 48));
        let body = self.workspace(demo, stage, panel);
        if page == DemoPage::Motion {
            body
        } else {
            body.on_page_direction(Action::Direction)
        }
    }

    fn readout(&self, demo: &Demo) -> DisplayList {
        let live = &demo.live;
        let (label, number) = match demo.page() {
            DemoPage::Motion => (
                self.locale.text(msg::target_practice()),
                live.taps.to_string(),
            ),
            DemoPage::Chart => (
                self.locale.text(msg::new_sample_every_0_5_s()),
                value(live, live.selected).to_string(),
            ),
            DemoPage::Map => {
                let (label, [x, y]) = match live.marker {
                    Some(pin) if live.start.is_some() => {
                        (self.locale.text(msg::distance_in_blocks()), pin)
                    }
                    Some(pin) => (self.locale.text(msg::starting_point()), pin),
                    None => (
                        self.locale.text(msg::map_center()),
                        [live.pan[0] + 256, live.pan[1] + 160],
                    ),
                };
                (label, format!("{x}, {y}"))
            }
            DemoPage::Skills => {
                let label = if live.unlocked & (1 << live.selected) != 0 {
                    self.locale.text(msg::skill_unlocked())
                } else if live.can_unlock() {
                    self.locale.text(msg::ready_to_unlock())
                } else {
                    self.locale.text(msg::previous_skill_required())
                };
                (
                    label,
                    format!("{} / {}", live.unlocked.count_ones(), NODES.len()),
                )
            }
            _ => {
                let label = match live.snake.as_ref().map(|snake| snake.result) {
                    Some(SnakeState::Lost) => self.locale.text(msg::game_over()),
                    Some(SnakeState::Won) => self.locale.text(msg::board_complete()),
                    _ => self.locale.text(msg::fruit_collected()),
                };
                (
                    label,
                    live.snake
                        .as_ref()
                        .map_or(0, |snake| snake.body.len() - 4)
                        .to_string(),
                )
            }
        };
        DisplayList::record(|painter| {
            painter.text(
                Rect::new(0, 0, 264, 52),
                number,
                self.theme.color(Color::Accent),
                Typography {
                    font: Font::baked_charset("0123456789-, /"),
                    align: TextAlign::Start,
                    ..typeface(36, 680)
                },
            );
            let mut font = typeface(15, 550);
            font.align = TextAlign::Start;
            painter.text(
                Rect::new(0, 60, 264, 26),
                if live.paused {
                    self.locale.text(msg::paused())
                } else {
                    label
                },
                self.theme.color(Color::Text),
                font,
            );
            if let Some(([x, y], [end_x, end_y])) = live.start.zip(live.marker) {
                let distance = f64::from(end_x - x).hypot(f64::from(end_y - y));
                painter.text(
                    Rect::new(172, 60, 92, 26),
                    format!("{distance:.0}"),
                    self.theme.color(Color::Accent),
                    Typography {
                        font: Font::baked_charset("0123456789"),
                        align: TextAlign::Start,
                        ..typeface(16, 660)
                    },
                );
            }
        })
    }

    fn field(&self, demo: &Demo) -> DisplayList {
        let live = &demo.live;
        let ink = self.theme.color(Color::Accent);
        let control = self.theme.color(Color::Control);
        let text = self.theme.color(Color::Text);
        DisplayList::record(|painter| match demo.page() {
            DemoPage::Snake => {
                let initial;
                let snake = match &live.snake {
                    Some(snake) => snake,
                    None => {
                        initial = simulation::Snake::default();
                        &initial
                    }
                };
                for (index, [left, top]) in snake.body.iter().enumerate() {
                    painter.image(
                        Rect::new(left * CELL, top * CELL, CELL, CELL),
                        forma::model::ImageSpec::new(forma::model::SpriteRef::new(
                            "segment",
                            CELL as u16,
                            CELL as u16,
                        ))
                        .tint(if index == 0 { text } else { ink }),
                    );
                }
                if snake.result != SnakeState::Won {
                    let [left, top] = snake.food;
                    painter.image(
                        Rect::new(left * CELL, top * CELL, CELL, CELL),
                        forma::model::ImageSpec::new(forma::model::SpriteRef::new(
                            "orb",
                            CELL as u16,
                            CELL as u16,
                        ))
                        .tint(self.theme.color(Color::Warning)),
                    );
                }
            }
            DemoPage::Chart => {
                for row in 0..5 {
                    painter.fill(Rect::new(0, 32 + row * 64, 512, 1), control);
                }
                painter.clip(Rect::new(0, 32, 512, 256), |painter| {
                    for column in 0..16 {
                        let height = value(live, column);
                        let x = 32 * column as i32 + 5;
                        let top = 288 - height;
                        let color = if column == live.selected {
                            ink
                        } else {
                            self.theme.color(Color::Muted)
                        };
                        painter.rounded(Rect::new(x, top, 22, 16), 8, color);
                        painter.fill(Rect::new(x, top + 8, 22, height - 8), color);
                    }
                });
                for (x, label) in [
                    (0, "−8 s"),
                    (224, "−4 s"),
                    (448, self.locale.text(msg::now())),
                ] {
                    painter.text(
                        Rect::new(x, 299, 64, 20),
                        label,
                        self.theme.color(Color::Muted),
                        typeface(14, 550),
                    );
                }
            }
            DemoPage::Map => world::map(painter, live),
            DemoPage::Skills => self.skills(painter, live),
            _ => {
                let beacon = |painter: &mut Painter<'_>| {
                    for step in 0..=16 {
                        let [x, y] = simulation::Simulation::arc(f64::from(step) / 16.);
                        painter.image(
                            Rect::new(80 + x, 222 + y, 8, 8),
                            forma::model::ImageSpec::new(forma::model::SpriteRef::new("dot", 8, 8))
                                .tint(ink),
                        );
                    }
                };
                if live.paused || demo.reduced_motion() {
                    beacon(painter);
                } else {
                    painter.pulse(beacon);
                }
            }
        })
    }
}
