use super::*;
use forma::model::Painter;

const NAV_ICONS: [&str; CATEGORIES.len()] = [
    "layout", "controls", "chart", "layers", "drop", "pen", "compass",
];

impl Ui {
    fn section(&self, index: u8, title: &str, active: bool) -> Widget {
        let key = format!("category-{index}");
        let icon = if active {
            self.theme.color(Color::OnAccent)
        } else {
            self.theme.color(Color::Accent)
        };
        let ink = if active {
            icon
        } else {
            self.theme.color(Color::Text)
        };
        let mut tab = self
            .surface(&key, selected(active), false, Action::Category(index))
            .role(Role::Tab)
            .named(title);
        tab.focus.initial = active;
        if !active {
            tab.style.appearance.background = None;
            tab.style.appearance.corners = Corners::default();
        }
        tab.child(placed(
            self.icon(format!("{key}-icon"), NAV_ICONS[usize::from(index)], icon),
            15,
            13,
        ))
        .child(at(
            self.copy(
                format!("{key}-label"),
                title,
                ink,
                16,
                if active { 660 } else { 540 },
            )
            .role(Role::Generic),
            50,
            0,
            140,
            44,
        ))
    }

    fn entry(&self, page: DemoPage, height: u16) -> Widget {
        let example = page.metadata();
        let key = example.key;
        let center = height as i16 / 2;
        let mark = self.theme.color(Color::Accent);
        // Short rows cannot fit the 76-pixel illustration and its margins.
        let compact = height < 76;
        let label_left = if compact { 68 } else { 186 };
        self.glass(key, Color::Surface)
            .named(self.locale.text(example.title))
            .role(Role::Button)
            .on_click(Action::Open(page))
            .draw(|p| {
                if compact {
                    p.image(
                        Rect::new(26, i32::from(center) - 9, 18, 18),
                        forma::model::ImageSpec::new(forma::model::SpriteRef::new(
                            example.icon,
                            18,
                            18,
                        ))
                        .tint(mark),
                    );
                } else {
                    p.translate(18, i32::from(center) - 38, |p| thumbnail(p, page));
                }
                p.rounded(
                    Rect::new(572, i32::from(center) - 20, 40, 40),
                    20,
                    self.theme.color(Color::Control),
                );
                p.image(
                    Rect::new(583, i32::from(center) - 9, 18, 18),
                    forma::model::ImageSpec::new(forma::model::SpriteRef::new("arrow", 18, 18))
                        .tint(mark),
                );
            })
            .child(at(
                self.heading(format!("{key}-title"), self.locale.text(example.title), 21)
                    .role(Role::Generic),
                label_left,
                center - 29,
                360,
                30,
            ))
            .child(at(
                self.copy(
                    format!("{key}-hint"),
                    self.locale.text(example.detail),
                    self.theme.color(Color::Muted),
                    14,
                    460,
                ),
                label_left,
                center + 3,
                372,
                26,
            ))
    }

    pub(super) fn directory(&self, demo: &Demo) -> Widget {
        let mut nav = self.glass("sections", Color::Surface).child(at(
            self.heading("lab-title", self.locale.text(msg::components()), 21),
            24,
            12,
            182,
            34,
        ));
        for (i, &key) in CATEGORIES.iter().enumerate() {
            let label = self.locale.text(key);
            nav = nav.child(at(
                self.section(i as u8, label, i == usize::from(demo.category)),
                16,
                56 + i as i16 * 47,
                192,
                44,
            ));
        }
        if demo.category == super::super::CONTROLS {
            return stack(
                "demo",
                [
                    at(nav, 40, 80, 224, 398),
                    at(menu::rise(self.showcase(demo), 8), 280, 80, 640, 398),
                ],
            );
        }
        let entries = PAGES
            .iter()
            .filter(|example| example.category == Some(demo.category));
        let count = entries.clone().count() as u16;
        let height = (398 - 6 * (count - 1)) / count;
        let mut list = group(
            "entries",
            Layout::Column,
            entries.map(|e| size(self.entry(e.page, height), 640, height)),
        );
        list.style.gap = Gap::all(6);
        stack(
            "demo",
            [
                at(nav, 40, 80, 224, 398),
                at(
                    menu::rise(list.scoped(CATEGORIES[usize::from(demo.category)].id()), 8),
                    280,
                    80,
                    640,
                    398,
                ),
            ],
        )
    }
}

// The illustrations echo the real layouts but have no focus or hit regions.
fn thumbnail(p: &mut Painter<'_>, page: DemoPage) {
    let (ground, ink) = match page {
        DemoPage::Flex
        | DemoPage::Chart
        | DemoPage::Scroll
        | DemoPage::Popover
        | DemoPage::Themes
        | DemoPage::Snake => (0xb5f0da, 0x206151),
        DemoPage::Grid
        | DemoPage::IconEditor
        | DemoPage::Activity
        | DemoPage::Progress
        | DemoPage::Modal
        | DemoPage::Typography
        | DemoPage::Vectors
        | DemoPage::Skills => (0xffd6ac, 0xaa4e39),
        _ => (0xd0cafa, 0x58439a),
    };
    let white = 0xfffcf6;
    p.rounded(Rect::new(0, 7, 144, 62), 10, ground);
    match page {
        DemoPage::Flex => {
            for (i, h) in [26, 44, 34].into_iter().enumerate() {
                p.rounded(
                    Rect::new(26 + i as i32 * 33, (76 - h) / 2, 26, h),
                    6,
                    if i == 1 { white } else { ink },
                );
            }
        }
        DemoPage::Grid => {
            for (x, y, w, color) in [
                (27, 14, 56, ink),
                (89, 14, 26, white),
                (27, 41, 26, white),
                (59, 41, 56, ink),
            ] {
                p.rounded(Rect::new(x, y, w, 21), 4, color);
            }
        }
        DemoPage::Map => {
            // Echo the two pins and dotted ruler without a clipped bitmap
            // that would need pixel compositing throughout the list slide.
            for (x, y) in [(32, 48), (110, 28)] {
                p.rounded(Rect::new(x - 11, y - 11, 22, 22), 11, ink);
                p.image(
                    Rect::new(x - 4, y - 4, 8, 8),
                    forma::model::ImageSpec::new(forma::model::SpriteRef::new("dot", 8, 8))
                        .tint(white),
                );
            }
            for step in 0..5 {
                p.image(
                    Rect::new(48 + step * 11, 41 - step * 3, 4, 4),
                    forma::model::ImageSpec::new(forma::model::SpriteRef::new("point", 4, 4))
                        .tint(ink),
                );
            }
        }
        DemoPage::Position => {
            p.fill(Rect::new(18, 37, 108, 2), white);
            p.fill(Rect::new(71, 9, 2, 58), white);
            p.rounded(Rect::new(55, 21, 34, 34), 16, ink);
            p.image(
                Rect::new(63, 29, 18, 18),
                forma::model::ImageSpec::new(forma::model::SpriteRef::new("focus", 18, 18))
                    .tint(white),
            );
        }
        DemoPage::Typography => p.text(Rect::new(0, 13, 144, 58), "Aa", ink, typeface(42, 690)),
        DemoPage::Progress => {
            p.rounded(Rect::new(19, 30, 106, 16), 8, white);
            p.rounded(Rect::new(19, 30, 66, 16), 8, ink);
        }
        DemoPage::Collection | DemoPage::Scroll => {
            for (i, w) in [66, 44, 58].into_iter().enumerate() {
                let y = 15 + i as i32 * 18;
                p.rounded(Rect::new(30, y, 12, 12), 6, ink);
                p.rounded(Rect::new(50, y + 2, w, 8), 4, white);
            }
        }
        DemoPage::Materials | DemoPage::Overlap | DemoPage::Themes => {
            for i in 0..3 {
                p.rounded(
                    Rect::new(27 + i * 23, 13 + i * 6, 42, 38),
                    if page == DemoPage::Overlap { 18 } else { 8 },
                    [ink, 0xefa283, white][i as usize],
                );
            }
        }
        DemoPage::Modal | DemoPage::Popover => {
            p.rounded(Rect::new(33, 13, 78, 50), 8, white);
            p.rounded(Rect::new(45, 24, 45, 8), 4, ink);
            p.rounded(Rect::new(70, 40, 30, 12), 6, ink);
        }
        DemoPage::IconEditor => {
            for (i, color) in [0xf49278, ink, white, 0x869dde].into_iter().enumerate() {
                p.rounded(Rect::new(24 + 26 * i as i32, 18, 19, 40), 8, color);
            }
            p.image(
                Rect::new(102, 29, 18, 18),
                forma::model::ImageSpec::new(forma::model::SpriteRef::new("pen", 18, 18))
                    .tint(white),
            );
        }
        DemoPage::Chart | DemoPage::Activity | DemoPage::Tempo => {
            for (i, h) in [19, 34, 27, 46, 36, 24].into_iter().enumerate() {
                p.rounded(
                    Rect::new(24 + 17 * i as i32, 60 - h, 12, h),
                    6,
                    if i == 3 { white } else { ink },
                );
            }
        }
        DemoPage::Skills => {
            p.fill(Rect::new(39, 36, 66, 4), white);
            for x in [28, 60, 92] {
                p.rounded(Rect::new(x, 26, 24, 24), 12, ink);
                p.image(
                    Rect::new(x + 3, 29, 18, 18),
                    forma::model::ImageSpec::new(forma::model::SpriteRef::new("gem", 18, 18))
                        .tint(white),
                );
            }
        }
        DemoPage::Motion => {
            for i in 0..4 {
                let size = 12 + 4 * i;
                p.rounded(
                    Rect::new(21 + i * 25, 38 - size / 2, size, size),
                    (size / 2) as u8,
                    if i == 3 { ink } else { white },
                );
            }
        }
        DemoPage::Snake => {
            p.rounded(Rect::new(23, 43, 42, 14), 6, ink);
            p.rounded(Rect::new(51, 19, 14, 38), 6, ink);
            p.rounded(Rect::new(51, 19, 38, 14), 6, ink);
            p.image(
                Rect::new(100, 18, 16, 16),
                forma::model::ImageSpec::new(forma::model::SpriteRef::new("orb", 16, 16))
                    .tint(0xee6950),
            );
        }
        DemoPage::Images | DemoPage::Vectors | DemoPage::Market => {
            p.rounded(Rect::new(26, 18, 40, 40), 20, ink);
            p.rounded(Rect::new(56, 22, 58, 32), 8, white);
            p.rounded(Rect::new(78, 28, 24, 20), 6, ink);
        }
        DemoPage::Home
        | DemoPage::Experiences
        | DemoPage::PanelSettings
        | DemoPage::Music
        | DemoPage::Match
        | DemoPage::Lab
        | DemoPage::Buttons
        | DemoPage::Selection
        | DemoPage::GuildForm => {}
    }
}
