//! A recent consecutive world tick is required before delegating a segment.
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct GameClock {
    last: Option<(i64, Instant)>,
    stable: bool,
}

impl GameClock {
    pub fn observe(&mut self, age: i64, now: Instant) {
        self.stable = self.last.is_some_and(|(previous, at)| {
            age.checked_sub(previous) == Some(1)
                && (30..=75).contains(&now.saturating_duration_since(at).as_millis())
        });
        self.last = Some((age, now));
    }

    pub fn tick(&self, now: Instant) -> Option<u16> {
        let (age, at) = self.last?;
        (self.stable && now.saturating_duration_since(at) < Duration::from_millis(100))
            .then(|| age.rem_euclid(24000) as u16)
    }
}

#[test]
fn requires_a_recent_consecutive_tick_across_day_wrap() {
    let mut clock = GameClock::default();
    let start = Instant::now();
    let t = |ms| start + Duration::from_millis(ms);
    clock.observe(23999, start);
    assert_eq!(clock.tick(start), None);
    clock.observe(24000, t(50));
    assert_eq!(clock.tick(t(60)), Some(0));
    assert_eq!(clock.tick(t(150)), None);
    clock.observe(24001, t(180));
    assert_eq!(clock.tick(t(180)), None);
    clock.observe(24003, t(230));
    assert_eq!(clock.tick(t(230)), None);
    clock.observe(24004, t(280));
    assert_eq!(clock.tick(t(280)), Some(4));
}
