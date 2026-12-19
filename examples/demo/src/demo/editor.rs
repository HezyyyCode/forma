use super::{Action, Demo, PageState};
use forma::model::{Direction, DragEvent, DragPhase, EngineError, Input};
use std::{collections::VecDeque, sync::Arc};

pub(crate) const SIDE: usize = 16;
pub(crate) const CELL: i32 = 20;
pub(crate) const COLORS: [u32; 8] = [
    0x64dcb9, 0x75bdfb, 0xb096fa, 0xff91be, 0xffda75, 0xff855d, 0xfffbef, 0x1e2a4c,
];
const HISTORY: usize = 32;
type Pixels = [[u8; SIDE]; SIDE];
type Cell = [usize; 2];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Editor {
    frames: VecDeque<Arc<Pixels>>,
    index: usize,
    stroke: Option<(Arc<Pixels>, Option<Cell>)>,
    pub origin: Option<Cell>,
    pub cursor: Option<Cell>,
}

impl Default for Editor {
    fn default() -> Self {
        let design = [
            b"0000000000000000",
            b"0000000000555000",
            b"0000000005555500",
            b"0000000005555500",
            b"0000070000555000",
            b"0000777000000000",
            b"0007727700700000",
            b"0022222227770000",
            b"0222222222222000",
            b"0000000000000000",
            b"0011111111111100",
            b"0000111111100000",
            b"0000000000000000",
            b"0000022222220000",
            b"0002222220000000",
            b"0000000000000000",
        ];
        let initial = design.map(|row| row.map(|c| c - b'0'));
        Self {
            frames: VecDeque::from([Arc::new(initial)]),
            index: 0,
            origin: None,
            stroke: None,
            cursor: None,
        }
    }
}

impl Editor {
    pub fn pixels(&self) -> &Pixels {
        self.stroke
            .as_ref()
            .map_or(&self.frames[self.index], |(pixels, _)| pixels)
    }
    #[cfg(any(feature = "build", target_arch = "wasm32"))]
    pub fn rgba(&self) -> Vec<u8> {
        self.pixels()
            .iter()
            .flatten()
            .flat_map(|&pixel| {
                if pixel == 0 {
                    [0; 4]
                } else {
                    let [_, r, g, b] = COLORS[usize::from(pixel - 1)].to_be_bytes();
                    [r, g, b, 255]
                }
            })
            .collect()
    }
    pub fn history(&self) -> [bool; 2] {
        [self.index > 0, self.index + 1 < self.frames.len()]
    }
    pub fn cancel(&mut self) {
        self.origin = None;
        self.cursor = None;
        self.stroke = None;
    }

    fn commit(&mut self, next: Pixels) {
        if self.pixels() == &next {
            return;
        }
        self.frames.truncate(self.index + 1);
        self.frames.push_back(Arc::new(next));
        if self.frames.len() > HISTORY + 1 {
            self.frames.pop_front();
        }
        self.index = self.frames.len() - 1;
    }

    // Sampled drags may skip cells. Fill gaps within the grid and commit one
    // undo step on release. A lost capture discards the unfinished stroke.
    fn stroke(&mut self, event: DragEvent, ink: u8) {
        match event.phase {
            DragPhase::Cancel => {
                self.stroke = None;
                return;
            }
            DragPhase::Start => {
                self.cancel();
                self.stroke = Some((Arc::clone(&self.frames[self.index]), None));
            }
            _ => {}
        }
        let Some((pixels, last)) = &mut self.stroke else {
            return;
        };
        let cell = cell_at(event.position);
        if let Some(point) = cell {
            line(Arc::make_mut(pixels), last.unwrap_or(point), point, ink);
        }
        *last = cell;
        if event.phase == DragPhase::End
            && let Some((pixels, _)) = self.stroke.take()
        {
            self.commit(*pixels);
        }
    }

    fn draw(&mut self, point: Cell, tool: u8, ink: u8) {
        let mut next = *self.pixels();
        let [x, y] = point;
        match tool {
            0 => next[y][x] = ink,
            1 => {
                let Some([from_x, from_y]) = self.origin.take() else {
                    self.origin = Some(point);
                    return;
                };
                line(&mut next, [from_x, from_y], point, ink);
            }
            2 => {
                let old = next[y][x];
                if old == ink {
                    return;
                }
                let mut stack = vec![point];
                next[y][x] = ink;
                while let Some([x, y]) = stack.pop() {
                    for [col, row] in [
                        [x.saturating_sub(1), y],
                        [x + 1, y],
                        [x, y.saturating_sub(1)],
                        [x, y + 1],
                    ] {
                        if col < SIDE && row < SIDE && next[row][col] == old {
                            next[row][col] = ink;
                            stack.push([col, row]);
                        }
                    }
                }
            }
            _ => next[y][x] = 0,
        }
        self.commit(next);
    }
}

fn cell_at(point: [i32; 2]) -> Option<Cell> {
    point
        .iter()
        .all(|v| (0..SIDE as i32 * CELL).contains(v))
        .then(|| point.map(|v| (v / CELL) as usize))
}

fn line(pixels: &mut Pixels, [from_x, from_y]: Cell, [x, y]: Cell, ink: u8) {
    let steps = from_x.abs_diff(x).max(from_y.abs_diff(y)).max(1);
    for i in 0..=steps {
        let mix = |a, b| (a * (steps - i) + b * i + steps / 2) / steps;
        pixels[mix(from_y, y)][mix(from_x, x)] = ink;
    }
}

impl Demo {
    pub(crate) fn handle_input(
        &mut self,
        action: Action,
        input: &Input,
    ) -> Result<(), EngineError> {
        if let (
            Action::Activate,
            Input::Drag(event),
            Some(editor),
            PageState::IconEditor { tool, ink },
        ) = (action, input, &mut self.editor, &self.page_state)
            && matches!(tool, 0 | 3)
        {
            Arc::make_mut(editor).stroke(*event, if *tool == 0 { *ink + 1 } else { 0 });
            return Ok(());
        }
        self.interact(action, input.local())
    }

    pub(crate) fn edit(
        &mut self,
        action: Action,
        local: Option<[i32; 2]>,
    ) -> Result<(), EngineError> {
        let (Some(editor), PageState::IconEditor { tool, ink }) =
            (&mut self.editor, &self.page_state)
        else {
            return Err(EngineError::InvalidState("missing drawing"));
        };
        let editor = Arc::make_mut(editor);
        match action {
            Action::Activate => {
                let cell = match local {
                    Some(point) => {
                        editor.cursor = None;
                        cell_at(point)
                            .ok_or_else(|| EngineError::Field("outside the drawing".into()))?
                    }
                    None => {
                        let Some(cursor) = editor.cursor else {
                            editor.cursor = Some([SIDE / 2; 2]);
                            return Ok(());
                        };
                        cursor
                    }
                };
                editor.draw(cell, *tool, *ink + 1);
            }
            Action::Direction(direction) => {
                let [x, y] = editor.cursor.unwrap_or([SIDE / 2; 2]);
                // Stepping off the grid releases the directional binding for focus navigation.
                editor.cursor = match direction {
                    Direction::Left if x > 0 => Some([x - 1, y]),
                    Direction::Up if y > 0 => Some([x, y - 1]),
                    Direction::Right if x + 1 < SIDE => Some([x + 1, y]),
                    Direction::Down if y + 1 < SIDE => Some([x, y + 1]),
                    _ => None,
                };
            }
            Action::Clear => {
                editor.cancel();
                editor.commit([[0; SIDE]; SIDE]);
            }
            Action::Undo if editor.origin.is_some() => editor.origin = None,
            Action::Undo if editor.history()[0] => editor.index -= 1,
            Action::Redo if editor.history()[1] => {
                editor.cancel();
                editor.index += 1;
            }
            _ => return Err(EngineError::Field("invalid drawing action".into())),
        }
        Ok(())
    }
}
