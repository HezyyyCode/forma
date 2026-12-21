//! The dashboard and the full experience library share the same card controls.
use super::super::{
    catalog::{EXPERIENCES, Experience, MAP, MARKET, SHORTCUTS, SKILLS},
    simulation::NODES,
};
use super::*;
use forma::model::{Effect, ImageRef, Oscillator, Painter, Wave};

const WIDTH: u16 = 828;
const LEFT: i16 = ((CANVAS_WIDTH - WIDTH) / 2) as i16;
const GAP: u16 = 12;
const MAP_WIDTH: u16 = 476;
const SIDE_WIDTH: u16 = WIDTH - MAP_WIDTH - GAP;
const TILE_WIDTH: u16 = (WIDTH - GAP * 2) / 3;

// Only the tiny glints change while the dashboard is idle. Minecraft samples
// their material on the client, independent of server updates.
fn shimmer(p: &mut Painter<'_>, points: [[i32; 2]; 3], phase: u8) {
    let effect = Effect::opacity(Oscillator {
        wave: Wave::Cosine,
        ticks: std::num::NonZeroU16::MIN.saturating_add(79),
        phase,
        range: [20, 226],
    });
    p.effect(effect, |p| {
        for [x, y] in points {
            p.image(
                Rect::new(x - 8, y - 8, 16, 16),
                forma::model::ImageSpec::new(forma::model::SpriteRef::new("glint", 16, 16))
                    .tint(0xfff4c7),
            );
        }
    });
}

fn island(page: DemoPage, animate: bool) -> Widget {
    let (cell, size, tint) = match page {
        DemoPage::Map => (0, 216, 0x60efcc),
        DemoPage::Skills => (1, 108, 0xb48aff),
        DemoPage::Market => (2, 108, 0xffad66),
        _ => unreachable!("only dashboard destinations have island artwork"),
    };
    let side = i32::from(art::ISLAND_SIDE);
    Widget::new(format!("{}-island", page.metadata().key)).draw(|p| {
        if page == DemoPage::Map {
            p.image(
                Rect::new(56, 0, 256, size),
                forma::model::ImageSpec::new(forma::model::SpriteRef::new(
                    "map-contours",
                    256,
                    216,
                ))
                .tint(tint),
            );
        } else {
            p.image(
                Rect::new(0, 0, 162, size),
                forma::model::ImageSpec::new(forma::model::SpriteRef::new("contours", 162, 108))
                    .tint(tint),
            );
        }
        p.image(
            Rect::new(size * 3 / 8, 0, size, size),
            forma::model::ImageSpec::new(
                forma::model::PixelImage::new(ImageRef::new(
                    "destinations",
                    art::ISLAND_SIDE * 3,
                    art::ISLAND_SIDE,
                ))
                .crop(Rect::new(cell * side, 0, side, side)),
            )
            .fit(forma::model::ImageFit::Fill),
        );
        if animate && page == DemoPage::Map {
            shimmer(p, [[138, 84], [272, 116], [92, 158]], 0);
            shimmer(p, [[204, 32], [84, 64], [228, 174]], 104);
        }
    })
}

impl Ui {
    fn card(&self, item: Experience) -> Widget {
        self.menu_button(
            item.page.metadata().key,
            self.locale.text(item.title()),
            Action::Open(item.page),
            menu::MenuStyle::Tile,
        )
        .description(self.locale.text(item.caption))
        .paint(art::CARD_EDGE.tint(self.theme.color(Color::Text)))
    }

    fn map_card(&self, demo: &Demo) -> Widget {
        let accent = self.theme.color(Color::Accent);
        let on_accent = self.theme.color(Color::OnAccent);
        let open = stack("open-map", []).bg_rgb(accent).rounded(13).draw(|p| {
            p.text(
                Rect::new(8, 9, 94, 24),
                self.locale.text(msg::open_map()),
                on_accent,
                typeface(15, 660),
            );
            p.image(
                Rect::new(108, 12, 18, 18),
                forma::model::ImageSpec::new(forma::model::SpriteRef::new("arrow", 18, 18))
                    .tint(on_accent),
            );
        });
        let labels = stack(
            "map-labels",
            [
                placed(self.icon("map-symbol", "map", accent), 0, 3),
                at(
                    self.copy(
                        "map-category",
                        self.locale.text(MAP.title()),
                        accent,
                        15,
                        620,
                    ),
                    26,
                    0,
                    154,
                    24,
                ),
                at(
                    self.heading("map-title", self.locale.text(MAP.caption), 35),
                    0,
                    33,
                    224,
                    48,
                ),
                at(open, 0, 120, 142, 42),
            ],
        );
        let mut button = self
            .card(MAP)
            .child(at(reveal(labels, 0), 26, 36, 224, 162));
        button.focus.initial = true;
        let animate = !demo.reduced_motion() && demo.overlay == Overlay::Idle;
        // The bitmap is a static sibling of the interactive surface. Hover and
        // entrance transitions never require compositing its RGBA data.
        stack(
            "map-card",
            [
                at(button, 0, 0, MAP_WIDTH, 236),
                at(island(DemoPage::Map, animate), 152, 10, 324, 216),
            ],
        )
    }

    fn skill_meter(&self, demo: &Demo) -> Widget {
        let count = demo.live.unlocked.count_ones() as usize;
        let value = format!("{count} / {}", NODES.len());
        let track = self.surface_tint(Color::Muted, 0.42);
        stack(
            "skill-progress",
            [at(
                menu::dynamic_label(
                    "skill-count",
                    &value,
                    "0123456789 /",
                    14,
                    self.theme.color(Color::Text),
                ),
                136,
                0,
                60,
                20,
            )],
        )
        .draw(|p| {
            for i in 0..NODES.len() {
                let fill = if i < count {
                    self.theme.color(Color::Accent)
                } else {
                    track
                };
                p.rounded(Rect::new(18 * i as i32, 7, 15, 6), 3, fill);
            }
        })
    }

    fn inventory_link(&self) -> Widget {
        let ink = self.theme.color(Color::Muted);
        Widget::row("market-detail")
            .align(Align::Center)
            .gap(10)
            .child(
                self.copy(
                    "inventory-label",
                    self.locale.text(msg::inventory()),
                    ink,
                    14,
                    550,
                )
                .width(Size::MaxContent),
            )
            .child(self.icon("market-arrow", "arrow", ink))
    }

    fn side_card(&self, item: Experience, icon: &str, order: usize, detail: Widget) -> Widget {
        let text = self.theme.color(Color::Text);
        let muted = self.theme.color(Color::Muted);
        let key = item.page.metadata().key;
        let labels = stack(
            format!("{key}-labels"),
            [
                placed(self.icon(format!("{key}-symbol"), icon, muted), 0, 1),
                at(
                    self.copy(
                        format!("{key}-place"),
                        self.locale.text(item.caption),
                        muted,
                        14,
                        540,
                    ),
                    25,
                    0,
                    166,
                    20,
                ),
                at(
                    self.copy(
                        format!("{key}-title"),
                        self.locale.text(item.title()),
                        text,
                        23,
                        690,
                    ),
                    0,
                    22,
                    184,
                    32,
                ),
                at(detail, 0, 62, 196, 20),
            ],
        );
        let button = self
            .card(item)
            .child(at(reveal(labels, order), 22, 14, 196, 82));
        stack(
            format!("{key}-card"),
            [
                at(button, 0, 0, SIDE_WIDTH, 112),
                at(
                    island(item.page, false),
                    SIDE_WIDTH as i16 - 164,
                    2,
                    162,
                    108,
                ),
            ],
        )
    }

    fn experience_tile(&self, demo: &Demo, row: usize, column: usize) -> Widget {
        let item = EXPERIENCES[row][column];
        let entry = item.page.metadata();
        let dashboard = demo.page() == DemoPage::Home;
        let (width, height, side, order) = if dashboard {
            (TILE_WIDTH, 90, 62, 3 + column)
        } else {
            (284, 116, 76, row)
        };
        let x = side as i16 + 22;
        let center = height as i16 / 2;
        let muted = self.theme.color(Color::Muted);
        let mut caption = Widget::row(format!("{}-info", entry.key))
            .align(Align::Center)
            .gap(8)
            .child(
                self.copy(
                    format!("{}-caption", entry.key),
                    self.locale.text(item.caption),
                    muted,
                    13,
                    510,
                )
                .role(Role::Generic)
                .width(Size::MaxContent),
            );
        if item.page == DemoPage::Match {
            let [north, south] = demo.score.points();
            let score = format!("{north} – {south}");
            caption = caption.child(
                menu::dynamic_label(
                    "match-score",
                    &score,
                    "0123456789 –",
                    13,
                    self.theme.color(Color::Accent),
                )
                .width(Size::MaxContent),
            );
        }
        let labels = stack(
            format!("{}-labels", entry.key),
            [
                at(
                    self.heading(
                        format!("{}-title", entry.key),
                        self.locale.text(item.title()),
                        17,
                    )
                    .role(Role::Generic),
                    0,
                    0,
                    146,
                    24,
                ),
                at(caption, 0, 26, 146, 20),
            ],
        );
        let mut button = self
            .card(item)
            .child(at(reveal(labels, order), x, center - 23, 146, 46))
            .child(placed(
                self.icon(format!("{}-launch", entry.key), "launch", muted),
                width as i16 - 34,
                center - 9,
            ));
        button.focus.initial = !dashboard && row == 0 && column == 0;
        stack(
            format!("{}-tile", entry.key),
            [
                at(button, 0, 0, width, height),
                at(
                    art::thumbnail(format!("{}-illustration", entry.key), row, column, side),
                    12,
                    center - side as i16 / 2,
                    side,
                    side,
                ),
            ],
        )
    }

    pub(super) fn home(&self, demo: &Demo) -> Widget {
        let right = LEFT + (MAP_WIDTH + GAP) as i16;
        let mut page = stack(
            "dashboard",
            [
                at(self.navigation(demo, WIDTH), LEFT, 36, WIDTH, 54),
                at(self.map_card(demo), LEFT, 104, MAP_WIDTH, 236),
                at(
                    self.side_card(SKILLS, "gem", 1, self.skill_meter(demo)),
                    right,
                    104,
                    SIDE_WIDTH,
                    112,
                ),
                at(
                    self.side_card(MARKET, "shop", 2, self.inventory_link()),
                    right,
                    228,
                    SIDE_WIDTH,
                    112,
                ),
            ],
        );
        for index in 0..SHORTCUTS.len() {
            let x = LEFT + (index as u16 * (TILE_WIDTH + GAP)) as i16;
            page = page.child(at(
                self.experience_tile(demo, 0, index),
                x,
                352,
                TILE_WIDTH,
                90,
            ));
        }
        page.child(at(self.account(demo), LEFT, 456, MAP_WIDTH, 44))
            .child(at(self.shortcuts(demo), right, 456, SIDE_WIDTH, 44))
    }

    pub(super) fn experiences(&self, demo: &Demo) -> Widget {
        let mut grid = stack("experiences-grid", []);
        for (row, entries) in EXPERIENCES.iter().enumerate() {
            for column in 0..entries.len() {
                grid = grid.child(at(
                    self.experience_tile(demo, row, column),
                    40 + column as i16 * 298,
                    90 + row as i16 * 130,
                    284,
                    116,
                ));
            }
        }
        grid
    }
}
