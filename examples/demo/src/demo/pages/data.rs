use super::*;
use forma::model::{ScrollAxis, ThumbAxis};

const COLORS: [(forma::i18n::Key, u32, bool); 12] = [
    (msg::amber(), 0xffb64d, true),
    (msg::aqua(), 0x60dfe3, false),
    (msg::blue(), 0x6893f5, false),
    (msg::coral(), 0xff8270, true),
    (msg::gold(), 0xffcd50, true),
    (msg::green(), 0x45b978, false),
    (msg::indigo(), 0x8272da, false),
    (msg::lime(), 0xc4ec69, false),
    (msg::mint(), 0x72e9be, false),
    (msg::orange(), 0xff9038, true),
    (msg::pink(), 0xff9bc3, true),
    (msg::red(), 0xe95162, true),
];

const TRAILS: [(forma::i18n::Key, &str); 12] = [
    (msg::birch_grove(), "0.8 km"),
    (msg::lake_loop(), "1.2 km"),
    (msg::willow_bank(), "1.5 km"),
    (msg::fern_hollow(), "1.7 km"),
    (msg::north_lookout(), "2.0 km"),
    (msg::cedar_pass(), "2.3 km"),
    (msg::granite_ridge(), "3.1 km"),
    (msg::eagle_peak(), "3.5 km"),
    (msg::pine_falls(), "4.2 km"),
    (msg::silver_lake(), "4.8 km"),
    (msg::cloud_forest(), "5.1 km"),
    (msg::sunset_trail(), "6.0 km"),
];

impl Ui {
    pub(super) fn collection(&self, order: u8, filter: u8, page: u8) -> Widget {
        let mut colors = COLORS;
        if order == 1 {
            colors.reverse();
        }
        let entries = colors
            .into_iter()
            .filter(|&(_, _, warm)| filter == 0 || (filter == 1 && warm));
        let mut rows = Vec::new();
        for (row, (name, color, _)) in entries.skip(usize::from(page) * 4).take(4).enumerate() {
            let top = row as i16 * 52 + 8;
            let swatch = Widget::new(format!("swatch-{row}"))
                .draw(|p| p.rounded(Rect::new(0, 0, 52, 34), 10, color));
            rows.extend([
                at(swatch, 20, top + 3, 52, 34),
                at(
                    self.copy(
                        name.id(),
                        self.locale.text(name),
                        self.theme.color(Color::Text),
                        16,
                        600,
                    ),
                    90,
                    top,
                    184,
                    40,
                ),
                at(
                    self.note(format!("hex-{row}"), format!("#{color:06X}")),
                    325,
                    top,
                    124,
                    40,
                ),
            ]);
        }
        if rows.is_empty() {
            rows.push(at(
                self.note("empty", self.locale.text(msg::no_colors_on_this_page())),
                0,
                90,
                472,
                44,
            ));
        }
        stack("collection", rows)
    }

    pub(super) fn scroll(&self, sticky: bool) -> Widget {
        const HEIGHT: u16 = 224;
        let rows = (0..TRAILS.len()).map(|row| {
            let (key, distance) = TRAILS[row];
            let name = self.locale.text(key);
            size(
                stack(
                    format!("row-{row}"),
                    [
                        placed(
                            self.icon(
                                format!("pin-{row}"),
                                "compass",
                                self.theme.color(Color::Accent),
                            ),
                            16,
                            11,
                        ),
                        at(
                            self.copy(key.id(), name, self.theme.color(Color::Text), 15, 550),
                            52,
                            0,
                            208,
                            40,
                        ),
                        at(
                            self.note(format!("distance-{row}"), distance),
                            286,
                            0,
                            86,
                            40,
                        ),
                    ],
                ),
                384,
                40,
            )
        });

        let mut header = self.tile("header", self.locale.text(msg::nearby_trails()), true);
        header.style.height = Size::Px(40);
        header.style.layer = 1;
        if sticky {
            header.style.position = Position::StickyTop(0);
        }
        let viewport = group(
            "viewport",
            Layout::Column,
            std::iter::once(header).chain(rows),
        )
        .scrollable(ScrollAxis::Vertical);
        let thumb = Node::new("trail-thumb")
            .bg_rgb(self.theme.color(Color::Accent))
            .rounded(2)
            .scroll_thumb("viewport", [ThumbAxis::Fixed, ThumbAxis::proportional(18)]);
        stack(
            "scroll",
            [
                at(viewport, 44, 0, 384, HEIGHT),
                at(thumb, 436, 0, 4, HEIGHT),
            ],
        )
    }
}
