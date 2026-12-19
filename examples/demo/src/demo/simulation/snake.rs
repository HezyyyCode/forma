use super::Point;
use forma::render::motion::FixedStep;
use std::{collections::VecDeque, time::Duration};

pub(super) const STEP: Duration = Duration::from_millis(150);
pub(crate) const CELL: i32 = 16;
const COLUMNS: i32 = 32;
const ROWS: i32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SnakeState {
    Running,
    Lost,
    Won,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snake {
    pub body: VecDeque<Point>,
    pub food: Point,
    pub result: SnakeState,
    heading: Point,
    turns: VecDeque<Point>,
    clock: FixedStep,
}

impl Default for Snake {
    fn default() -> Self {
        Self {
            body: VecDeque::from([[13, 10], [12, 10], [11, 10], [10, 10]]),
            food: [19, 10],
            heading: [1, 0],
            turns: VecDeque::new(),
            clock: FixedStep::default(),
            result: SnakeState::Running,
        }
    }
}

impl Snake {
    pub(super) fn next_step(&self) -> Duration {
        self.clock.until_next(STEP)
    }

    pub(super) fn advance(&mut self, delta: Duration) {
        for _ in 0..self.clock.advance(delta, STEP) {
            self.step();
        }
    }

    pub(super) fn steer(&mut self, turn: Point) {
        let [left, top] = self.turns.back().copied().unwrap_or(self.heading);
        if turn != [0, 0] && self.turns.len() < 2 && left * turn[0] + top * turn[1] == 0 {
            self.turns.push_back(turn);
        }
    }
    fn step(&mut self) {
        if self.result != SnakeState::Running {
            return;
        }
        if let Some(turn) = self.turns.pop_front() {
            self.heading = turn;
        }
        let [left, top] = self.body[0];
        let next = [left + self.heading[0], top + self.heading[1]];
        let eat = next == self.food;
        if !(0..COLUMNS).contains(&next[0])
            || !(0..ROWS).contains(&next[1])
            || self
                .body
                .iter()
                .take(self.body.len() - usize::from(!eat))
                .any(|part| *part == next)
        {
            self.result = SnakeState::Lost;
            return;
        }
        self.body.push_front(next);
        if !eat {
            self.body.pop_back();
            return;
        }
        let mut occupied = [false; (COLUMNS * ROWS) as usize];
        for [left, top] in &self.body {
            occupied[(top * COLUMNS + left) as usize] = true;
        }
        let offset = (self.body.len() * 197) % occupied.len();
        if let Some(cell) = (0..occupied.len())
            .map(|index| (index + offset) % occupied.len())
            .find(|&index| !occupied[index])
        {
            self.food = [cell as i32 % COLUMNS, cell as i32 / COLUMNS];
        } else {
            self.result = SnakeState::Won;
        }
    }
}

#[test]
fn final_free_cell_wins_and_a_vacating_tail_is_safe() {
    let mut snake = Snake {
        body: VecDeque::from([[0, 0], [0, 1], [1, 1], [1, 0]]),
        ..Snake::default()
    };
    snake.step();
    assert_eq!(snake.body[0], [1, 0]);
    snake.body = (0..ROWS)
        .flat_map(|row| (0..COLUMNS).map(move |column| [column, row]))
        .filter(|cell| *cell != [1, 0])
        .collect();
    snake.food = [1, 0];
    snake.step();
    assert_eq!(snake.result, SnakeState::Won);
    assert_eq!(snake.body.len(), 640);
}
