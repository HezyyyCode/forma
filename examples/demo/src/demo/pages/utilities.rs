//! World placement controls and the music transport.
use super::*;
use crate::{
    demo::displays::{Angle, Command as Display, Distance, Width},
    music::{self, Command as Music, Track},
};

impl Ui {
    fn utility_header(&self, demo: &Demo) -> Widget {
        let entry = demo.page().metadata();
        self.glass("utility-header", Color::Surface)
            .child(at(
                self.command("back", "back", self.locale.text(msg::back()), Action::Back),
                12,
                10,
                104,
                42,
            ))
            .child(at(
                reveal(self.heading("title", self.locale.text(entry.title), 23), 0),
                142,
                0,
                360,
                62,
            ))
            .child(placed(
                self.icon("symbol", entry.icon, self.theme.color(Color::Accent)),
                594,
                22,
            ))
            .size(636, 62)
    }

    pub(super) fn world_settings(&self, demo: &Demo) -> Widget {
        let s = demo.displays;
        let switch = |key, title, command, on| {
            self.switch(key, self.locale.text(title), Action::Display(command), on)
        };
        let mut board = self.glass("panel-settings", Color::Surface).child(at(
            switch("board", msg::place_in_world(), Display::Board, s.board),
            22,
            12,
            288,
            44,
        ));
        let rows = [
            (
                "width",
                msg::panel_width_blocks(),
                Width::ALL.map(|v| {
                    (
                        self.locale.number(v.blocks()),
                        Display::Width(v),
                        s.width == v,
                    )
                }),
            ),
            (
                "distance",
                msg::distance_blocks(),
                Distance::ALL.map(|v| {
                    (
                        self.locale.number(v.blocks()),
                        Display::Distance(v),
                        s.distance == v,
                    )
                }),
            ),
            (
                "angle",
                msg::board_angle(),
                Angle::ALL.map(|v| {
                    (
                        format!("{}°", self.locale.number(v.degrees())),
                        Display::Angle(v),
                        s.angle == v,
                    )
                }),
            ),
        ];
        for (row, (key, title, choices)) in rows.into_iter().enumerate() {
            let y = 65 + row as i16 * 77;
            board = board.child(at(
                self.copy(
                    format!("{key}-title"),
                    self.locale.text(title),
                    self.theme.color(Color::Muted),
                    14,
                    570,
                ),
                22,
                y,
                288,
                22,
            ));
            for (i, (label, command, selected)) in choices.into_iter().enumerate() {
                board = board.child(at(
                    self.radio_option(
                        format!("{key}-{i}"),
                        label,
                        Action::Display(command),
                        selected,
                    ),
                    22 + 98 * i as i16,
                    y + 25,
                    92,
                    38,
                ));
            }
        }
        board = board.child(at(
            self.control(
                "recenter",
                self.locale.text(if demo.status == msg::board_moved() {
                    msg::board_moved()
                } else {
                    msg::move_here()
                }),
                Action::Display(Display::MoveHere),
                enabled(s.board),
            ),
            22,
            302,
            288,
            38,
        ));

        // A top-down diagram uses a single scale for distance, width and yaw.
        let ink = self
            .theme
            .color(if s.board { Color::Accent } else { Color::Muted });
        let muted = self.theme.color(Color::Control);
        let diagram = Widget::new("placement-preview").draw(|p| {
            let y = 94 - (s.distance.blocks() * 21.).round() as i32;
            let angle = f64::from(s.angle.degrees()).to_radians();
            let half = s.width.blocks() * 10.5;
            for i in 1..5 {
                p.fill(Rect::new(123, y + (94 - y) * i / 5, 2, 3), muted);
            }
            let (sin, cos) = angle.sin_cos();
            for i in -8..=8 {
                let d = f64::from(i) * half / 8.;
                p.fill(
                    Rect::new(
                        121 + (d * cos).round() as i32,
                        y + (d * sin).round() as i32,
                        6,
                        4,
                    ),
                    ink,
                );
            }
            p.fill(Rect::new(120, 92, 8, 8), ink);
        });
        let mut details = self
            .glass("score-settings", Color::Surface)
            .child(at(diagram, 22, 0, 248, 106))
            .child(at(
                switch(
                    "audience",
                    msg::visible_to_everyone(),
                    Display::Audience,
                    s.public,
                ),
                22,
                110,
                248,
                42,
            ))
            .child(at(line("rule", muted), 22, 210, 248, 1))
            .child(at(
                switch("hud-toggle", msg::score_hud(), Display::Score, s.score),
                22,
                228,
                248,
                44,
            ))
            .child(at(
                self.primary(
                    "adjust",
                    self.locale.text(msg::edit_shared_score()),
                    Action::SharedMatch,
                ),
                22,
                298,
                248,
                42,
            ));
        let access = if s.public {
            switch(
                "operators",
                msg::board_access(),
                Display::Operators,
                s.interactive,
            )
        } else {
            self.note("private", self.locale.text(msg::private_board()))
        };
        details = details.child(at(access, 22, 156, 248, 42));
        stack(
            "world-settings",
            [
                placed(self.utility_header(demo), 162, 42),
                at(board, 162, 116, 332, 356),
                at(details, 506, 116, 292, 356),
            ],
        )
    }

    pub(super) fn music_player(&self, demo: &Demo) -> Result<Widget, EngineError> {
        let player = demo.music;
        let ink = self.theme.color(Color::Text);
        let accent = self.theme.color(Color::Accent);
        let muted = self.theme.color(Color::Muted);
        let (status, label, command) = if player.playing() {
            (
                self.locale.text(msg::playing()),
                self.locale.text(msg::pause()),
                Music::Pause,
            )
        } else if player.paused() {
            (
                self.locale.text(msg::paused()),
                self.locale.text(msg::resume()),
                Music::Play,
            )
        } else {
            (
                self.locale.text(msg::ready()),
                self.locale.text(msg::play()),
                Music::Play,
            )
        };
        let skip = |key, icon, title, command| {
            self.icon_button(key, title, Action::Music(command))
                .child(placed(self.icon(format!("{key}-icon"), icon, ink), 13, 13))
        };
        let mut player_card = self
            .glass("player-card", Color::Surface)
            .child(at(
                self.text("state", status, accent)
                    .typography(typeface(14, 610)),
                14,
                7,
                304,
                22,
            ))
            .child(at(
                self.label("track", player.track.song().title)
                    .typography(typeface(24, 690)),
                14,
                28,
                304,
                34,
            ))
            .child(at(self.note("artist", "Studio Forma"), 14, 60, 304, 22))
            .child(at(
                skip(
                    "previous",
                    "previous",
                    self.locale.text(msg::previous_track()),
                    Music::Previous,
                ),
                26,
                148,
                44,
                44,
            ))
            .child(at(
                self.primary("play", label, Action::Music(command)),
                88,
                148,
                156,
                44,
            ))
            .child(at(
                skip(
                    "next",
                    "skip",
                    self.locale.text(msg::next_track()),
                    Music::Next,
                ),
                262,
                148,
                44,
                44,
            ))
            .child(at(
                Widget::new("seek")
                    .role(Role::Button)
                    .named(self.locale.text(msg::seek_track()))
                    .on_click(Action::Seek)
                    .draw(|p| {
                        let played = player.progress(32);
                        for (index, height) in player.waveform().into_iter().enumerate() {
                            let i = index as i32;
                            let color = if i < played { accent } else { muted };
                            p.fill(Rect::new(2 + i * 8, 28 - height / 2, 4, height), color);
                        }
                    }),
                38,
                85,
                256,
                56,
            ))
            .child(at(
                self.note("volume-title", self.locale.text(msg::music_volume())),
                14,
                199,
                304,
                22,
            ));
        for (i, volume) in music::Volume::ALL.into_iter().enumerate() {
            let label = self.locale.percent(f64::from(volume.percent()) / 100.);
            let button = self.radio_option(
                format!("volume-{i}"),
                label,
                Action::Music(Music::Volume(volume)),
                player.volume == volume,
            );
            player_card = player_card.child(at(button, 20 + i as i16 * 74, 227, 69, 38));
        }
        let mut playlist = self.glass("playlist", Color::Surface).child(at(
            self.heading("playlist-title", self.locale.text(msg::playlist()), 18),
            20,
            14,
            200,
            28,
        ));
        for (i, track) in Track::ALL.into_iter().enumerate() {
            let active = track == player.track;
            let tint = if active { accent } else { ink };
            let row = self
                .menu_button(
                    &format!("track-{i}"),
                    track.song().title,
                    Action::Music(Music::Select(track)),
                    menu::MenuStyle::Plain,
                )
                .role(Role::MenuItem)
                .state(selected(active))
                .child(placed(
                    self.icon(
                        format!("note-{i}"),
                        if active { "music-note" } else { "next" },
                        tint,
                    ),
                    8,
                    13,
                ))
                .child(at(
                    self.copy(format!("song-{i}"), track.song().title, tint, 15, 600),
                    36,
                    0,
                    168,
                    44,
                ))
                .child(at(
                    self.note(format!("duration-{i}"), track.time_label()),
                    208,
                    0,
                    54,
                    44,
                ));
            playlist = playlist.child(at(row, 12, 45 + i as i16 * 50, 268, 44));
        }
        playlist = playlist.child(at(
            self.control(
                "stop",
                self.locale.text(msg::stop()),
                Action::Music(Music::Stop),
                enabled(player.playing() || player.paused()),
            ),
            20,
            221,
            252,
            44,
        ));
        let mut page = stack(
            "music-player",
            [
                placed(self.utility_header(demo), 162, 90),
                at(player_card, 162, 164, 332, 280),
                at(playlist, 506, 164, 292, 280),
            ],
        );
        // The host suppresses passive HUD layers behind menus. Show the current
        // track here too, without putting it on any other foreground page.
        if player.playing() {
            page = page.child(music::LAYOUT.place(player.hud())?.into_node());
        }
        Ok(page)
    }
}
