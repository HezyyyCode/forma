use super::*;
use forma::model::{
    Boundary, Fill, Gradient, GradientStop, LineCap, LineJoin, Path, PathBuilder, Shape, Side,
    Stroke,
};
use std::sync::Arc;

impl Ui {
    pub(super) fn experiment(&self, demo: &Demo) -> Result<Widget, EngineError> {
        Ok(match demo.page_state {
            PageState::Activity {
                mode,
                crop,
                compact,
            } => self.activity(mode, crop, compact, demo.selection),
            PageState::IconEditor { .. }
            | PageState::Market { .. }
            | PageState::Home {}
            | PageState::Experiences {}
            | PageState::PanelSettings {}
            | PageState::Music {}
            | PageState::Match {}
            | PageState::Lab { .. }
            | PageState::Tempo {}
            | PageState::GuildForm {}
            | PageState::Motion {}
            | PageState::Map {}
            | PageState::Snake {}
            | PageState::Chart {}
            | PageState::Skills {} => {
                return Err(EngineError::InvalidState("unexpected experiment page"));
            }
            PageState::Flex {
                direction,
                align,
                gap,
            } => self.flex(direction, align, gap),
            PageState::Grid {
                columns,
                span,
                ratio,
            } => self.grid_sample(columns, span, ratio),
            PageState::Position {
                horizontal,
                vertical,
                offset,
            } => {
                let delta = [0, -8, 8][offset as usize];
                let left = [184, 16, 352][horizontal as usize] + delta;
                let top = [88, 16, 160][vertical as usize] + delta;
                stack(
                    "stage",
                    [
                        at(
                            line("axis-x", self.theme.color(Color::SurfaceRaised)),
                            0,
                            111,
                            472,
                            2,
                        ),
                        at(
                            line("axis-y", self.theme.color(Color::SurfaceRaised)),
                            235,
                            0,
                            2,
                            224,
                        ),
                        at(
                            self.tile("point", format!("{left} / {top}"), true),
                            left,
                            top,
                            104,
                            48,
                        ),
                    ],
                )
            }
            PageState::Buttons {
                variant,
                state,
                feedback,
            } => self.actions(variant, state, feedback, demo.status()),
            PageState::Selection { mode, enabled } => {
                self.selections(mode, enabled, demo.selection)
            }
            PageState::Progress { value, threshold } => self.indicators(value, threshold),
            PageState::Collection {
                order,
                filter,
                page,
            } => self.collection(order, filter, page),
            PageState::Scroll { header } => self.scroll(header == 0),
            PageState::Overlap { front, distance } => self.overlap(front, distance),
            PageState::Popover { side, gap, anchor } => self.popover(side, gap, anchor),
            PageState::Modal { tone } => self.modal(tone),
            PageState::Typography { size, align, width } => {
                let width = if width == 0 { 396 } else { 162 };
                let mut text = self.label(
                    "sample",
                    self.locale.text(msg::the_quick_brown_fox_jumps_over_the()),
                );
                text.style.typography = typeface(19, 600);
                if size == 1 {
                    text.style.typography = typeface(13, 450);
                }
                text.style.typography.align =
                    [TextAlign::Center, TextAlign::Start, TextAlign::End][align as usize];
                let left = (472 - width as i16) / 2;
                stack(
                    "typography",
                    [
                        at(
                            line("left", self.theme.color(Color::SurfaceRaised)),
                            left - 12,
                            60,
                            2,
                            104,
                        ),
                        at(text, left, 60, width, 104),
                        at(
                            line("right", self.theme.color(Color::SurfaceRaised)),
                            left + width as i16 + 10,
                            60,
                            2,
                            104,
                        ),
                        at(self.note("measure", format!("{width} px")), 0, 176, 472, 24),
                    ],
                )
            }
            PageState::Materials {
                material,
                radius,
                finish,
            } => self.materials(material, radius, finish),
            PageState::Themes {} => self.themes(demo),
            PageState::Images { item, mode } => self.images(item, mode),
            PageState::Vectors { mode } => self.vectors(mode)?,
        })
    }

    pub(super) fn tile(&self, key: &str, text: impl Into<String>, highlight: bool) -> Widget {
        let (ink, fill) = if highlight {
            (Color::OnAccent, Color::Accent)
        } else {
            (Color::Text, Color::Control)
        };
        let mut tile = self.text(key, text, self.theme.color(ink));
        tile.style.appearance.background = Some(Background::solid(self.theme.color(fill)));
        tile.rounded(10)
    }

    fn destination(&self, index: usize, tall: bool) -> Widget {
        let (name, icon) = [
            (self.locale.text(msg::lake()), "drop"),
            (self.locale.text(msg::ridge()), "compass"),
            (self.locale.text(msg::pines()), "layers"),
            (self.locale.text(msg::hill()), "star"),
            (self.locale.text(msg::port()), "map"),
            (self.locale.text(msg::cave()), "gem"),
        ][index];
        let (fill, ink) = if index == 0 {
            (Color::Accent, self.theme.color(Color::OnAccent))
        } else {
            (Color::Control, self.theme.color(Color::Text))
        };
        let tile = Widget::stack(format!("destination-{index}"))
            .bg_rgb(self.theme.color(fill))
            .rounded(10);
        let symbol = self.icon(format!("destination-{index}-icon"), icon, ink);
        let title = self.copy(format!("destination-{index}-name"), name, ink, 14, 610);
        if tall {
            let mut title = title;
            title.style.typography.align = TextAlign::Center;
            tile.child(placed(symbol, 57, 22))
                .child(at(title, 0, 52, 132, 24))
        } else {
            tile.child(placed(symbol, 10, 14))
                .child(at(title, 35, 11, 54, 24))
        }
    }

    fn flex(&self, direction: u8, align: u8, gap: u8) -> Widget {
        let layout = [Layout::Row, Layout::Column, Layout::Flow][direction as usize].clone();
        let count = if direction == 2 { 6 } else { 3 };
        let tiles = (0..count).map(|index| {
            size(
                self.destination(index, direction == 0),
                132,
                if direction == 0 { 98 } else { 46 },
            )
        });
        let mut flex = group("flex", layout, tiles);
        flex.style.align = Align::Center;
        flex.style.justify = alignment(align);
        flex.style.gap = Gap::all([12, 4, 24][gap as usize]);
        flex
    }

    fn grid_sample(&self, columns: u8, span: u8, ratio: u8) -> Widget {
        let count = [3, 2, 4][columns as usize];
        let mut tracks = vec![Size::Fr(1); count];
        tracks[0] = Size::Fr(1 + u16::from(ratio));
        let tiles = (0..6).map(|index| {
            let mut tile = self.destination(index, false);
            tile.style.height = Size::Px(46);
            if index == 0 {
                if span == 1 {
                    tile.style.span = 2;
                }
                if span == 2 {
                    tile.style.row_span = 2;
                    tile.style.height = Size::Px(102);
                    let markers = (0..3).map(|marker| {
                        line(&format!("mark-{marker}"), self.theme.color(Color::OnAccent))
                    });
                    tile = tile.child(at(grid("nested", 3, 6, 4, markers), 12, 74, 62, 4));
                }
            }
            tile
        });
        let mut grid = group("tiles", Layout::Grid(tracks), tiles);
        grid.style.gap = Gap::all(10);
        let rows = (6 + usize::from(span != 0)).div_ceil(count);
        let height = (rows * 56 - 10) as u16;
        stack(
            "grid-preview",
            [at(grid, 0, (224 - height as i16) / 2, 472, height)],
        )
    }

    fn overlap(&self, front: u8, distance: u8) -> Widget {
        let mut circle = sprite("circle", "circle".into(), 64, 64, 0x93adff)
            .child(placed(self.icon("star", "star", 0x13253c), 23, 23))
            .role(Role::Button)
            .named(self.locale.text(msg::circle()))
            .on_click(Action::Pick(0));
        circle.hit_shape = Some(Shape::Circle);
        let mut diamond = sprite(
            "diamond",
            "diamond".into(),
            64,
            64,
            self.theme.color(Color::Accent),
        )
        .child(placed(
            self.icon("gem", "gem", self.theme.color(Color::OnAccent)),
            23,
            23,
        ))
        .role(Role::Button)
        .named(self.locale.text(msg::diamond()))
        .on_click(Action::Pick(1));
        diamond.hit_shape = Some(Shape::Polygon(vec![[32, 0], [64, 32], [32, 64], [0, 32]]));
        circle.style.layer = i16::from(front == 0);
        diamond.style.layer = i16::from(front == 1);
        let spread = if distance == 0 { 16 } else { 44 };
        stack(
            "shapes",
            [
                at(
                    self.label(
                        "order",
                        if front == 0 {
                            self.locale.text(msg::circle_in_front())
                        } else {
                            self.locale.text(msg::diamond_in_front())
                        },
                    ),
                    0,
                    4,
                    472,
                    30,
                ),
                placed(circle, 204 - spread, 80),
                placed(diamond, 204 + spread, 80),
                at(
                    self.note(
                        "pick",
                        self.locale
                            .text(msg::click_either_shape_to_identify_the_hit()),
                    ),
                    0,
                    181,
                    472,
                    24,
                ),
            ],
        )
    }

    fn popover(&self, side: u8, gap: u8, anchor: u8) -> Widget {
        let side = [Side::Top, Side::Right, Side::Bottom, Side::Left][side as usize];
        let (left, top) = match (anchor, side) {
            (1, Side::Top) => (180, 0),
            (1, Side::Bottom) => (180, 184),
            (1, Side::Left) => (0, 92),
            (1, Side::Right) => (360, 92),
            _ => (180, 92),
        };
        let mut popover = size(
            self.tile("popup", self.locale.text(msg::popover()), false),
            120,
            40,
        );
        popover.style.position = Position::Anchor {
            target: "anchor".into(),
            side,
            gap: 8 + u16::from(gap) * 8,
            boundary: Boundary::Parent,
        };
        stack(
            "popover",
            [
                at(
                    self.primary("anchor", self.locale.text(msg::anchor()), Action::Press),
                    left,
                    top,
                    112,
                    40,
                ),
                popover,
            ],
        )
    }

    fn modal(&self, tone: u8) -> Widget {
        let mut name = self.heading("draft", self.locale.text(msg::waypoint_settings()), 23);
        name.style.typography.align = TextAlign::Center;
        stack(
            "modal-demo",
            [
                at(name, 0, 12, 472, 40),
                at(
                    self.note(
                        "notice",
                        self.locale
                            .text(msg::you_can_confirm_or_cancel_before_leaving()),
                    ),
                    0,
                    56,
                    472,
                    24,
                ),
                at(
                    self.button(
                        "test",
                        self.locale.text(msg::edit_waypoint()),
                        Action::Press,
                    ),
                    48,
                    114,
                    176,
                    48,
                ),
                at(
                    self.primary(
                        "launch",
                        if tone == 1 {
                            self.locale.text(msg::discard_edits())
                        } else {
                            self.locale.text(msg::save_changes())
                        },
                        Action::ShowModal,
                    ),
                    240,
                    114,
                    182,
                    48,
                ),
            ],
        )
    }

    pub(super) fn confirmation(&self, warning: bool) -> Widget {
        let ink = if warning {
            self.theme.color(Color::Warning)
        } else {
            self.theme.color(Color::Accent)
        };
        let mut title = self.text(
            "question",
            if warning {
                self.locale.text(msg::discard_your_edits())
            } else {
                self.locale.text(msg::save_these_changes())
            },
            self.theme.color(Color::Text),
        );
        title.style.typography = typeface(23, 680);
        let dialog = self.panel(stack(
            "dialog",
            [
                placed(
                    self.icon("confirm-icon", if warning { "star" } else { "check" }, ink),
                    207,
                    26,
                ),
                at(title, 16, 54, 400, 34),
                at(
                    self.note(
                        "isolation",
                        self.locale
                            .text(msg::only_this_message_accepts_input_while_it()),
                    ),
                    16,
                    94,
                    400,
                    28,
                ),
                at(
                    self.button("cancel", self.locale.text(msg::cancel()), Action::Cancel),
                    28,
                    152,
                    180,
                    46,
                ),
                at(
                    self.primary("confirm", self.locale.text(msg::confirm()), Action::Confirm),
                    224,
                    152,
                    180,
                    46,
                ),
            ],
        ));
        self.modal_panel("shade", at(menu::rise(dialog, 12), 264, 156, 432, 228))
    }

    fn themes(&self, demo: &Demo) -> Widget {
        let mut sample = self.panel(stack(
            "sample",
            [
                placed(
                    self.icon("theme-icon", "drop", self.theme.color(Color::Accent)),
                    20,
                    25,
                ),
                at(self.heading("name", demo.theme_name(), 23), 54, 16, 268, 36),
                at(
                    self.copy(
                        "caption",
                        self.locale.text(msg::color_palette()),
                        self.theme.color(Color::Muted),
                        14,
                        520,
                    ),
                    20,
                    66,
                    224,
                    22,
                ),
                at(self.progress("preview-meter", 3, 4, 408), 20, 105, 408, 6),
            ],
        ));
        for (i, color) in [Color::Surface, Color::Control, Color::Accent, Color::Text]
            .into_iter()
            .enumerate()
        {
            let x = i as i16 * 106 + 20;
            let mut chip = self.tile(&format!("{color:?}"), "", false);
            chip.style.appearance.background = Some(Background::solid(self.theme.color(color)));
            sample = sample.child(at(chip, x, 132, 90, 38)).child(at(
                self.note(format!("color-{i}"), format!("{color:?}")),
                x,
                176,
                90,
                24,
            ));
        }
        stack("themes", [at(sample, 12, 6, 448, 212)])
    }

    fn materials(&self, material: u8, radius: u8, finish: u8) -> Widget {
        let radius = [12, 4, 0][radius as usize];
        let mut face = stack(
            "card",
            [
                placed(
                    self.icon("layers", "layers", self.theme.color(Color::Accent)),
                    22,
                    22,
                ),
                at(
                    self.heading("surface-name", self.locale.text(msg::summit_pass()), 19),
                    54,
                    16,
                    208,
                    30,
                ),
                at(
                    self.copy(
                        "radius",
                        &self.locale.plain(msg::radius_label(radius)),
                        self.theme.color(Color::Muted),
                        14,
                        550,
                    ),
                    22,
                    50,
                    244,
                    24,
                ),
            ],
        );
        face.style.appearance.background =
            Some(Background::solid(self.theme.color(Color::SurfaceRaised)));
        face = face.rounded(radius);
        if finish == 1 {
            face = face.border(2, Rgba::rgb(self.theme.color(Color::Accent)));
        } else if finish == 2 {
            face = face.shadow([0, 6], Rgba::rgb(0x101a25));
        }
        face = face.draw(|p| {
            for (i, color) in [0xffb68f, 0x9edcd3, 0x8998ee].into_iter().enumerate() {
                p.rounded(Rect::new(22 + 82 * i as i32, 88, 74, 48), 8, color);
            }
        });
        let (width, height) = (318, 56);
        let overlay = if material == 0 {
            let mut overlay = self.panel(self.text(
                "material",
                self.locale.text(msg::solid()),
                self.theme.color(Color::Text),
            ));
            overlay.style.appearance.background =
                Some(Background::solid(self.theme.color(Color::Control)));
            overlay
        } else {
            stack(
                "texture",
                [size(
                    self.text(
                        "material",
                        self.locale.text(msg::glass()),
                        self.theme.color(Color::Text),
                    ),
                    width,
                    height,
                )],
            )
            .paint(art::FROST.tint(self.theme.color(Color::Control)))
        };
        stack(
            "materials",
            [
                at(face, 44, 18, 282, 158),
                at(overlay, 110, 134, width, height),
            ],
        )
    }

    fn images(&self, item: u8, mode: u8) -> Widget {
        use forma::model::{ImageSpec, NativeAsset};
        let sprite = [
            "minecraft:item/diamond",
            "minecraft:item/apple",
            "minecraft:item/compass_16",
        ][usize::from(item)];
        let fit = [ImageFit::Contain, ImageFit::Fill, ImageFit::None][usize::from(mode)];
        let image = ImageSpec::new(NativeAsset::item(sprite)).fit(fit);
        let cells = [(16, 16), (40, 40), (80, 80), (96, 56)];
        let mut stage = Widget::stack("image-stage");
        for (i, (w, h)) in cells.into_iter().enumerate() {
            let center = 59 + i as i16 * 118;
            let mut label = self.copy(
                format!("size-{i}"),
                &format!("{w} × {h}"),
                self.theme.color(Color::Text),
                14,
                520,
            );
            label.style.typography.align = TextAlign::Center;
            stage = stage
                .child(at(
                    Widget::image(format!("sprite-{i}"), image.clone())
                        .bg_rgb(self.theme.color(Color::Control)),
                    center - w / 2,
                    94 - h / 2,
                    w as u16,
                    h as u16,
                ))
                .child(at(label, center - 54, 160, 108, 24));
        }
        stage
    }

    fn vectors(&self, mode: u8) -> Result<Widget, EngineError> {
        let accent = self.theme.color(Color::Accent);
        let text = self.theme.color(Color::Text);
        let control = self.theme.color(Color::Control);
        let caption = |key: &str, label: &str| {
            let mut w = self.copy(key, label, self.theme.color(Color::Muted), 13, 520);
            w.style.typography.align = TextAlign::Center;
            w
        };
        // Separate geometry from gradient calibration so each sample can be
        // inspected at a useful size within one Minecraft title packet.
        if mode == 1 {
            let mut tri = PathBuilder::default();
            tri.move_to(0.0, 40.0);
            tri.line_to(40.0, 40.0);
            tri.line_to(40.0, 0.0);
            tri.close();
            let shapes = Widget::new("calibration-shapes").draw(move |p| {
                let square = Arc::new(Path::rounded_rect(Rect::new(0, 0, 40, 40), Corners::ZERO));
                p.fill_path(Rect::new(60, 32, 40, 40), square, Fill::solid(accent));
                p.fill_path(
                    Rect::new(216, 32, 40, 40),
                    Arc::new(tri.build()),
                    Fill::solid(0x38bdf8),
                );
                p.fill_path(
                    Rect::new(372, 32, 40, 40),
                    Arc::new(Path::circle(20.0, 20.0, 20.0)),
                    Fill::solid(0xa855f7),
                );
                let swatch = Arc::new(Path::rounded_rect(Rect::new(0, 0, 32, 32), Corners::ZERO));
                for (index, alpha) in [64_u8, 128, 192, 255].into_iter().enumerate() {
                    p.fill_path(
                        Rect::new(136 + index as i32 * 56, 139, 32, 32),
                        Arc::clone(&swatch),
                        Fill::alpha(text, alpha),
                    );
                }
            });
            return Ok(stack(
                "shape-tests",
                [
                    at(shapes, 0, 0, 472, 224),
                    at(
                        caption("solid", self.locale.text(msg::s1_solid())),
                        12,
                        84,
                        136,
                        22,
                    ),
                    at(
                        caption("edge", self.locale.text(msg::s2_45_edge())),
                        168,
                        84,
                        136,
                        22,
                    ),
                    at(
                        caption("circle", self.locale.text(msg::s3_circle())),
                        324,
                        84,
                        136,
                        22,
                    ),
                    at(
                        caption("alpha", self.locale.text(msg::s4_opacity_64_128_192_255())),
                        80,
                        184,
                        312,
                        24,
                    ),
                ],
            ));
        }
        if mode == 2 {
            let linear = Gradient::linear(
                [0.0, 0.0],
                [128.0, 0.0],
                vec![
                    GradientStop::new(0.0, 0xffef4444),
                    GradientStop::new(0.5, 0xfff59e0b),
                    GradientStop::new(1.0, 0xff3b82f6),
                ],
            )
            .bands(4);
            let radial = Gradient::radial(
                [12.0, 12.0],
                12.0,
                vec![
                    GradientStop::new(0.0, 0xfffef08a),
                    GradientStop::new(1.0, 0xff10b981),
                ],
            )
            .bands(3);
            let gradients = Widget::new("calibration-gradients").draw(move |p| {
                p.fill_path(
                    Rect::new(24, 84, 128, 24),
                    Arc::new(Path::rounded_rect(Rect::new(0, 0, 128, 24), Corners::ZERO)),
                    Fill::gradient(linear),
                );
                p.fill_path(
                    Rect::new(232, 84, 24, 24),
                    Arc::new(Path::circle(12.0, 12.0, 12.0)),
                    Fill::gradient(radial),
                );
            });
            return Ok(stack(
                "color-tests",
                [
                    at(gradients, 0, 0, 472, 224),
                    at(Widget::image("badge", art::badge()), 368, 72, 48, 48),
                    at(
                        caption("linear", self.locale.text(msg::s5_linear())),
                        20,
                        136,
                        136,
                        24,
                    ),
                    at(
                        caption("radial", self.locale.text(msg::s5_radial())),
                        176,
                        136,
                        136,
                        24,
                    ),
                    at(
                        caption("rgba", self.locale.text(msg::rgba_image())),
                        324,
                        136,
                        136,
                        24,
                    ),
                ],
            ));
        }

        // Showcase mode: SVG, linear gradient + dashed stroke, Shape::Path button, RGBA badge.
        let svg_src = r##"
            <svg viewBox="0 0 48 48">
                <rect x=self.locale.text(msg::value_2()) y=self.locale.text(msg::value_2()) width="44" height="44" rx="6" fill="#1e293b"/>
                <path d="M24 9 L36 35 L12 35 Z" fill="#38bdf8"/>
            </svg>
        "##;
        let svg_graphic = Arc::new(forma::vector::parse_svg(svg_src)?);

        let mut diamond = PathBuilder::default();
        diamond.move_to(22.0, 2.0);
        diamond.line_to(42.0, 22.0);
        diamond.line_to(22.0, 42.0);
        diamond.line_to(2.0, 22.0);
        diamond.close();
        let diamond_path = Arc::new(diamond.build());

        let linear = Gradient::linear(
            [0.0, 0.0],
            [104.0, 0.0],
            vec![
                GradientStop::new(0.0, 0xfff97316),
                GradientStop::new(1.0, 0xffec4899),
            ],
        )
        .bands(4);

        let art_canvas = Widget::new("vector-art").draw(move |p| {
            p.fill_path(
                Rect::new(0, 12, 104, 24),
                Arc::new(Path::rounded_rect(
                    Rect::new(0, 0, 104, 24),
                    Corners::uniform(0),
                )),
                Fill::gradient(linear.clone()),
            );
            let mut dash_line = PathBuilder::default();
            dash_line.move_to(0.0, 6.0);
            dash_line.line_to(104.0, 6.0);
            p.stroke_path(
                Rect::new(0, 52, 104, 12),
                Arc::new(dash_line.build()),
                Stroke::new(4.0, control)
                    .cap(LineCap::Butt)
                    .join(LineJoin::Miter)
                    .dash(&[16.0, 8.0]),
            );
        });

        let diamond_draw = Arc::clone(&diamond_path);
        let diamond_btn = Widget::new("hex-btn")
            .role(Role::Button)
            .named(self.locale.text(msg::diamond_vector_button()))
            .hit_shape(Shape::Path(diamond_path))
            .on_click(Action::Press)
            .draw(move |p| {
                p.fill_path(
                    Rect::new(0, 0, 44, 44),
                    Arc::clone(&diamond_draw),
                    Fill::solid(accent),
                );
            });

        Ok(stack(
            "vectors-showcase",
            [
                at(Widget::vector("svg-emblem", svg_graphic), 24, 42, 48, 48),
                at(art_canvas, 120, 32, 120, 80),
                at(diamond_btn, 292, 44, 44, 44),
                at(Widget::image("rgba-badge", art::badge()), 384, 42, 48, 48),
                at(
                    caption("cap-svg", self.locale.text(msg::svg_path())),
                    12,
                    148,
                    72,
                    22,
                ),
                at(
                    caption("cap-grad", self.locale.text(msg::gradient_dash())),
                    108,
                    148,
                    132,
                    22,
                ),
                at(caption("cap-hit", "Shape::Path"), 274, 148, 80, 22),
                at(
                    caption("cap-rgba", self.locale.text(msg::rgba_art())),
                    372,
                    148,
                    72,
                    22,
                ),
            ],
        ))
    }
}

fn alignment(index: u8) -> Align {
    [Align::Center, Align::Start, Align::End][index as usize]
}
