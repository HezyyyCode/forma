#[cfg(any(feature = "build", target_arch = "wasm32"))]
use super::FramePatch;
use super::{Action, Color, Demo, EngineError, Rect, Theme, Ui, Widget, at, live, stack};
use crate::msg;
use forma::model::{Affine2, Layer, Shape};
use forma::render::DisplayList;

struct Tempo {
    bars: DisplayList,
    hand: Affine2,
    marker: Affine2,
}

impl Demo {
    fn tempo(&self, theme: &Theme) -> Result<Tempo, EngineError> {
        let tick = self.tempo_tick();
        let bars = DisplayList::record(|painter| {
            for column in 0..24 {
                let height = 24 + ((column * 13 + 7) % 11) * 6;
                let color = if column <= tick {
                    Color::Accent
                } else {
                    Color::Control
                };
                painter.rounded(
                    Rect::new(4 + column * 19, 98 - height, 12, height),
                    4,
                    theme.color(color),
                );
            }
        });
        Ok(Tempo {
            bars,
            hand: Affine2::rotation(f64::from(tick) * std::f64::consts::TAU / 24.)?,
            marker: Affine2::translation(19 * tick, (tick % 4 - 2).abs() * 3),
        })
    }

    #[cfg(any(feature = "build", target_arch = "wasm32"))]
    pub(super) fn tempo_patch(&self, previous: &Self) -> Option<FramePatch> {
        if self.live.paused != previous.live.paused || self.status != previous.status {
            return None;
        }
        let tempo = self.tempo(&Ui::new(self).theme).ok()?;
        Some(
            FramePatch::default()
                .redraw("beat", tempo.bars)
                .transform("hand", tempo.hand)
                .transform("playhead", tempo.marker),
        )
    }
}

impl Ui {
    fn tempo_stage(&self, demo: &Demo, exit: &str) -> Widget {
        let track = self.theme.color(Color::Control);
        let (label, action) = if demo.reduced_motion() {
            (self.locale.text(msg::step_forward()), Action::Step)
        } else if demo.live.paused {
            (self.locale.text(msg::resume()), Action::Pause)
        } else {
            (self.locale.text(msg::pause()), Action::Pause)
        };
        let stage = stack(
            "tempo-stage",
            [
                at(self.primary("play", label, action), 56, 156, 164, 44),
                at(
                    self.button(exit, self.locale.text(msg::exit()), Action::Back),
                    252,
                    156,
                    164,
                    44,
                ),
            ],
        );
        stage.draw(|painter| {
            painter.gradient(
                Rect::new(12, 114, 449, 4),
                track,
                self.theme.color(Color::SurfaceRaised),
                4,
            )
        })
    }

    pub(super) fn tempo_dialog(&self, demo: &Demo, exit: &str) -> Result<Widget, EngineError> {
        let tempo = demo.tempo(&self.theme)?;
        let accent = self.theme.color(Color::Accent);
        let dial = Widget::new("dial").try_draw(|painter| {
            painter.shape(
                Rect::new(0, 0, 144, 144),
                &Shape::Circle,
                self.theme.color(Color::SurfaceRaised),
            )?;
            for mark in 0..24 {
                let (sin, cos) = (f64::from(mark) * std::f64::consts::TAU / 24.).sin_cos();
                let point = |radius: f64| {
                    [
                        (72. + sin * radius).round() as i16,
                        (72. - cos * radius).round() as i16,
                    ]
                };
                painter.line(
                    point(if mark % 6 == 0 { 49. } else { 56. }),
                    point(61.),
                    2,
                    self.theme.color(Color::Muted),
                )?;
            }
            Ok(())
        })?;
        let hand = Widget::new("hand")
            .layer(Layer {
                transform: tempo.hand,
                pivot: Some([6, 46]),
                opacity: if demo.live.paused { 128 } else { 255 },
                ..Default::default()
            })
            .draw(|painter| {
                painter.fill(Rect::new(4, 0, 4, 46), accent);
                painter.rounded(Rect::new(0, 40, 12, 12), 4, accent);
            });
        let dialog = self
            .dialog(demo, self.tempo_stage(demo, exit))
            .child(at(self.glass("clock", Color::Surface), 508, 92, 284, 260))
            .child(at(dial, 578, 116, 144, 144))
            .child(at(
                self.accent(
                    "beat-state",
                    if demo.reduced_motion() {
                        self.locale.text(msg::manual())
                    } else if demo.live.paused {
                        self.locale.text(msg::paused())
                    } else {
                        self.locale.text(msg::live())
                    },
                ),
                578,
                282,
                144,
                24,
            ))
            .child(at(live::canvas("beat", tempo.bars), 24, 118, 456, 108))
            .child(at(hand, 644, 142, 12, 52));
        let marker = Widget::new("playhead")
            .layer(Layer {
                transform: tempo.marker,
                ..Default::default()
            })
            .draw(|painter| painter.rounded(Rect::new(0, 0, 12, 12), 4, accent));
        Ok(dialog.child(at(marker, 28, 216, 12, 12)))
    }
}
