//! Canvas position and bounded visual prediction. Never feed a display sample back into picking.
use forma_model::{CANVAS_HEIGHT, CANVAS_WIDTH, PointerSettings, Rect};
use forma_render::cursor::snapped_position;
use std::time::Duration;

/// Real pointer coordinates in continuous logical canvas pixels.
#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    position: [f32; 2],
}

impl Default for Pointer {
    fn default() -> Self {
        Self {
            position: [f32::from(CANVAS_WIDTH / 2), f32::from(CANVAS_HEIGHT / 2)],
        }
    }
}

impl Pointer {
    /// Apply a relative camera rotation after the adapter unwraps yaw.
    pub fn rotate(&mut self, degrees: [f32; 2], settings: PointerSettings) {
        if !degrees.into_iter().all(f32::is_finite) {
            return;
        }
        for (((p, d), gain), limit) in self
            .position
            .iter_mut()
            .zip(degrees)
            .zip(settings.sensitivity())
            .zip([CANVAS_WIDTH, CANVAS_HEIGHT])
        {
            *p = (*p + d * gain).clamp(0., f32::from(limit) - 0.25);
        }
    }

    /// Unpredicted visual coordinates.
    pub fn position(self) -> [f32; 2] {
        self.position
    }

    /// Logical pixel used for all presses, drags and scroll operations.
    pub fn pixel(self) -> [u16; 2] {
        self.position.map(|v| v as u16)
    }
}

/// Two missing client ticks invalidate an estimate.
pub const PREDICTION_TIMEOUT: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug)]
struct Sample {
    time: Duration,
    point: [f32; 2],
}

/// Displacement per client tick. Packet arrival intervals can jitter even when
/// successive ticks cover exactly the same distance.
#[derive(Clone, Copy, Debug)]
struct Step {
    delta: [f32; 2],
    distance: f32,
    millis: f32,
    change: Option<f32>,
}

impl Step {
    fn project(&mut self, previous: Self, round_trip: Duration) -> Option<[f32; 2]> {
        let distance = self.distance;
        let prior = previous.distance;
        let [x, y] = self.delta;
        let direction = (x * previous.delta[0] + y * previous.delta[1]) / (distance * prior);
        let ratio = distance.min(prior) / distance.max(prior);
        if direction <= 0.9 || ratio <= 0.5 {
            return None;
        }

        // A late packet followed by an early one should not oscillate between
        // two speeds. Estimate the tick period over both intervals.
        let period = (previous.millis + self.millis) * 0.5;
        let change = distance - prior;
        self.change = Some(change);
        let (horizon, limit) = if previous.change.is_some() {
            // Only compensate a small fraction of the smoothed keep-alive RTT.
            // A slow connection must never cause an unbounded extrapolation.
            let rtt_ms = round_trip.as_millis().min(64) as f32;
            (16.0 + rtt_ms / 8.0, 6.0)
        } else {
            (12.0, 3.0)
        };
        let fraction = (horizon / period).min(0.5);

        // Two changes in the same direction support a bounded acceleration
        // estimate. Otherwise average small variations, never coasting through
        // a slowdown at the previous speed.
        let travel = match previous.change {
            Some(last) if last * change > 0.0 => {
                let trend = change.abs().min(last.abs()).copysign(change);
                distance + 0.5 * trend * (1.0 + fraction)
            }
            _ => ((distance + prior) * 0.5).min(distance),
        };
        // Taper the lead before the hard turn and speed cutoffs. Apply this
        // after limiting distance so it also works for fast swipes.
        let confidence = ((direction - 0.9) / 0.09).min(1.0) * ((ratio - 0.5) / 0.3).min(1.0);
        let scale = (travel * fraction).min(limit) * confidence / distance;
        Some(self.delta.map(|d| d * scale))
    }
}

fn inside([x, y]: [f32; 2]) -> bool {
    (0.0..f32::from(CANVAS_WIDTH)).contains(&x) && (0.0..f32::from(CANVAS_HEIGHT)).contains(&y)
}

fn swept(from: [f32; 2], to: [f32; 2]) -> Rect {
    let pixel = |[x, y]: [f32; 2]| Rect::new(x as i32, y as i32, 1, 1);
    pixel(from).union(pixel(to))
}

/// Short visual lead for a free canvas cursor. The measured point is never
/// filtered or replaced. Hosts sample once per client tick, including at rest.
#[derive(Debug, Default)]
pub struct CursorPredictor {
    last: Option<Sample>,
    step: Option<Step>,
    lead: Option<[f32; 2]>,
}

impl CursorPredictor {
    /// Cancel projection after a discontinuity or interaction.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Return the tentative display point and the deadline for a stationary correction.
    pub fn prediction(&self) -> Option<([f32; 2], Duration)> {
        Some((
            self.lead?,
            self.last?.time.saturating_add(PREDICTION_TIMEOUT),
        ))
    }

    /// Never reuse a previous tick's lead after receiving fresh rotation input.
    pub fn display_position(&self, measured: [f32; 2]) -> [f32; 2] {
        match (self.last, self.lead) {
            (Some(sample), Some(to)) if sample.point == measured => to,
            _ => measured,
        }
    }

    /// Check the existing lead against a refreshed hit map without advancing
    /// time. Return the measured point if the host needs to correct its display.
    pub fn revalidate(&mut self, clear: impl FnOnce(Rect) -> bool) -> Option<[f32; 2]> {
        let measured = self.last?.point;
        if clear(swept(measured, self.lead?)) {
            return None;
        }
        self.reset();
        Some(measured)
    }

    /// Sample an uncaptured pointer in empty space, using a monotonic timestamp.
    /// Supply the connection's smoothed round-trip time or zero when unknown.
    /// Only a plausible lead invokes the guard, once for its entire swept area.
    pub fn sample(
        &mut self,
        now: Duration,
        point: [f32; 2],
        round_trip: Duration,
        clear: impl FnOnce(Rect) -> bool,
    ) {
        self.lead = None;
        if !inside(point) {
            self.reset();
            return;
        }
        let Some(last) = self.last.replace(Sample { time: now, point }) else {
            return;
        };
        let dt = now.saturating_sub(last.time);
        if !(Duration::from_millis(25)..PREDICTION_TIMEOUT).contains(&dt) {
            self.step = None;
            return;
        }
        let delta = [point[0] - last.point[0], point[1] - last.point[1]];
        let distance = delta[0].hypot(delta[1]);
        // The subtitle encodes half-pixel cells. Ignore sub-cell noise.
        if distance < 0.5 {
            self.step = None;
            return;
        }
        let mut step = Step {
            delta,
            distance,
            millis: dt.as_secs_f32() * 1000.0,
            change: None,
        };
        let offset = self
            .step
            .and_then(|previous| step.project(previous, round_trip));
        self.step = Some(step);
        if let Some([dx, dy]) = offset {
            let to = [point[0] + dx, point[1] + dy];
            if !inside(to) {
                self.reset();
                return;
            }
            // Keep the measured history, but skip scene traversal and expiry
            // scheduling when the subtitle would encode the very same cell.
            if snapped_position(point) == snapped_position(to) {
                return;
            }
            if clear(swept(point, to)) {
                self.lead = Some(to);
            } else {
                self.reset();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(xs: &[f32], ping_ms: u64) -> CursorPredictor {
        let mut p = CursorPredictor::default();
        for (tick, x) in xs.iter().enumerate() {
            p.sample(
                Duration::from_millis(50 * tick as u64),
                [*x, 40.0],
                Duration::from_millis(ping_ms),
                |_| true,
            );
        }
        p
    }

    #[test]
    fn steady_motion_adapts_to_latency_without_chasing_arrival_jitter() {
        for (ping, lead) in [(0, 3.2), (32, 4.0), (64, 4.8), (10_000, 4.8)] {
            let mut p = CursorPredictor::default();
            for (i, ms) in [0, 30, 100, 130, 200, 230].into_iter().enumerate() {
                let x = 10.0 * i as f32;
                p.sample(
                    Duration::from_millis(ms),
                    [x, 40.0],
                    Duration::from_millis(ping),
                    |_| true,
                );
                if i < 2 {
                    assert!(p.prediction().is_none());
                    continue;
                }
                let (point, deadline) = p.prediction().unwrap();
                let expected = if i == 2 { 2.4 } else { lead };
                assert!((point[0] - x - expected).abs() < 0.001);
                assert_eq!(deadline, Duration::from_millis(ms + 100));
            }
        }
    }

    #[test]
    fn acceleration_requires_a_trend_and_braking_shortens_the_lead() {
        let ahead = |xs: &[f32]| trace(xs, 32).prediction().unwrap().0[0] - xs[3];
        let steady = ahead(&[0., 10., 20., 30.]);
        assert!(ahead(&[0., 8., 17., 27.]) > steady);
        assert!(ahead(&[0., 12., 23., 33.]) < steady);
        assert!(ahead(&[0., 10., 18., 28.]) <= steady);
        assert!(ahead(&[0., 14., 28., 36.]) < 1.0);
        assert!(trace(&[0., 10., 20., 24.], 64).prediction().is_none());
    }

    #[test]
    fn subcell_leads_skip_hit_testing_and_keep_the_measured_history() {
        let mut p = trace(&[10., 10.75], 0);
        p.sample(
            Duration::from_millis(100),
            [11.5, 40.],
            Duration::ZERO,
            |_| panic!("the lead stays in the same cell"),
        );
        assert!(p.prediction().is_none());
        p.sample(
            Duration::from_millis(150),
            [12.25, 40.],
            Duration::from_millis(64),
            |_| true,
        );
        assert!(p.prediction().is_some());
    }

    #[test]
    fn a_refresh_rechecks_the_whole_path_without_moving_the_sample() {
        let mut p = trace(&[10., 30., 50., 70.], 150);
        let point = [70., 40.];
        assert_eq!(p.display_position(point), [76., 40.]);
        assert_eq!(p.display_position([72., 40.]), [72., 40.]);
        assert_eq!(p.revalidate(|_| true), None);
        assert_eq!(p.revalidate(|r| !r.contains(73.5, 40.5)), Some(point));
        assert_eq!(p.display_position(point), point);
        assert_eq!(p.prediction(), None);
    }

    #[test]
    fn distance_cap_is_radial_and_a_turn_or_edge_never_keeps_a_stale_lead() {
        let mut p = CursorPredictor::default();
        for i in 0..4 {
            p.sample(
                Duration::from_millis(50 * i),
                [12. * i as f32, 16. * i as f32],
                Duration::MAX,
                |_| true,
            );
        }
        let [x, y] = p.prediction().unwrap().0;
        assert!(((x - 36.).hypot(y - 48.) - 6.).abs() < 0.001);
        p.sample(
            Duration::from_millis(200),
            [52., 36.],
            Duration::MAX,
            |_| panic!("turn must not query the scene"),
        );
        assert!(p.prediction().is_none());
        for x in [959., 960., f32::NAN, f32::INFINITY] {
            assert!(trace(&[929., 939., 949., x], 32).prediction().is_none());
        }
    }

    #[test]
    fn finite_gains_and_fractional_motion() {
        for v in [0., -1., f32::NAN, f32::INFINITY] {
            assert!(PointerSettings::default().with_sensitivity(v, 1.).is_err());
        }
        let mut p = Pointer::default();
        let settings = PointerSettings::default().with_sensitivity(1., 2.).unwrap();
        p.rotate([0.5, 0.5], settings);
        assert_eq!(p.position(), [480.5, 271.]);
        p.rotate([f32::NAN, 1.], settings);
        assert_eq!(p.pixel(), [480, 271]);
        p.rotate([-900., 900.], settings);
        assert_eq!(p.pixel(), [0, 539]);
    }

    #[test]
    fn prediction_has_no_inertia_or_authority() {
        let steady = || {
            let mut p = CursorPredictor::default();
            for i in 0..3 {
                p.sample(
                    Duration::from_millis(i * 50),
                    [i as f32 * 20., 5.],
                    Duration::ZERO,
                    |_| true,
                );
            }
            p
        };
        assert_eq!(
            steady().prediction(),
            Some(([43., 5.], Duration::from_millis(200)))
        );
        for (ms, x) in [
            (150, 40.),
            (150, 20.),
            (110, 60.),
            (300, 60.),
            (0, 60.),
            (150, 125.),
        ] {
            let mut p = steady();
            p.sample(Duration::from_millis(ms), [x, 5.], Duration::ZERO, |_| true);
            assert_eq!(p.prediction(), None);
        }
        let mut p = steady();
        p.sample(
            Duration::from_millis(150),
            [60., 5.],
            Duration::ZERO,
            |area| !area.contains(61.5, 5.5),
        );
        assert_eq!(p.prediction(), None);
    }
}
