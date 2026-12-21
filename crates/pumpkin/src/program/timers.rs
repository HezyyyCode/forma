//! Coalesce adjacent delayed commands and check mount liveness at delivery.
use crate::{Error, lock};
use forma_runtime::{Command, Timers};
use std::{sync::Mutex, time::Duration};

// Adjacent delays share one lock and wake registration. Stop before a command
// that may invoke user code, replace the wake or close this page.
pub(super) fn enqueue_timers<M, E>(
    timers: &Mutex<Timers<M>>,
    elapsed: Duration,
    delay: Duration,
    message: M,
    effects: &mut std::iter::Peekable<impl Iterator<Item = Command<M, E>>>,
) -> bool {
    let mut timers = lock(timers);
    let previous = timers.next_due();
    timers.schedule(elapsed, delay, message);
    while let Some(Command::After(delay, message)) =
        effects.next_if(|cmd| matches!(cmd, Command::After(..)))
    {
        timers.schedule(elapsed, delay, message);
    }
    timers.next_due() != previous
}

// A callback can navigate or schedule more work. Never call it under the timer lock.
pub(super) fn deliver_due<M>(
    timers: &Mutex<Timers<M>>,
    elapsed: Duration,
    active: impl Fn() -> bool,
    mut deliver: impl FnMut(M) -> Result<(), Error>,
) -> Result<(), Error> {
    let due = lock(timers).take_due(elapsed);
    let mut result = Ok(());
    for message in due {
        if !active() {
            break;
        }
        let delivered = deliver(message);
        result = result.and(delivered);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn consecutive_delays_stop_at_external_effects_and_keep_tie_order() {
        #[derive(Debug, PartialEq)]
        struct Message(u32);
        let timers = Mutex::new(Timers::default());
        let now = Duration::from_millis(12);
        let delay = Duration::from_millis(4);
        let mut commands = (1..1024)
            .map(|i| Command::After(delay, Message(i)))
            .chain([
                Command::External(()),
                Command::After(Duration::ZERO, Message(1024)),
            ])
            .peekable();
        enqueue_timers(&timers, now, delay, Message(0), &mut commands);
        assert!(matches!(commands.next(), Some(Command::External(()))));
        assert!(matches!(
            commands.next(),
            Some(Command::After(_, Message(1024)))
        ));
        let mut queue = lock(&timers);
        assert_eq!(queue.next_due(), Some(now + delay));
        assert_eq!(
            queue.take_due(now + delay),
            (0..1024).map(Message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn later_messages_do_not_rearm_or_postpone_the_queue_head() {
        let timers = Mutex::default();
        let enqueue = |now, delay| {
            enqueue_timers(
                &timers,
                Duration::from_millis(now),
                Duration::from_millis(delay),
                now,
                &mut std::iter::empty::<Command<u64>>().peekable(),
            )
        };
        assert!(enqueue(0, 300));
        assert!(!enqueue(100, 200));
        assert!(!enqueue(200, 800));
        assert!(!enqueue(300, 1000));
        assert_eq!(lock(&timers).take_due(Duration::from_millis(300)), [0, 100]);
        assert!(enqueue(400, 10));
    }

    #[test]
    fn navigation_discards_the_rest_of_an_already_due_batch() {
        let timers = Mutex::new(Timers::default());
        for message in ["open", "stale"] {
            lock(&timers).schedule(Duration::ZERO, Duration::ZERO, message);
        }
        let live = Cell::new(true);
        let mut received = Vec::new();
        deliver_due(
            &timers,
            Duration::ZERO,
            || live.get(),
            |message| {
                received.push(message);
                live.set(false);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(received, ["open"]);
        assert!(lock(&timers).next_due().is_none());
    }

    #[test]
    fn a_failed_message_preserves_other_deadlines_and_new_work_waits_for_the_next_tick() {
        let timers = Mutex::new(Timers::default());
        for message in [1, 2] {
            lock(&timers).schedule(Duration::ZERO, Duration::ZERO, message);
        }
        let mut received = Vec::new();
        let result = deliver_due(
            &timers,
            Duration::ZERO,
            || true,
            |message| {
                received.push(message);
                if message == 1 {
                    return Err(Error::InvalidInput("rejected"));
                }
                timers
                    .try_lock()
                    .unwrap()
                    .schedule(Duration::ZERO, Duration::ZERO, 3);
                Ok(())
            },
        );
        assert!(matches!(result, Err(Error::InvalidInput("rejected"))));
        assert_eq!(received, [1, 2]);
        assert_eq!(lock(&timers).take_due(Duration::ZERO), [3]);
    }
}
