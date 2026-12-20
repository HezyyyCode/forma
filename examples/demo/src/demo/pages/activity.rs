use super::*;
use forma::layout::CustomLayout;
use forma::model::HitBehavior;

const WEEK: [(forma::i18n::Key, i32); 7] = [
    (msg::mon(), 3),
    (msg::tue(), 5),
    (msg::wed(), 4),
    (msg::thu(), 7),
    (msg::fri(), 6),
    (msg::sat(), 9),
    (msg::sunday(), 8),
];
const PADDING: i32 = 16;
const FULL: i32 = 452;
const COMPACT: i32 = 298;

fn column(width: i32) -> i32 {
    (width - 2 * PADDING) / WEEK.len() as i32
}

pub(crate) struct Bars;

impl CustomLayout for Bars {
    fn arrange(&self, bounds: Rect, children: &[&Node]) -> Result<Vec<Rect>, EngineError> {
        if children.len() != WEEK.len() {
            return Err(EngineError::InvalidState("expected a bar for each day"));
        }
        let step = bounds.width / WEEK.len() as i32;
        Ok(WEEK
            .into_iter()
            .enumerate()
            .map(|(index, (_, hours))| {
                let height = bounds.height * hours / 10;
                Rect::new(
                    bounds.left + step * index as i32 + 7,
                    bounds.bottom() - height,
                    step - 14,
                    height,
                )
            })
            .collect())
    }
}

impl Demo {
    pub(crate) fn select_day(&mut self, local: Option<[i32; 2]>, compact: bool) {
        let width = if compact { COMPACT } else { FULL };
        self.selection = if let Some([x, _]) = local {
            ((x - PADDING) / column(width)).clamp(0, WEEK.len() as i32 - 1) as u8
        } else {
            (self.selection + 1) % WEEK.len() as u8
        };
    }
}

impl Ui {
    fn weekly_chart(&self, width: i32, crop: bool, selected: usize) -> Widget {
        let (day, hours) = WEEK[selected];
        let day = self.locale.text(day);
        let caption = format!("{day}   {}", self.locale.plain(msg::hours(hours)));
        let step = column(width);
        let accent = self.theme.color(Color::Accent);
        let bars = group(
            "bars",
            Layout::Custom("bars".into()),
            WEEK.iter().enumerate().map(|(i, (name, _))| {
                Widget::new(name.id()).styled(Style {
                    appearance: forma::model::Appearance {
                        background: Some(Background::solid(if i == selected {
                            accent
                        } else {
                            self.theme.color(Color::Control)
                        })),
                        corners: Corners::uniform(8),
                        ..Default::default()
                    },
                    ..Style::default()
                })
            }),
        );
        let mut card = stack(
            "chart",
            [at(
                bars,
                PADDING as i16,
                68,
                (width - 2 * PADDING) as u16,
                100,
            )],
        )
        .draw(|p| {
            p.rounded(
                Rect::new(0, 0, width, 212),
                16,
                self.theme.color(Color::SurfaceRaised),
            );
            let x = if crop { -17 } else { 16 };
            p.image(
                Rect::new(x, 12, 64, 64),
                forma::model::ImageSpec::new(forma::model::SpriteRef::new("circle", 64, 64))
                    .tint(self.theme.color(Color::Control)),
            );
            p.image(
                Rect::new(x + 16, 28, 32, 32),
                forma::model::ImageSpec::new(forma::model::SpriteRef::new("mark", 32, 32))
                    .tint(accent),
            );
            let mut heading = typeface(18, 640);
            heading.align = TextAlign::Start;
            p.text(
                Rect::new(96, 32, width - 188, 26),
                if width == FULL {
                    self.locale.text(msg::time_outdoors())
                } else {
                    self.locale.text(msg::trails())
                },
                self.theme.color(Color::Text),
                heading,
            );
            p.text(
                Rect::new(width - 106, 34, 96, 24),
                caption,
                accent,
                typeface(16, 650),
            );
        })
        .foreground(|p| {
            p.fill(
                Rect::new(PADDING, 169, width - PADDING * 2, 1),
                self.theme.color(Color::Control),
            );
            for (i, (label, _)) in WEEK.iter().enumerate() {
                let x = PADDING + step * i as i32;
                p.text(
                    Rect::new(x, 179, step, 22),
                    self.locale.text(*label),
                    if selected == i {
                        accent
                    } else {
                        self.theme.color(Color::Muted)
                    },
                    typeface(14, 550),
                );
            }
            p.mask(
                Rect::new(PADDING + selected as i32 * step + step / 2 - 2, 200, 3, 3),
                [0, 90, 0, 90, 255, 90, 0, 90, 0],
                accent,
            );
        })
        .role(Role::Button)
        .named(self.locale.plain(msg::outdoor_hours(day, hours)))
        .on_click(Action::Press);
        card.style.width = Size::Percent(100);
        card.style.height = Size::Px(212);
        card
    }

    pub(super) fn activity(&self, mode: u8, crop: u8, compact: u8, selected: u8) -> Widget {
        let width = if compact == 0 { FULL } else { COMPACT };
        let chart = |width| self.weekly_chart(width, crop != 0, usize::from(selected));
        let responsive = chart(COMPACT).at_width(FULL as u16, chart(FULL));
        let cover = Widget::new("shield").hit(if mode == 0 {
            HitBehavior::PassThrough
        } else {
            HitBehavior::Block
        });
        let plot = stack("plot", [responsive, at(cover, 0, 0, width as u16, 212)]);
        stack(
            "activity",
            [at(plot, ((472 - width) / 2) as i16, 6, width as u16, 212)],
        )
    }
}
