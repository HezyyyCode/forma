//! World trajectories are independent of the panel's content refresh clock.
use super::{Options, Panel, Panels, Plane, Point};
use crate::{Error, WorldPanelId, lock};
use forma_model::Motion;
use std::time::{Duration, Instant};

/// The center in blocks, orientation in degrees, width in blocks and text alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelPose {
    /// Absolute center within the current world.
    pub position: [f64; 3],
    /// Yaw and pitch. Billboard modes still constrain these angles.
    pub rotation: [f32; 2],
    /// Physical width.
    pub width: f64,
    /// Text display opacity.
    pub opacity: u8,
}
impl PanelPose {
    fn read(o: &Options) -> Self {
        Self {
            position: [o.position.x, o.position.y, o.position.z],
            rotation: [o.yaw, o.pitch],
            width: o.width,
            opacity: o.opacity,
        }
    }
    fn apply(self, o: &mut Options) {
        let [x, y, z] = self.position;
        o.position = Point::new(x, y, z);
        [o.yaw, o.pitch] = self.rotation;
        o.width = self.width;
        o.opacity = self.opacity;
    }
    fn mix(self, b: Self, t: f64) -> Self {
        let t = t.clamp(0., 1.);
        if t == 1. {
            return b;
        }
        let lerp = |x: f64, y: f64| x + (y - x) * t;
        Self {
            position: std::array::from_fn(|i| lerp(self.position[i], b.position[i])),
            rotation: std::array::from_fn(|i| {
                let a = f64::from(self.rotation[i]);
                (a + ((f64::from(b.rotation[i]) - a + 180.).rem_euclid(360.) - 180.) * t) as f32
            }),
            width: lerp(self.width, b.width),
            opacity: lerp(self.opacity.into(), b.opacity.into()).round() as u8,
        }
    }
}
/// A path of absolute destinations, each with its own timing.
#[must_use]
#[derive(Clone, Debug)]
pub struct PanelMotion {
    steps: Vec<(PanelPose, Motion)>,
    looping: bool,
}
impl PanelMotion {
    /// Start with the current panel pose as the implicit origin.
    pub fn to(pose: PanelPose, motion: Motion) -> Self {
        Self {
            steps: vec![(pose, motion)],
            looping: false,
        }
    }
    /// Append a destination.
    pub fn then(mut self, pose: PanelPose, motion: Motion) -> Self {
        self.steps.push((pose, motion));
        self
    }
    /// Repeat from the original position. End at the origin for a seamless loop.
    pub fn repeat_forever(mut self) -> Self {
        self.looping = true;
        self
    }
    fn sample(&self, mut from: PanelPose, elapsed: Duration, length: u128) -> (PanelPose, bool) {
        let mut ms = elapsed.as_millis();
        if self.looping && length != 0 {
            ms %= length
        }
        for &(to, m) in &self.steps {
            let duration = u128::from(m.duration_ms);
            if ms < duration {
                return (
                    from.mix(to, m.easing.apply(ms as f64 / duration as f64)),
                    false,
                );
            }
            ms -= duration;
            from = to;
        }
        (from, true)
    }
}
pub(super) struct Movement {
    path: PanelMotion,
    origin: PanelPose,
    start: Instant,
    due: Instant,
    sampled: Instant,
    interpolation: i32,
    length: u128,
    paused: Option<Instant>,
}
impl Panels {
    pub(crate) fn pose(&self, id: WorldPanelId) -> Result<PanelPose, Error> {
        Ok(PanelPose::read(&lock(self.get(id)?.as_ref()).options))
    }
    pub(crate) fn animate(&self, id: WorldPanelId, path: PanelMotion) -> Result<(), Error> {
        let slot = self.get(id)?;
        let mut panel = lock(&slot);
        if panel.options.interactive {
            return Err(Error::Unavailable(
                "panel motion requires a read-only panel",
            ));
        }
        let mut next = panel.options.clone();
        let mut length = 0;
        for &(pose, m) in &path.steps {
            pose.apply(&mut next);
            Plane::new(&next, panel.frame.profile())?;
            length += u128::from(m.duration_ms)
        }
        if length == 0 || panel.options.motion == forma_render::motion::MotionPolicy::Reduced {
            self.apply_options(id, &mut panel, next)?;
            self.stop_move(&mut panel);
            return Ok(());
        }
        let now = Instant::now();
        panel.movement = Some(Box::new(Movement {
            path,
            origin: PanelPose::read(&panel.options),
            start: now,
            due: now,
            sampled: now,
            interpolation: panel
                .movement
                .as_ref()
                .map_or(panel.options.interpolation, |m| m.interpolation),
            length,
            paused: None,
        }));
        lock(&self.0).moving.insert(id);
        Ok(())
    }
    pub(super) fn stop_move(&self, panel: &mut Panel) {
        if panel.movement.take().is_some() {
            lock(&self.0).moving.remove(&panel.id);
        }
    }
    pub(crate) fn control_move(&self, id: WorldPanelId, pause: Option<bool>) -> Result<(), Error> {
        let slot = self.get(id)?;
        let mut panel = lock(&slot);
        let now = Instant::now();
        if let Some(m) = &mut panel.movement {
            match pause {
                None => self.stop_move(&mut panel),
                Some(true) => {
                    m.paused.get_or_insert(m.sampled);
                    lock(&self.0).moving.remove(&id);
                }
                Some(false) => {
                    if let Some(p) = m.paused.take() {
                        m.start += now.saturating_duration_since(p);
                        m.due = now;
                        m.sampled = now;
                        lock(&self.0).moving.insert(id);
                    }
                }
            }
        }
        Ok(())
    }
    pub(super) fn advance_panels(&self, now: Instant, mut failed: impl FnMut(Error)) {
        let active: Vec<_> = {
            let g = lock(&self.0);
            g.moving.iter().filter_map(|id| g.get(*id)).collect()
        };
        for slot in active {
            let panel = &mut *lock(&slot);
            let Some(m) = &mut panel.movement else {
                continue;
            };
            if m.paused.is_some() || m.due > now {
                continue;
            }
            let elapsed = now.saturating_duration_since(m.start);
            let (pose, done) = m.path.sample(m.origin, elapsed, m.length);
            let delay = panel.options.motion.next(true, None).unwrap_or_default();
            m.sampled = now;
            let rem = elapsed.as_nanos() % delay.as_nanos().max(1);
            m.due = now + delay.saturating_sub(std::time::Duration::from_nanos(rem as u64));
            let mut next = panel.options.clone();
            pose.apply(&mut next);
            next.interpolation = if done {
                m.interpolation
            } else {
                (delay.as_millis() / 50).min(59) as i32
            };
            if let Err(e) = self.apply_options(panel.id, panel, next) {
                self.stop_move(panel);
                if !matches!(e, Error::Expired) {
                    failed(e)
                }
            } else if done {
                self.stop_move(panel)
            }
        }
    }
}

#[test]
fn path_uses_absolute_time_and_shortest_rotation() {
    let origin = PanelPose {
        position: [0.; 3],
        rotation: [350., 0.],
        width: 2.,
        opacity: 255,
    };
    let dest = PanelPose {
        position: [64., 4., 0.],
        rotation: [10., 0.],
        width: 4.,
        opacity: 0,
    };
    let step = Motion::ease_out_ms(100).easing(forma_model::Easing::Linear);
    let path = PanelMotion::to(dest, step).then(origin, step);
    let ms = Duration::from_millis;
    let (mid, done) = path.sample(origin, ms(50), 200);
    assert!(!done);
    assert_eq!(mid.position, [32., 2., 0.]);
    assert_eq!(mid.rotation, [360., 0.]);
    assert_eq!(mid.opacity, 128);
    assert_eq!(path.sample(origin, ms(100), 200), (dest, false));
    assert_eq!(path.sample(origin, ms(999), 200), (origin, true));
    assert_eq!(
        path.repeat_forever().sample(origin, ms(2050), 200),
        (mid, false)
    );
    assert_eq!(
        PanelMotion::to(dest, Motion::immediate()).sample(origin, ms(0), 0),
        (dest, true)
    );
}
