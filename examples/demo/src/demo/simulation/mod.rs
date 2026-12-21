mod snake;

use super::{Action, Demo, DemoPage};
use forma::model::EngineError;
use forma::render::{
    Direction,
    motion::{Easing, Repeat, Timeline},
};
use snake::STEP;
pub(crate) use snake::{CELL, Snake, SnakeState};
use std::time::Duration;

pub(super) const TEMPO_BEAT: Duration = Duration::from_millis(200);
const PROFILE_INTERVAL: Duration = Duration::from_secs(2);
type Point = [i32; 2];
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Simulation {
    pub elapsed: Duration,
    pub paused: bool,
    pub snake: Option<Snake>,
    pub pan: Point,
    pub start: Option<Point>,
    pub marker: Option<Point>,
    pub selected: usize,
    pub unlocked: u16,
    pub taps: u32,
}

pub(crate) const NODES: [Point; 7] = [
    [56, 160],
    [192, 80],
    [192, 240],
    [392, 36],
    [392, 114],
    [392, 192],
    [392, 270],
];

impl DemoPage {
    #[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
    pub(crate) fn profile_interval(self) -> Option<Duration> {
        (self == Self::Home).then_some(PROFILE_INTERVAL)
    }

    pub(crate) fn is_live_screen(self) -> bool {
        matches!(
            self,
            Self::Snake | Self::Chart | Self::Map | Self::Skills | Self::Motion
        )
    }
}

fn vector(direction: Direction) -> Point {
    match direction {
        Direction::Up => [0, -1],
        Direction::Down => [0, 1],
        Direction::Left => [-1, 0],
        Direction::Right => [1, 0],
    }
}

impl Simulation {
    pub fn motion(&self) -> [i32; 2] {
        let timeline = Timeline {
            duration: Duration::from_secs(3),
            easing: Easing::EaseOut,
            repeat: Repeat::Forever,
            alternate: true,
            ..Timeline::default()
        };
        let (phase, _) = timeline.sample(self.elapsed, false);
        Self::arc(phase)
    }
    pub fn arc(phase: f64) -> Point {
        [
            (phase * 344.).round() as i32,
            (phase * (1. - phase) * -400.).round() as i32,
        ]
    }
    pub fn can_unlock(&self) -> bool {
        self.selected == 0 || self.unlocked & (1 << ((self.selected - 1) / 2)) != 0
    }
    pub fn interact(
        &mut self,
        page: DemoPage,
        action: Action,
        local: Option<Point>,
    ) -> Result<(), EngineError> {
        match (page, action) {
            (DemoPage::Snake, Action::Pause)
                if self
                    .snake
                    .as_ref()
                    .is_some_and(|snake| snake.result != SnakeState::Running) =>
            {
                self.snake = Some(Snake::default());
                self.paused = false;
            }
            (DemoPage::Snake | DemoPage::Chart | DemoPage::Motion, Action::Pause) => {
                self.paused = !self.paused
            }
            (DemoPage::Motion, Action::Activate) => self.taps = self.taps.saturating_add(1),
            (DemoPage::Snake, Action::Direction(direction)) => {
                self.snake.get_or_insert_default().steer(vector(direction))
            }
            (DemoPage::Snake, Action::Activate) => {
                let snake = self.snake.get_or_insert_default();
                if snake.result != SnakeState::Running {
                    *snake = Snake::default();
                    self.paused = false;
                } else if let Some([left, top]) = local {
                    let [head_x, head_y] = snake.body[0];
                    let (dx, dy) = (left / CELL - head_x, top / CELL - head_y);
                    snake.steer(if dx.abs() > dy.abs() {
                        [dx.signum(), 0]
                    } else {
                        [0, dy.signum()]
                    });
                } else {
                    self.paused = !self.paused;
                }
            }
            (DemoPage::Map, Action::Direction(direction)) => {
                for (axis, delta) in self.pan.iter_mut().zip(vector(direction)) {
                    *axis = (*axis + delta * crate::art::MAP_TILE)
                        .clamp(-crate::art::MAP_MARGIN, crate::art::MAP_MARGIN);
                }
            }
            (DemoPage::Map, Action::Activate) => {
                let [left, top] = local.unwrap_or([256, 160]);
                // The first mark anchors the ruler. Later clicks move only the end.
                self.start = self.start.or(self.marker);
                self.marker = Some([left + self.pan[0], top + self.pan[1]]);
            }
            (DemoPage::Chart, Action::Activate) => {
                self.selected = (local.unwrap_or([256, 0])[0] / 32).clamp(0, 15) as usize
            }
            (DemoPage::Chart | DemoPage::Skills, Action::Direction(direction)) => {
                let count = if page == DemoPage::Skills {
                    NODES.len()
                } else {
                    16
                };
                self.selected = (self.selected
                    + if matches!(direction, Direction::Up | Direction::Left) {
                        count - 1
                    } else {
                        1
                    })
                    % count;
            }
            (DemoPage::Skills, Action::Activate) => {
                if let Some([left, top]) = local {
                    let Some(index) = NODES.iter().position(|[node_x, node_y]| {
                        (node_x - left).abs() <= 23 && (node_y - top).abs() <= 23
                    }) else {
                        return Ok(());
                    };
                    self.selected = index;
                }
                if self.can_unlock() {
                    self.unlocked |= 1 << self.selected;
                }
            }
            _ => return Err(EngineError::Field("invalid live action".into())),
        }
        Ok(())
    }
}

impl Demo {
    pub(crate) fn next_update(&self) -> Option<Duration> {
        if self.live.paused {
            return None;
        }
        match self.page() {
            DemoPage::Home if !self.status().is_empty() => Some(
                PROFILE_INTERVAL
                    .saturating_sub(self.live.elapsed)
                    .max(Duration::from_millis(1)),
            ),
            DemoPage::Motion if !self.reduced_motion() => Some(Duration::from_millis(50)),
            DemoPage::Tempo if !self.reduced_motion() => {
                // Keep the next deadline on the beat grid even after a late frame.
                let phase = self.live.elapsed.as_millis() % TEMPO_BEAT.as_millis();
                TEMPO_BEAT.checked_sub(Duration::from_millis(phase as u64))
            }
            DemoPage::Chart => Some(Duration::from_millis(
                500 - self.live.elapsed.as_millis() as u64 % 500,
            )),
            DemoPage::Snake => match &self.live.snake {
                Some(snake) if snake.result != SnakeState::Running => None,
                Some(snake) => Some(snake.next_step()),
                None => Some(STEP),
            },
            _ => None,
        }
    }
    pub(super) fn tempo_tick(&self) -> i32 {
        (self.live.elapsed.as_millis() / TEMPO_BEAT.as_millis() % 24) as i32
    }

    #[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
    pub(crate) fn advance_server(&mut self, delta: Duration, timer: bool) {
        // Live native dialogs cannot refresh faster than one beat. Never skip a
        // visible beat to catch up after a slow server tick.
        if self.page() == DemoPage::Tempo {
            if timer {
                self.advance(TEMPO_BEAT);
            }
        } else {
            self.advance(delta);
        }
    }

    pub(crate) fn advance(&mut self, delta: Duration) {
        if self.next_update().is_none() {
            return;
        }
        self.live.elapsed = self.live.elapsed.saturating_add(delta);
        match self.page() {
            DemoPage::Home if self.live.elapsed >= PROFILE_INTERVAL => {
                self.live.elapsed = Duration::ZERO;
                self.status = crate::msg::blank();
            }
            DemoPage::Snake => {
                self.live.snake.get_or_insert_default().advance(delta);
            }
            _ => {}
        }
    }
}

#[test]
fn tempo_corrects_early_and_late_samples_and_preserves_pause() {
    let mut demo = Demo::new(DemoPage::Tempo);
    let ms = Duration::from_millis;
    for (delta, tick, remaining) in [
        (195, 0, 5),
        (16, 1, 189),
        (199, 2, 190),
        (190, 3, 200),
        (4200, 0, 200),
    ] {
        demo.advance(ms(delta));
        assert_eq!(demo.tempo_tick(), tick);
        assert_eq!(demo.next_update(), Some(ms(remaining)));
    }
    demo.apply(Action::Pause).unwrap();
    demo.advance(ms(500));
    assert_eq!(demo.tempo_tick(), 0);
    assert_eq!(demo.next_update(), None);
    demo.apply(Action::Pause).unwrap();
    demo.player_reduced_motion = true;
    demo.apply(Action::Step).unwrap();
    assert_eq!(demo.tempo_tick(), 1);
    assert_eq!(demo.next_update(), None);
}

#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
#[test]
fn tempo_advances_once_per_server_wake_and_never_on_input() {
    let mut demo = Demo::new(DemoPage::Tempo);
    for (i, delay) in [201, 249, 249, 251, 480, 207].into_iter().enumerate() {
        demo.advance_server(Duration::from_millis(delay), true);
        demo.advance_server(Duration::from_millis(150), false);
        assert_eq!(demo.tempo_tick(), i as i32 + 1);
    }
}

#[test]
fn side_actions_do_not_use_button_coordinates() {
    let mut map = Demo::new(DemoPage::Map);
    map.apply(Action::Direction(Direction::Right)).unwrap();
    map.interact(Action::ApplySelection, Some([3, 5])).unwrap();
    assert_eq!(map.live.marker, Some([256 + crate::art::MAP_TILE, 160]));
    map.interact(Action::Activate, Some([3, 5])).unwrap();
    assert_eq!(map.live.marker, Some([3 + crate::art::MAP_TILE, 5]));

    let mut skills = Demo::new(DemoPage::Skills);
    skills
        .interact(Action::ApplySelection, Some([3, 5]))
        .unwrap();
    skills.apply(Action::Direction(Direction::Right)).unwrap();
    skills
        .interact(Action::ApplySelection, Some([3, 5]))
        .unwrap();
    assert_eq!(skills.live.unlocked, 3);
}

#[test]
fn snake_rejects_reversals_and_stops_on_collision() {
    let mut game = Demo::new(DemoPage::Snake);
    game.apply(Action::Direction(Direction::Left)).unwrap();
    game.advance(Duration::from_secs(50));
    assert_eq!(game.live.snake.as_ref().unwrap().body[0], [17, 10]);
    game.apply(Action::Pause).unwrap();
    let paused = game.clone();
    game.advance(STEP);
    assert_eq!(game, paused);
    game.apply(Action::Pause).unwrap();
    game.advance(STEP * 2);
    assert_eq!(game.live.snake.as_ref().unwrap().body.len(), 5);
    for _ in 0..25 {
        game.advance(STEP);
    }
    assert_eq!(game.next_update(), None);
    assert_eq!(game.live.snake.as_ref().unwrap().result, SnakeState::Lost);
    game.apply(Action::Activate).unwrap();
    assert_eq!(game.next_update(), Some(STEP));
}
