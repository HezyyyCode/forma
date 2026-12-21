use super::super::editor::{CELL, COLORS, Editor, SIDE};
use super::*;

use forma::render::DisplayList;

const PREVIEW: i32 = 8;
const SQUARE: u16 = SIDE as u16 * CELL as u16;
const SMALL: u16 = SIDE as u16 * PREVIEW as u16;

fn pixels(editor: &Editor, scale: i32) -> DisplayList {
    DisplayList::record(|p| {
        let tile = if scale == CELL { "pixel" } else { "mini" };
        // A color run needs one component even when its cells are far apart.
        for (index, color) in COLORS.into_iter().enumerate() {
            for (y, row) in editor.pixels().iter().enumerate() {
                for (x, &value) in row.iter().enumerate() {
                    if usize::from(value) == index + 1 {
                        p.image(
                            Rect::new(x as i32 * scale, y as i32 * scale, scale, scale),
                            forma::model::ImageSpec::new(forma::model::SpriteRef::new(
                                tile,
                                scale as u16,
                                scale as u16,
                            ))
                            .tint(color),
                        );
                    }
                }
            }
        }
        if scale == CELL {
            for [x, y] in [editor.origin, editor.cursor].into_iter().flatten() {
                let x = x as i32 * CELL;
                let y = y as i32 * CELL;
                p.image(
                    Rect::new(x + 2, y + 2, 16, 16),
                    forma::model::ImageSpec::new(forma::model::SpriteRef::new("orb", 16, 16))
                        .tint(0x13253c),
                );
                p.image(
                    Rect::new(x + 6, y + 6, 8, 8),
                    forma::model::ImageSpec::new(forma::model::SpriteRef::new("dot", 8, 8))
                        .tint(0xffffff),
                );
            }
        }
    })
}

impl Demo {
    #[cfg(any(feature = "build", target_arch = "wasm32"))]
    pub(super) fn editor_patch(&self, previous: &Self) -> Option<FramePatch> {
        let editor = self.editor.as_deref()?;
        let old = previous.editor.as_deref()?;
        if editor.history() != old.history()
            || self.page_state != previous.page_state
            || editor.origin.is_some() != old.origin.is_some()
            || editor.cursor.is_some() != old.cursor.is_some()
        {
            return None;
        }
        let mut patch = FramePatch::default().redraw("drawing", pixels(editor, CELL));
        if editor.pixels() != old.pixels() {
            patch = patch.redraw("miniature", pixels(editor, PREVIEW));
        }
        Some(patch)
    }
}

impl Ui {
    pub(super) fn editor(&self, demo: &Demo) -> Result<Widget, EngineError> {
        let Some(editor) = demo.editor.as_deref() else {
            return Err(EngineError::InvalidState("missing drawing"));
        };
        let params = demo.parameters();
        let [tool, ink] = params.as_slice() else {
            return Err(EngineError::InvalidState("missing drawing tools"));
        };
        let mut drawing = live::canvas("drawing", pixels(editor, CELL))
            .role(Role::Field)
            .named(self.locale.text(msg::draw_on_the_icon()))
            .cursor(forma::model::CursorIcon::Crosshair)
            .on_click(Action::Activate)
            .foreground(|p| {
                p.image(
                    Rect::new(0, 0, SQUARE.into(), SQUARE.into()),
                    forma::model::ImageSpec::new(
                        forma::model::PixelImage::new(forma::model::SpriteRef::new(
                            "grid",
                            crate::demo::editor::CELL as u16,
                            crate::demo::editor::CELL as u16,
                        ))
                        .tiled(),
                    )
                    .tint(0x13253c),
                )
            });
        if matches!(tool.selected, 0 | 3) {
            drawing = drawing
                .on_drag(Action::Activate)
                .drag_cursor(forma::model::CursorIcon::Crosshair);
        }
        if editor.cursor.is_some() {
            drawing = drawing.on_direction(Action::Direction);
        }
        let mut mini = live::canvas("miniature", pixels(editor, PREVIEW));
        // A neutral checker keeps both Snow and Night visible in every UI theme.
        for view in [&mut drawing, &mut mini] {
            view.style.appearance.background = Some(Background::solid(0x495970));
            view.paint = Some(Paint::Image(
                forma::model::ImageSpec::new(
                    forma::model::PixelImage::new(forma::model::SpriteRef::new("checks", 16, 16))
                        .tiled(),
                )
                .tint(0xffffff),
            ));
        }
        let hint = match tool.selected {
            _ if editor.cursor.is_some() => {
                self.locale.text(msg::space_to_draw_move_past_an_edge())
            }
            0 => self.locale.text(msg::click_or_drag_to_paint()),
            1 if editor.origin.is_some() => self.locale.text(msg::choose_the_other_end()),
            1 => self.locale.text(msg::choose_a_starting_cell()),
            2 => self.locale.text(msg::fill_a_connected_area()),
            _ => self.locale.text(msg::click_or_drag_to_erase()),
        };
        let board = self
            .glass("board", Color::Surface)
            .child(at(drawing, 16, 16, SQUARE, SQUARE))
            .child(at(
                self.heading("preview", self.locale.text(msg::preview()), 19),
                386,
                36,
                155,
                30,
            ))
            .child(at(mini, 386, 86, SMALL, SMALL))
            .child(at(
                self.copy("size", "16 × 16", self.theme.color(Color::Muted), 14, 560),
                386,
                226,
                150,
                22,
            ))
            .child(at(
                self.copy("guide", hint, self.theme.color(Color::Text), 15, 550),
                386,
                260,
                150,
                60,
            ));
        let [undo, redo] = editor.history();
        let mut tools = self
            .glass("tools", Color::Surface)
            .child(at(
                self.heading("tool-label", tool.label, 18),
                22,
                20,
                260,
                26,
            ))
            .child(at(self.segments(0, tool, 268), 22, 56, 268, 44))
            .child(at(
                self.heading("color-label", ink.label, 18),
                22,
                116,
                116,
                24,
            ))
            .child(at(self.note("color", ink.value()), 208, 116, 80, 24))
            .child(at(
                self.control(
                    "undo",
                    self.locale.text(msg::undo()),
                    Action::Undo,
                    enabled(undo || editor.origin.is_some()),
                ),
                22,
                282,
                84,
                46,
            ))
            .child(at(
                self.control(
                    "redo",
                    self.locale.text(msg::redo()),
                    Action::Redo,
                    enabled(redo),
                ),
                114,
                282,
                84,
                46,
            ))
            .child(at(
                self.button("clear", self.locale.text(msg::clear()), Action::Clear),
                206,
                282,
                84,
                46,
            ));
        for (i, color) in COLORS.into_iter().enumerate() {
            let active = usize::from(ink.selected) == i;
            let mut swatch = stack(format!("color-{i}"), [])
                .named(ink.choices[i])
                .state(radio_state(active))
                .role(Role::Radio)
                .on_click(Action::Set(1, i as u8))
                .draw(|p| {
                    let edge = if active {
                        self.theme.color(Color::Text)
                    } else {
                        self.theme.color(Color::Control)
                    };
                    p.rounded(Rect::new(0, 0, 58, 48), 12, edge);
                    p.rounded(
                        Rect::new(2, 2, 54, 44),
                        10,
                        self.theme.color(Color::Surface),
                    );
                    p.rounded(Rect::new(5, 5, 48, 38), 8, color);
                    if active {
                        p.image(
                            Rect::new(20, 15, 18, 18),
                            forma::model::ImageSpec::new(forma::model::SpriteRef::new(
                                "check", 18, 18,
                            ))
                            .tint(if i == 7 {
                                0xffffff
                            } else {
                                0x14233d
                            }),
                        );
                    }
                });
            swatch.hit_shape = Some(forma::model::Shape::rounded(12));
            tools = tools.child(at(
                swatch,
                22 + (i % 4) as i16 * 70,
                154 + (i / 4) as i16 * 56,
                58,
                48,
            ));
        }
        Ok(self.workspace(demo, board, tools))
    }
}
