use forma_model::{CursorIcon, DragPhase, MouseButton, PointerSettings, Rect, Shortcut};
use forma_render::motion::{Animator, Easing, Timeline};
use forma_render::{CanvasFrame, Direction};
use forma_runtime::input::{self, KeyRoute};
use forma_runtime::pointer::{CursorPredictor, Pointer};
use pumpkin_protocol::java::server::play::SPlayerInput;
use std::time::{Duration, Instant};

pub(super) enum KeyInput<'frame, Action> {
    Exit,
    Shortcut(Shortcut, &'frame Action),
    Scroll {
        key: Shortcut,
        point: [i32; 2],
        delta: [i32; 2],
    },
    None,
}

pub(super) struct Controls {
    yaw: f32,
    pitch: f32,
    pointer: Pointer,
    pub(super) settings: PointerSettings,
    predictor: CursorPredictor,
    hover_icon: Option<CursorIcon>,
    background: bool,
    gesture: Option<DragPhase>,
    keys: i8,
    pub(super) paging_keys: bool,
    shift_tap: bool,
    drag: Option<input::DragCapture>,
    drag_last: [i32; 2],
    pub focus: Option<usize>,
    keyboard: bool,
    pub(super) focus_memory: forma_runtime::FocusMemory,
    motion: FocusMotion,
    confirm: bool,
    punched: bool,
    held: bool,
    secondary_clicked: bool,
    secondary_held: bool,
    pub pressed: bool,
}

// A diagonal packet has one deterministic direction.
fn movement(down: i8) -> Option<Direction> {
    [
        (SPlayerInput::FORWARD, Direction::Up),
        (SPlayerInput::LEFT, Direction::Left),
        (SPlayerInput::BACKWARD, Direction::Down),
        (SPlayerInput::RIGHT, Direction::Right),
    ]
    .into_iter()
    .find_map(|(key, direction)| (down & key != 0).then_some(direction))
}

impl Controls {
    pub fn new(yaw: f32, pitch: f32, keys: i8) -> Self {
        Self {
            yaw,
            pitch,
            pointer: Pointer::default(),
            settings: PointerSettings::default(),
            predictor: CursorPredictor::default(),
            hover_icon: Some(CursorIcon::Arrow),
            background: true,
            gesture: None,
            keys,
            paging_keys: false,
            shift_tap: false,
            drag: None,
            drag_last: [0; 2],
            focus: None,
            keyboard: false,
            focus_memory: forma_runtime::FocusMemory::default(),
            motion: FocusMotion::default(),
            confirm: false,
            punched: false,
            held: false,
            secondary_clicked: false,
            secondary_held: false,
            pressed: false,
        }
    }

    pub fn sync_pointer<A>(&mut self, frame: &CanvasFrame<A>) {
        self.update_hover(frame);
        if !frame.allows_cursor_prediction() {
            self.cancel_prediction();
        } else {
            self.predictor
                .revalidate(|area| frame.pointer_path_clear(area));
        }
    }

    fn update_hover<A>(&mut self, frame: &CanvasFrame<A>) {
        if self.keyboard {
            self.predictor.reset();
            return;
        }
        let [x, y] = self.pointer.pixel().map(|v| f64::from(v) + 0.5);
        let hit = frame.pointer_at(x, y);
        self.focus = hit.target().map(|h| h.id.0);
        self.hover_icon = hit.icon();
        self.background = matches!(hit, forma_render::PointerTarget::Background);
        if !self.background {
            self.predictor.reset();
        }
    }

    pub fn cursor<A>(&self, frame: &CanvasFrame<A>) -> Option<forma_render::cursor::CursorMark> {
        if self.keyboard {
            return None;
        }
        let icon = match &self.drag {
            Some(drag) => drag.cursor(frame),
            None => self.hover_icon,
        }?;
        let point = self.predictor.display_position(self.pointer.position());
        Some(forma_render::cursor::CursorMark::new(
            point,
            icon,
            frame.cursor_style,
        ))
    }

    pub fn prediction_deadline(&self) -> Option<Duration> {
        self.predictor.prediction().map(|p| p.1)
    }

    pub fn cancel_prediction(&mut self) {
        self.predictor.reset();
    }

    pub fn sample<A>(&mut self, frame: &CanvasFrame<A>, now: Duration, round_trip: Duration) {
        if self.keyboard
            || !self.background
            || self.pressed
            || self.drag.is_some()
            || self.held
            || self.secondary_held
            || !frame.allows_cursor_prediction()
        {
            self.cancel_prediction();
            return;
        }
        self.predictor
            .sample(now, self.pointer.position(), round_trip, |area| {
                frame.pointer_path_clear(area)
            });
    }

    /// Keep physical input continuity when the camera is reused. Captures,
    /// modal history and pending presses belong to the previous screen.
    pub fn restore<Action>(
        &mut self,
        frame: &CanvasFrame<Action>,
        nav: &forma_runtime::FocusState,
    ) {
        self.focus_memory.clone_from(&nav.memory);
        let key = self
            .focus_memory
            .retarget_frame(nav.modal.as_deref(), frame, nav.key.as_deref());
        if let Some(id) = frame
            .requested_focus(None)
            .or_else(|| key.and_then(|k| frame.focus_by_key(&k)))
        {
            self.focus = Some(id);
            self.keyboard = true;
            self.cancel_prediction();
        }
    }
    pub fn mount<Action>(&mut self, frame: &CanvasFrame<Action>) {
        let initial = frame.initial_focus();
        let keyboard = self.keyboard
            || initial
                .and_then(|id| frame.target(id))
                .is_some_and(|hit| hit.focus.initial || hit.focus.request.is_some());
        *self = Self {
            pointer: self.pointer,
            held: self.held || self.punched,
            secondary_held: self.secondary_held || self.secondary_clicked,
            keyboard,
            focus: initial,
            ..Self::new(self.yaw, self.pitch, self.keys)
        };
        self.sync_pointer(frame);
    }

    pub fn pointer(&self) -> Option<(u16, u16)> {
        let [x, y] = self.pointer.pixel();
        (!self.keyboard).then_some((x, y))
    }

    pub fn look<Action>(&mut self, frame: &CanvasFrame<Action>, yaw: f32, pitch: f32) {
        if !yaw.is_finite() || !pitch.is_finite() {
            self.cancel_prediction();
            return;
        }
        let horizontal = (yaw - self.yaw + 180.0).rem_euclid(360.0) - 180.0;
        let vertical = pitch - self.pitch;
        self.yaw = yaw;
        self.pitch = pitch;
        if horizontal == 0.0 && vertical == 0.0 {
            return;
        }
        self.pointer.rotate([horizontal, vertical], self.settings);
        self.keyboard = false;
        self.update_hover(frame);
    }

    pub fn keys<'frame, Action>(
        &mut self,
        frame: &'frame CanvasFrame<Action>,
        keys: i8,
    ) -> KeyInput<'frame, Action> {
        let down = keys & !self.keys;
        let up = self.keys & !keys;
        self.keys = keys;
        if down & SPlayerInput::SNEAK != 0 {
            self.shift_tap = true;
        }
        if up & SPlayerInput::SNEAK != 0 && std::mem::take(&mut self.shift_tap) {
            return KeyInput::Exit;
        }
        // Java sends the key transition before this tick's passenger rotation.
        if up & SPlayerInput::JUMP != 0 {
            if self.drag.is_some() {
                self.gesture = Some(DragPhase::End);
                return KeyInput::None;
            }
            if self.gesture.take() == Some(DragPhase::Start) {
                self.confirm = true;
            }
        }
        if down & SPlayerInput::JUMP != 0 && self.modifiers().shift && !self.keyboard {
            self.shift_tap = false;
            self.gesture = Some(DragPhase::Start);
            self.cancel_prediction();
            return KeyInput::None;
        }
        self.confirm |= down & SPlayerInput::JUMP != 0;
        if self.confirm {
            self.cancel_prediction();
            self.shift_tap = false;
        }
        if let Some(direction) = movement(down) {
            self.shift_tap = false;
            let shortcut = Shortcut::new(direction, self.modifiers().shift);
            let pointer = self.pointer().map(|(x, y)| [i32::from(x), i32::from(y)]);
            let shortcut = if self.paging_keys
                && self.modifiers().shift
                && frame.resolve_shortcut(self.focus, shortcut).is_none()
            {
                match direction {
                    Direction::Up => Shortcut::PageUp,
                    Direction::Down => Shortcut::PageDown,
                    Direction::Left => Shortcut::Home,
                    Direction::Right => Shortcut::End,
                }
            } else {
                shortcut
            };
            match input::key(frame, self.focus, shortcut, pointer) {
                Some(KeyRoute::Activate(action)) => {
                    return KeyInput::Shortcut(shortcut, action);
                }
                Some(KeyRoute::Focus(id)) => {
                    self.focus = Some(id);
                    self.keyboard = true;
                    self.cancel_prediction();
                }
                Some(KeyRoute::Scroll { point, delta })
                    if self.drag.is_none() && down & SPlayerInput::JUMP == 0 =>
                {
                    return KeyInput::Scroll {
                        key: shortcut,
                        point,
                        delta,
                    };
                }
                Some(KeyRoute::Scroll { .. }) | None => {}
            }
        }
        KeyInput::None
    }

    pub fn use_shift(&mut self) {
        self.cancel_prediction();
        self.shift_tap = false;
    }

    pub fn punch(&mut self) {
        self.cancel_prediction();
        self.punched = true;
        self.shift_tap = false;
    }

    pub fn secondary(&mut self) {
        self.cancel_prediction();
        self.secondary_clicked = true;
        self.shift_tap = false;
    }

    pub fn modifiers(&self) -> forma_model::Modifiers {
        forma_model::Modifiers {
            shift: self.keys & SPlayerInput::SNEAK != 0,
        }
    }

    pub fn pointer_activation(&self) -> Option<(u16, u16)> {
        if self.confirm { None } else { self.pointer() }
    }

    pub fn drag_event<'a, A>(
        &mut self,
        frame: &'a CanvasFrame<A>,
    ) -> Option<(&'a A, forma_model::Input)> {
        let end = self.pointer.pixel().map(i32::from);
        if let Some(phase) = self.gesture.take() {
            self.cancel_prediction();
            if phase == DragPhase::End {
                return self.drag.take()?.event(frame, end, phase);
            }
            let Some(capture) = self
                .focus
                .filter(|_| !self.keyboard)
                .and_then(|id| input::DragCapture::begin(frame, id, end))
            else {
                self.confirm = true;
                return None;
            };
            self.drag_last = end;
            self.drag = Some(capture);
            return self.drag.as_ref()?.event(frame, end, phase);
        }
        let drag = self.drag.as_ref()?;
        if self.drag_last == end {
            return None;
        }
        self.drag_last = end;
        drag.event(frame, end, forma_model::DragPhase::Move)
    }
    pub fn finish_tick(&mut self) -> Option<(usize, MouseButton)> {
        let primary = self.confirm || (self.punched && !self.held);
        let secondary = self.secondary_clicked && !self.secondary_held;
        self.held = std::mem::take(&mut self.punched);
        self.secondary_held = std::mem::take(&mut self.secondary_clicked);
        self.confirm = false;
        self.pressed = (primary || secondary) && self.focus.is_some();
        if primary {
            self.focus.map(|id| (id, MouseButton::Primary))
        } else if secondary {
            self.focus.map(|id| (id, MouseButton::Secondary))
        } else {
            None
        }
    }

    pub fn retarget<Action>(&mut self, previous: &CanvasFrame<Action>, next: &CanvasFrame<Action>) {
        let selected = self
            .focus
            .and_then(|index| previous.targets().iter().find(|hit| hit.id.0 == index));
        let key = selected.map(|hit| hit.area.key.as_str());
        self.keyboard |= next.requested_focus(Some(previous)).is_some();
        let focus = self
            .focus_memory
            .reconcile(Some(previous), next, self.focus);
        self.focus = focus;
        if previous.modal != next.modal {
            self.cancel_prediction();
        }
        self.sync_pointer(next);
        let same_target = next
            .targets()
            .iter()
            .any(|hit| Some(hit.id.0) == self.focus && Some(hit.area.key.as_str()) == key);
        if self.drag.as_ref().is_some_and(|drag| !drag.active(next)) {
            self.drag = None;
        }
        self.pressed &= same_target;
        self.confirm &= same_target;
        self.punched &= same_target;
        self.secondary_clicked &= same_target;
    }

    pub fn focus_bounds<Action>(&mut self, frame: &CanvasFrame<Action>) -> Option<Rect> {
        let target = self.focus.and_then(|index| frame.bounds(index));
        self.motion
            .sample(target, frame.motion.focus_duration(), Instant::now())
    }
}

#[derive(Default)]
struct FocusMotion {
    target: Option<Rect>,
    transition: Option<(Animator<Rect>, Instant)>,
}

impl FocusMotion {
    fn sample(&mut self, target: Option<Rect>, duration_ms: u16, now: Instant) -> Option<Rect> {
        let mut current = self.target;
        if let Some((motion, start)) = &mut self.transition {
            let (bounds, done) =
                motion.sample(now.saturating_duration_since(*start), duration_ms == 0);
            current = Some(bounds);
            if done {
                self.transition = None;
            }
        }
        if self.target != target || duration_ms == 0 {
            self.target = target;
            self.transition = current
                .zip(target)
                .filter(|_| duration_ms > 0)
                .map(|(from, to)| {
                    (
                        Animator::new(
                            from,
                            to,
                            std::time::Duration::ZERO,
                            Timeline {
                                duration: std::time::Duration::from_millis(duration_ms.into()),
                                easing: Easing::EaseOut,
                                ..Timeline::default()
                            },
                        ),
                        now,
                    )
                });
            if self.transition.is_none() {
                return target;
            }
        }
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_model::{Node, Position, Size, Style};
    use forma_render::Atlas;

    #[test]
    fn a_drag_uses_the_final_rotation_of_each_tick_and_keeps_its_icon_outside() {
        use forma_model::Input;
        let frame = CanvasFrame::compile(
            &forma_render::Engine::default(),
            &mut Atlas::default(),
            Node::stack("root").child(
                Node::new("knob")
                    .at(490, 260)
                    .size(20, 20)
                    .on_drag(7_u8)
                    .drag_cursor(CursorIcon::Move),
            ),
        )
        .unwrap();
        let mut c = Controls::new(0., 0., 0);
        c.mount(&frame);
        c.keys(&frame, SPlayerInput::SNEAK | SPlayerInput::JUMP);
        c.look(&frame, 2., 0.);
        let event = |c: &mut Controls| {
            let Some((&7, Input::Drag(drag))) = c.drag_event(&frame) else {
                panic!("missing drag")
            };
            assert_eq!(drag.start, [6, 10]);
            assert_eq!(c.finish_tick(), None);
            (drag.phase, drag.position)
        };
        assert_eq!(event(&mut c), (DragPhase::Start, [6, 10]));
        assert!(c.drag_event(&frame).is_none());
        c.look(&frame, 4., 0.);
        assert_eq!(event(&mut c), (DragPhase::Move, [22, 10]));
        assert_eq!(c.focus, None);
        assert_eq!(
            c.cursor(&frame).unwrap().glyph,
            forma_render::cursor::glyph(CursorIcon::Move, frame.cursor_style.palette)
        );
        c.keys(&frame, SPlayerInput::SNEAK);
        c.look(&frame, 5., 0.);
        assert_eq!(event(&mut c), (DragPhase::End, [30, 10]));
        assert_eq!(
            c.cursor(&frame).unwrap().glyph,
            forma_render::cursor::glyph(CursorIcon::Arrow, frame.cursor_style.palette)
        );
        assert!(matches!(c.keys(&frame, 0), KeyInput::None));
    }

    #[test]
    fn default_prediction_is_visual_only_and_restarts_after_interaction_and_reduced_motion() {
        let mut frame = CanvasFrame::compile(
            &forma_render::Engine::default(),
            &mut Atlas::default(),
            Node::<()>::new("empty"),
        )
        .unwrap();
        let mut c = Controls::new(0., 0., 0);
        c.mount(&frame);
        for i in 0..=16 {
            if i == 6 {
                c.punch();
            }
            std::sync::Arc::make_mut(&mut frame.motion).reduced = (10..=12).contains(&i);
            c.look(&frame, i as f32, 0.);
            c.finish_tick();
            c.sample(&frame, Duration::from_millis(i * 50), Duration::ZERO);
            let x = 480 + 8 * i as u16;
            assert_eq!(c.pointer(), Some((x, 270)));
            let lead = matches!(i, 2..=5 | 9 | 15..=16);
            assert_eq!(c.prediction_deadline().is_some(), lead, "sample {i}");
            let unpredicted = forma_render::cursor::CursorMark::new(
                [x.into(), 270.],
                CursorIcon::Arrow,
                frame.cursor_style,
            );
            assert_eq!(c.cursor(&frame).unwrap() != unpredicted, lead);
        }
    }

    #[test]
    fn a_rebind_keeps_free_motion_but_a_thin_control_blocks_the_lead() {
        let frame = |left| {
            CanvasFrame::compile(
                &forma_render::Engine::default(),
                &mut Atlas::default(),
                Node::stack("page").child(Node::new("thin").at(left, 260).size(1, 20).on_click(())),
            )
            .unwrap()
        };
        let first = frame(100);
        let moved = frame(200);
        let blocked = frame(506);
        let mut c = Controls::new(0.0, 0.0, 0);
        c.mount(&first);
        let mut current = &first;
        for i in 0..=3 {
            c.look(current, i as f32, 0.);
            c.sample(
                current,
                Duration::from_millis(50 * i),
                Duration::from_millis(32),
            );
            let next = if i % 2 == 0 { &moved } else { &first };
            c.retarget(current, next);
            current = next;
        }
        assert_eq!(c.pointer_activation(), Some((504, 270)));
        assert_eq!(c.prediction_deadline(), Some(Duration::from_millis(250)));
        assert_eq!(
            c.cursor(current).unwrap(),
            forma_render::cursor::CursorMark::new(
                [507.2, 270.],
                CursorIcon::Arrow,
                current.cursor_style
            )
        );
        c.retarget(current, &blocked);
        assert!(c.prediction_deadline().is_none());
        assert_eq!(c.pointer_activation(), Some((504, 270)));
        assert_eq!(c.focus, None);
        c.punch();
        assert_eq!(c.finish_tick(), None);
    }

    #[test]
    fn replacement_drops_captures_even_when_the_next_control_has_the_same_key() {
        let frame = |action| {
            CanvasFrame::compile(
                &forma_render::Engine::default(),
                &mut Atlas::default(),
                Node::new("same").on_click(action).on_drag(action),
            )
            .unwrap()
        };
        let old = frame(1_u8);
        let next = frame(2);
        let mut controls = Controls::new(0., 0., 0);
        controls.mount(&old);
        controls.look(&old, 1., 2.);
        let point = controls.pointer();
        controls.keys(&old, SPlayerInput::SNEAK | SPlayerInput::JUMP);
        assert!(controls.drag_event(&old).is_some());
        assert!(controls.drag.is_some());
        controls.punch();
        controls.secondary();
        controls.mount(&next);
        assert_eq!(controls.pointer(), point);
        assert!(matches!(controls.keys(&next, 0), KeyInput::None));
        assert_eq!(controls.finish_tick(), None);
        controls.punch();
        assert_eq!(controls.finish_tick(), Some((0, MouseButton::Primary)));
    }

    #[test]
    fn a_new_mount_uses_its_own_initial_focus_and_ignores_a_held_confirmation() {
        let mut preferred = Node::new("preferred").height(20).on_click(2_u8);
        preferred.focus.initial = true;
        let frame = CanvasFrame::compile(
            &forma_render::Engine::default(),
            &mut Atlas::default(),
            Node::column("page")
                .child(Node::new("other").height(20).on_click(1))
                .child(preferred),
        )
        .unwrap();
        let mut controls = Controls::new(0., 0., 0);
        controls.mount(&frame);
        assert_eq!(controls.focus, Some(1));
        controls.keys(&frame, SPlayerInput::JUMP);
        controls.mount(&frame);
        controls.keys(&frame, SPlayerInput::JUMP);
        assert_eq!(controls.finish_tick(), None);
        controls.keys(&frame, 0);
        controls.keys(&frame, SPlayerInput::JUMP);
        assert_eq!(controls.finish_tick(), Some((1, MouseButton::Primary)));
    }

    #[test]
    fn simultaneous_keys_do_not_scroll_past_a_bound_direction() {
        let tree = Node::column("viewport")
            .scrollable(forma_model::ScrollAxis::Vertical)
            .child(
                Node::new("volume")
                    .height(640)
                    .on_click(0)
                    .on_shortcut(Direction::Left, 1)
                    .on_shortcut(Shortcut::ShiftLeft, 2),
            );
        let frame = CanvasFrame::compile(
            &forma_render::Engine::default(),
            &mut Atlas::default(),
            tree,
        )
        .unwrap();
        let mut controls = Controls::new(0., 0., 0);
        controls.focus = frame.traverse(None, false);
        let diagonal = SPlayerInput::LEFT | SPlayerInput::BACKWARD;

        assert!(matches!(
            controls.keys(&frame, SPlayerInput::BACKWARD),
            KeyInput::Scroll {
                key: Shortcut::Down,
                point: [480, 270],
                delta: [0, 24]
            }
        ));
        assert!(matches!(
            controls.keys(&frame, SPlayerInput::BACKWARD),
            KeyInput::None
        ));
        controls.keys(&frame, 0);
        assert!(matches!(
            controls.keys(&frame, diagonal),
            KeyInput::Shortcut(Shortcut::Left, &1)
        ));
        controls.keys(&frame, 0);
        controls.paging_keys = true;
        assert!(matches!(
            controls.keys(&frame, SPlayerInput::BACKWARD | SPlayerInput::SNEAK),
            KeyInput::Scroll {
                key: Shortcut::PageDown,
                ..
            }
        ));
        assert!(matches!(controls.keys(&frame, 0), KeyInput::None));
        assert!(matches!(
            controls.keys(&frame, diagonal | SPlayerInput::SNEAK),
            KeyInput::Shortcut(Shortcut::ShiftLeft, &2)
        ));
        assert!(matches!(controls.keys(&frame, 0), KeyInput::None));
        assert!(matches!(
            controls.keys(&frame, SPlayerInput::JUMP | SPlayerInput::BACKWARD),
            KeyInput::None
        ));
        assert_eq!(controls.finish_tick(), Some((0, MouseButton::Primary)));
    }

    #[test]
    fn keyboard_focus_tracks_a_keyed_tab_when_its_position_and_message_change() {
        use forma::widgets::{tabs, text};
        use forma_model::{Input, Response, Theme};
        use forma_render::Engine;
        let page = |active, items: [(&'static str, &'static str); 2], audio| {
            let tree = tabs(
                items.map(|(key, label)| (key, text(label))),
                active,
                move |key| if key == "audio" { audio } else { 2 },
            )
            .key("mode")
            .resolve(&Theme::default().with_font(forma_model::Font::Native))
            .unwrap();
            CanvasFrame::compile(&Engine::default(), &mut Atlas::default(), tree).unwrap()
        };
        let previous = page("audio", [("audio", "Audio"), ("video", "Video")], 1);
        let next = page("video", [("video", "Video"), ("audio", "Sound")], 3);
        let mut controls = Controls::new(0., 0., 0);
        controls.keys(&previous, SPlayerInput::RIGHT);
        assert_eq!(
            previous
                .action(controls.focus.unwrap())
                .unwrap()
                .dispatch(&Input::Confirm),
            Response::Message(1)
        );
        controls.retarget(&previous, &next);
        let focus = controls.focus.unwrap();
        assert_eq!(next.target(focus).unwrap().area.key, "mode/audio");
        assert_eq!(
            next.action(focus).unwrap().dispatch(&Input::Confirm),
            Response::Message(3)
        );
    }

    #[test]
    fn keyboard_focus_returns_to_the_modal_opener_after_reordering() {
        use forma_model::Role;
        use forma_render::Engine;
        let frame =
            |view| CanvasFrame::compile(&Engine::default(), &mut Atlas::default(), view).unwrap();
        let button = |key: &str, action: u8| {
            Node::new(key)
                .styled(Style {
                    height: Size::Px(32),
                    ..Style::default()
                })
                .on_click(action)
        };
        let opener = button("launch", 1);
        let other = button("other", 2);
        let page = frame(Node::new("page").child(opener.clone()).child(other.clone()));
        let modal = frame(
            Node::new("modal")
                .role(Role::Modal)
                .child(button("cancel", 3)),
        );
        let updated = frame(Node::new("updated").child(other).child(opener));
        let mut controls = Controls::new(0., 0., 0);
        controls.keys(&page, SPlayerInput::RIGHT);
        assert_eq!(controls.focus, Some(0));
        controls.retarget(&page, &modal);
        assert_eq!(controls.focus, Some(0));
        controls.retarget(&modal, &updated);
        assert_eq!(controls.focus, Some(1));
    }

    #[test]
    fn hiding_the_pressed_target_cancels_activation_and_preserves_new_focus() {
        let mut atlas = Atlas::default();
        let view = Node::new("root")
            .child(
                Node::new("first")
                    .dynamic()
                    .styled(Style {
                        height: Size::Px(32),
                        ..Style::default()
                    })
                    .on_click(1_u8),
            )
            .child(
                Node::new("second")
                    .styled(Style {
                        height: Size::Px(32),
                        ..Style::default()
                    })
                    .on_click(2),
            );
        let frame =
            CanvasFrame::compile(&forma_render::Engine::default(), &mut atlas, view).unwrap();
        let hidden = frame
            .patched(
                atlas.index(),
                forma_render::FramePatch::default().translate("first", -960, 0),
            )
            .unwrap();
        let mut controls = Controls::new(0., 0., 0);
        controls.keys(&frame, SPlayerInput::RIGHT | SPlayerInput::JUMP);
        assert_eq!(controls.focus, Some(0));
        controls.punch();
        controls.retarget(&frame, &hidden);
        assert_eq!(controls.focus, Some(1));
        assert_eq!(controls.finish_tick(), None);
        controls.retarget(&hidden, &frame);
        assert_eq!(controls.focus, Some(1));
        assert!(!controls.pressed);
    }

    #[test]
    fn focus_motion_retargets_without_jumping_and_respects_reduced_motion() {
        let mut motion = FocusMotion::default();
        let start = Instant::now();
        let middle = start + std::time::Duration::from_millis(50);
        let first = Some(Rect::new(0, 0, 24, 24));
        let second = Some(Rect::new(80, 0, 24, 24));
        assert_eq!(motion.sample(first, 100, start), first);
        assert_eq!(motion.sample(second, 100, start), first);
        assert_eq!(motion.sample(first, 100, middle).unwrap().left, 70);
        assert_eq!(motion.sample(first, 0, middle), first);
        assert_eq!(motion.sample(None, 100, middle), None);
    }

    #[test]
    fn rotation_wraps_and_the_tick_resolves_one_action_after_motion() {
        let button = |left, action: u8| {
            Node::new(action.to_string())
                .styled(Style {
                    position: Position::Fixed(left, 260),
                    width: Size::Px(20),
                    height: Size::Px(20),
                    ..Style::default()
                })
                .on_click(action)
        };
        let view = Node::new("root")
            .child(button(470, 0))
            .child(button(490, 1));
        let frame = CanvasFrame::compile(
            &forma_render::Engine::default(),
            &mut Atlas::default(),
            view,
        )
        .unwrap();
        let mut controls = Controls::new(179.0, 0.0, 0);
        assert_eq!(controls.pointer(), Some((480, 270)));
        controls.punch();
        controls.look(&frame, -179.0, 0.0);
        assert_eq!(controls.pointer.position()[0], 496.0);
        assert_eq!(controls.finish_tick(), Some((1, MouseButton::Primary)));
        controls.punch();
        assert_eq!(controls.finish_tick(), None);
        assert_eq!(controls.finish_tick(), None);
        controls.keys(&frame, SPlayerInput::LEFT | SPlayerInput::JUMP);
        assert_eq!(controls.pointer(), None);
        assert_eq!(controls.finish_tick(), Some((0, MouseButton::Primary)));
        controls.keys(&frame, SPlayerInput::LEFT | SPlayerInput::JUMP);
        assert_eq!(controls.finish_tick(), None);
        controls.look(&frame, -178.0, 0.0);
        assert_eq!(controls.pointer(), Some((504, 270)));
        assert_eq!(controls.focus, Some(1));
        controls.look(&frame, f32::NAN, 100.0);
        assert_eq!(controls.pointer.position()[0], 504.0);
        assert!(matches!(
            controls.keys(&frame, SPlayerInput::SNEAK),
            KeyInput::None
        ));
        assert!(controls.modifiers().shift);
        assert!(matches!(controls.keys(&frame, 0), KeyInput::Exit));
    }
}
