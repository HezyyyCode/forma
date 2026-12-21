//! A mount owns its first declaration until presentation, then one live clock.
use super::{EventContext, spec::Document};
use crate::Error;
use std::time::{Duration, Instant};

pub(super) type Wake = Box<dyn FnOnce(&EventContext<'_>) -> Result<(), Error> + Send>;

pub(super) enum Phase {
    Pending {
        origin: Option<u8>,
        initial: Box<Document>,
        wake: Option<(Duration, Wake)>,
    },
    /// The first frame is being prepared. Timers may be replaced or cancelled,
    /// but they are not dispatched until publication succeeds.
    Starting {
        started: Instant,
        wake: Option<(Instant, Wake)>,
    },
    Live {
        started: Instant,
        wake: Option<(Instant, Wake)>,
    },
    Closed,
}

fn deadline(now: Instant, delay: Duration) -> Result<Instant, Error> {
    now.checked_add(delay)
        .ok_or(Error::InvalidInput("deadline exceeds clock range"))
}

impl Phase {
    pub fn pending(origin: Option<u8>, initial: Document) -> Self {
        Self::Pending {
            origin,
            initial: Box::new(initial),
            wake: None,
        }
    }

    /// Resolve relative deadlines before publishing anything to the client.
    pub fn begin(&mut self, now: Instant) -> Result<Document, Error> {
        let Self::Pending { wake, .. } = self else {
            return Err(Error::Expired);
        };
        let due = wake
            .as_ref()
            .map(|(delay, _)| deadline(now, *delay))
            .transpose()?;
        let Self::Pending { initial, wake, .. } = std::mem::replace(self, Self::Closed) else {
            return Err(Error::Expired);
        };
        *self = Self::Starting {
            started: now,
            wake: due.zip(wake).map(|(due, (_, callback))| (due, callback)),
        };
        Ok(*initial)
    }

    pub fn presented(&mut self) -> Result<(), Error> {
        let Self::Starting { started, wake } = self else {
            return Err(Error::Expired);
        };
        *self = Self::Live {
            started: *started,
            wake: wake.take(),
        };
        Ok(())
    }

    pub fn started(&self) -> Option<Instant> {
        match self {
            Self::Live { started, .. } => Some(*started),
            _ => None,
        }
    }

    pub fn schedule(&mut self, now: Instant, delay: Duration, callback: Wake) -> Result<(), Error> {
        match self {
            Self::Pending { wake, .. } => {
                deadline(now, delay)?;
                *wake = Some((delay, callback));
            }
            Self::Starting { wake, .. } | Self::Live { wake, .. } => {
                *wake = Some((deadline(now, delay)?, callback))
            }
            Self::Closed => return Err(Error::Expired),
        }
        Ok(())
    }

    /// The program queue already holds deadlines relative to the mount clock.
    /// Re-registering its head must never restart the remaining delay.
    pub fn schedule_at(&mut self, elapsed: Duration, callback: Wake) -> Result<Instant, Error> {
        let Self::Live { started, wake } = self else {
            return Err(Error::Expired);
        };
        let due = deadline(*started, elapsed)?;
        *wake = Some((due, callback));
        Ok(due)
    }

    pub fn cancel(&mut self) {
        match self {
            Self::Pending { wake, .. } => *wake = None,
            Self::Starting { wake, .. } | Self::Live { wake, .. } => *wake = None,
            Self::Closed => {}
        }
    }

    pub fn next_wake(&self) -> Option<Instant> {
        match self {
            Self::Live {
                wake: Some((due, _)),
                ..
            } => Some(*due),
            _ => None,
        }
    }

    // A task collected at the start of a tick may have been replaced by an earlier callback.
    pub fn take_due(&mut self, now: Instant) -> Option<Wake> {
        let Self::Live { wake, .. } = self else {
            return None;
        };
        wake.take_if(|(due, _)| *due <= now)
            .map(|(_, callback)| callback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_model::Node;

    fn pending() -> Phase {
        Phase::pending(
            Some(4),
            Document {
                post_effects: Default::default(),
                publication: None,
                view: std::sync::Arc::new(crate::declaration::Declaration::new(
                    Node::new("initial").into(),
                )),
                actions: None,
            },
        )
    }

    #[test]
    fn a_pending_timer_starts_with_the_first_frame_and_cannot_start_twice() {
        let now = Instant::now();
        let delay = Duration::from_secs(2);
        let mut phase = pending();
        phase.schedule(now, delay, Box::new(|_| Ok(()))).unwrap();
        assert_eq!(phase.next_wake(), None);
        let presented = now + delay * 10;
        let first = phase.begin(presented).unwrap();
        assert!(phase.begin(presented).is_err());
        assert_eq!(phase.started(), None);
        assert_eq!(phase.next_wake(), None);
        phase.presented().unwrap();
        let mut live = phase;
        assert_eq!(first.view.key, "initial");
        assert_eq!(live.started(), Some(presented));
        assert_eq!(live.next_wake(), Some(presented + delay));
        assert!(live.take_due(presented).is_none());
        assert!(live.take_due(presented + delay).is_some());
        assert!(live.take_due(presented + delay).is_none());
        assert!(live.begin(presented).is_err());
        assert!(live.presented().is_err());
    }

    #[test]
    fn program_wake_keeps_the_original_deadline_across_new_input() {
        let now = Instant::now();
        let mut live = pending();
        live.begin(now).unwrap();
        live.presented().unwrap();
        let elapsed = Duration::from_millis(300);
        for _ in 0..4 {
            let due = live.schedule_at(elapsed, Box::new(|_| Ok(()))).unwrap();
            assert_eq!(due, now + elapsed);
        }
        assert!(live.take_due(now + elapsed).is_some());
        assert!(live.take_due(now + elapsed).is_none());
        assert!(
            live.schedule_at(Duration::MAX, Box::new(|_| Ok(())))
                .is_err()
        );
        assert!(live.next_wake().is_none());
    }

    #[test]
    fn an_already_collected_wake_cannot_take_its_replacement() {
        let now = Instant::now();
        let delay = Duration::from_secs(1);
        let mut live = pending();
        live.begin(now).unwrap();
        live.schedule(now, delay, Box::new(|_| Ok(()))).unwrap();
        live.cancel();
        live.presented().unwrap();
        assert_eq!(live.next_wake(), None);
        live.schedule(now, Duration::ZERO, Box::new(|_| Ok(())))
            .unwrap();
        let collected = live.next_wake().unwrap();
        live.schedule(now, delay, Box::new(|_| Ok(()))).unwrap();
        assert!(live.take_due(collected).is_none());
        assert_eq!(live.next_wake(), Some(now + delay));
        live.cancel();
        assert!(live.take_due(now + delay).is_none());
        assert!(
            Phase::Closed
                .schedule(now, delay, Box::new(|_| Ok(())))
                .is_err()
        );
    }
}
