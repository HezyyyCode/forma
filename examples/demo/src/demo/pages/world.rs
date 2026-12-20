//! World-space coordinates live in the simulation. Rendering subtracts pan once,
//! so pins and the ruler stay attached to the same island on every move.
use super::super::simulation::{NODES, Simulation};
use super::*;
use forma::model::{ImageRef, Painter};

pub(super) const FIELD: Rect = Rect::new(0, 0, 512, 320);
const NIGHT: u32 = 0x10243b;
const PAPER: u32 = 0xfffcf1;

pub(super) fn terrain(p: &mut Painter<'_>, world: &Simulation) {
    let [width, height] = art::MAP_SIZE;
    let tile = art::MAP_TILE;
    let [dx, dy] = world.pan;
    for row in 0..FIELD.height / tile {
        for col in 0..FIELD.width / tile {
            let (x, y) = (col * tile, row * tile);
            let crop = Rect::new(
                x + dx + art::MAP_MARGIN,
                y + dy + art::MAP_MARGIN,
                tile,
                tile,
            );
            p.image(
                Rect::new(x, y, tile, tile),
                forma::model::ImageSpec::new(
                    forma::model::PixelImage::new(ImageRef::new("archipelago", width, height))
                        .crop(crop),
                )
                .fit(forma::model::ImageFit::Fill),
            );
        }
    }
}

pub(super) fn map(p: &mut Painter<'_>, world: &Simulation) {
    let [dx, dy] = world.pan;
    p.clip(FIELD, |p| {
        p.translate(-dx, -dy, |p| {
            for ([x, y], icon) in [
                ([35, 97], "star"),
                ([158, 258], "drop"),
                ([346, 32], "compass"),
                ([462, 79], "gem"),
                ([-100, -118], "layout"),
                ([582, 346], "star"),
                ([275, 404], "gem"),
                ([-102, 322], "compass"),
                ([594, -118], "drop"),
            ] {
                p.rounded(Rect::new(x - 16, y - 16, 32, 32), 16, NIGHT);
                p.image(
                    Rect::new(x - 9, y - 9, 18, 18),
                    forma::model::ImageSpec::new(forma::model::SpriteRef::new(icon, 18, 18))
                        .tint(0xffdc8e),
                );
            }
            if let Some(([x, y], [end_x, end_y])) = world.start.zip(world.marker) {
                let (dx, dy) = (end_x - x, end_y - y);
                let steps = (f64::from(dx).hypot(f64::from(dy)) / 14.).round() as i32;
                // A dark outline keeps the ruler legible over the pale bridges.
                for (size, color) in [(8, NIGHT), (4, PAPER)] {
                    for step in 1..steps {
                        let left = x + dx * step / steps;
                        let top = y + dy * step / steps;
                        p.image(
                            Rect::new(left - size / 2, top - size / 2, size, size),
                            forma::model::ImageSpec::new(forma::model::SpriteRef::new(
                                if size == 8 { "dot" } else { "point" },
                                size as u16,
                                size as u16,
                            ))
                            .tint(color),
                        );
                    }
                }
            }
            for (pin, color) in [(world.start, 0x54f4dd), (world.marker, 0xffc04c)] {
                if let Some([x, y]) = pin {
                    p.rounded(Rect::new(x - 13, y - 13, 26, 26), 13, NIGHT);
                    p.image(
                        Rect::new(x - 8, y - 8, 16, 16),
                        forma::model::ImageSpec::new(forma::model::SpriteRef::new("orb", 16, 16))
                            .tint(color),
                    );
                }
            }
        });
        p.fill(Rect::new(246, 158, 20, 4), NIGHT);
        p.fill(Rect::new(254, 150, 4, 20), NIGHT);
        p.fill(Rect::new(247, 159, 18, 2), PAPER);
        p.fill(Rect::new(255, 151, 2, 18), PAPER);
    });
}

const SKILLS: [(&str, forma::i18n::Key); NODES.len()] = [
    ("compass", crate::msg::pathfinder()),
    ("gem", crate::msg::geology()),
    ("drop", crate::msg::tides()),
    ("star", crate::msg::sunstone()),
    ("layers", crate::msg::deep_mine()),
    ("map", crate::msg::navigation()),
    ("motion", crate::msg::current()),
];

impl Ui {
    pub(super) fn skills(&self, p: &mut Painter<'_>, live: &Simulation) {
        let accent = self.theme.color(Color::Accent);
        let link = self.theme.color(Color::Control);
        let ink = self.theme.color(Color::Text);
        let unlocked = |i: usize| live.unlocked & (1 << i) != 0;
        for (index, &[x, y]) in NODES.iter().enumerate().skip(1) {
            let [px, py] = NODES[(index - 1) / 2];
            let mid = (x + px) / 2;
            let color = if unlocked((index - 1) / 2) {
                accent
            } else {
                link
            };
            p.fill(Rect::new(px, py - 1, mid - px, 3), color);
            p.fill(Rect::new(mid, py.min(y) - 1, 3, (y - py).abs() + 3), color);
            p.fill(Rect::new(mid, y - 1, x - mid, 3), color);
        }
        for (index, (&[x, y], &(icon, name))) in NODES.iter().zip(&SKILLS).enumerate() {
            let ready = index == 0 || unlocked((index - 1) / 2);
            let active = unlocked(index);
            let color = if active {
                self.theme.color(Color::OnAccent)
            } else if ready {
                accent
            } else {
                self.theme.color(Color::Muted)
            };
            p.rounded(
                Rect::new(x - 20, y - 20, 40, 40),
                20,
                if active { accent } else { link },
            );
            p.image(
                Rect::new(x - 9, y - 9, 18, 18),
                forma::model::ImageSpec::new(forma::model::SpriteRef::new(icon, 18, 18))
                    .tint(color),
            );
            if active {
                p.image(
                    Rect::new(x + 20, y - 20, 18, 18),
                    forma::model::ImageSpec::new(forma::model::SpriteRef::new("check", 18, 18))
                        .tint(accent),
                );
            }
            p.text(
                Rect::new(x - 54, y + 27, 108, 20),
                self.locale.text(name),
                if ready {
                    ink
                } else {
                    self.theme.color(Color::Muted)
                },
                typeface(14, 600),
            );
        }
    }
}
