use super::{
    controller::{Controller, Decision, Drive, Fault, Profile, STALE_MS},
    Error, Idasen, PositionSpeed,
};
use std::{future::Future, time::Duration};
use tokio::time::{sleep, sleep_until, timeout, timeout_at, Instant};
use tokio_stream::{Stream, StreamExt};

pub(crate) trait Motor {
    async fn read(&self) -> Result<PositionSpeed, Error>;
    async fn send(&self, command: Drive) -> Result<(), Error>;
}

impl Motor for Idasen {
    async fn read(&self) -> Result<PositionSpeed, Error> {
        self.position_and_speed().await
    }
    async fn send(&self, command: Drive) -> Result<(), Error> {
        match command {
            Drive::Up => self.up().await?,
            Drive::Down => self.down().await?,
            Drive::Stop => self.stop().await?,
        }
        Ok(())
    }
}

const STALE: Duration = Duration::from_millis(STALE_MS);
const LIMIT: Duration = Duration::from_secs(60);

// A direct read can overtake a queued notification. Ignore only the first
// immediate, same-speed regression within one typical 45 ms encoder step.
#[derive(Default)]
struct ReadOrder(Option<(u64, PositionSpeed)>);

impl ReadOrder {
    fn stale(&mut self, ms: u64, fallback: bool, sample: PositionSpeed) -> bool {
        if fallback {
            self.0 = Some((ms, sample));
            return false;
        }
        let Some((at, read)) = self.0.take() else {
            return false;
        };
        let delta = i32::from(sample.position) - i32::from(read.position);
        ms.saturating_sub(at) <= 10
            && sample.speed == read.speed
            && delta.unsigned_abs() <= 25
            && delta * i32::from(read.speed) < 0
    }
}

// Cancellation must still
// preempt a pending read, write, or correction timer.
pub(crate) async fn run(
    desk: &impl Motor,
    positions: &mut (impl Stream<Item = PositionSpeed> + Unpin),
    target: u16,
    profile: &mut Profile,
    cancel: impl Future<Output = ()>,
    publish: impl FnMut(PositionSpeed),
) -> Result<(), Error> {
    let mut controller = Controller::new(target)?;
    controller.profile = *profile;
    let result = tokio::select! {
        biased;
        _ = cancel => Ok(()),
        result = timeout(LIMIT, control(desk,positions,&mut controller,publish)) => match result{
            Ok(Ok(()))=>{ *profile = controller.profile; return Ok(()); },
            Ok(Err(err))=>Err(err),
            Err(_)=>Err(Error::MovementTimeout),
        }
    };
    timeout(STALE, desk.send(Drive::Stop))
        .await
        .map_err(|_| Error::MovementTimeout)??;
    if matches!(result, Err(Error::Control(Fault::Missed { .. }))) {
        // The first stop settled before a correction missed. Keep only
        // that validated coast sample once cleanup has succeeded.
        *profile = controller.profile;
    }
    result
}

async fn control(
    desk: &impl Motor,
    positions: &mut (impl Stream<Item = PositionSpeed> + Unpin),
    controller: &mut Controller,
    mut publish: impl FnMut(PositionSpeed),
) -> Result<(), Error> {
    let first = timeout(STALE, desk.read())
        .await
        .map_err(|_| Fault::Stale)??;
    let start = Instant::now();
    publish(first);
    let mut decision = controller.update(0, first)?;
    let mut order = ReadOrder::default();
    let mut fresh_until = start + STALE;
    loop {
        let deadline = controller
            .deadline()
            .map(|ms| start + Duration::from_millis(ms));
        match decision {
            Decision::Complete => return Ok(()),
            Decision::Write(cmd) => {
                let until = deadline.unwrap_or(fresh_until).min(fresh_until);
                timeout_at(until, desk.send(cmd))
                    .await
                    .map_err(|_| Fault::Stale)??;
            }
            Decision::Wait => (),
        }
        // Some desks stop notifying when stationary. Bound both the fallback
        // read and the initial wait, without delaying a scheduled short stop.
        let next = async {
            tokio::select! {
                biased;
                sample = positions.next() => sample.map(|s|(false,s)).ok_or(Error::StreamEnded),
                _ = sleep(Duration::from_millis(100)) => desk.read().await.map(|s|(true,s)),
            }
        };
        let (fallback, sample) = tokio::select! {
            biased;
            _=sleep_until(deadline.unwrap_or(start+LIMIT)), if deadline.is_some()=>{
                decision=controller.brake(start.elapsed().as_millis() as u64);
                continue;
            }
            result = timeout_at(fresh_until, next) => result.map_err(|_| Fault::Stale)??,
        };
        let ms = start.elapsed().as_millis() as u64;
        if order.stale(ms, fallback, sample) {
            decision = Decision::Wait;
            continue;
        }
        fresh_until = Instant::now() + STALE;
        publish(sample);
        decision = controller.update(ms, sample)?;
        if decision == Decision::Complete {
            // Confirm against a fresh read before committing calibration.
            let rest = timeout_at(fresh_until, desk.read())
                .await
                .map_err(|_| Fault::Stale)??;
            publish(rest);
            if rest != sample {
                return Err(Fault::Unstable.into());
            }
        }
        tokio::task::yield_now().await;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, future::pending};
    use tokio::sync::Notify;
    struct Fake {
        commands: RefCell<Vec<Drive>>,
        sent: Notify,
        stuck: bool,
    }
    impl Fake {
        fn new(stuck: bool) -> Self {
            Self {
                commands: RefCell::default(),
                sent: Notify::new(),
                stuck,
            }
        }
    }
    impl Motor for Fake {
        async fn read(&self) -> Result<PositionSpeed, Error> {
            if self.stuck && !self.commands.borrow().is_empty() {
                return pending().await;
            }
            Ok(PositionSpeed {
                position: 8000,
                speed: 0,
            })
        }
        async fn send(&self, d: Drive) -> Result<(), Error> {
            self.commands.borrow_mut().push(d);
            self.sent.notify_one();
            Ok(())
        }
    }

    #[tokio::test(start_paused = true)]
    async fn cancellation_interrupts_motion_and_discards_calibration() {
        let desk = Fake::new(true);
        run(
            &desk,
            &mut tokio_stream::pending(),
            9000,
            &mut Profile::default(),
            desk.sent.notified(),
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(*desk.commands.borrow(), [Drive::Up, Drive::Stop]);
    }
    #[tokio::test(start_paused = true)]
    async fn lost_stream_stops_active_motor() {
        let desk = Fake::new(false);
        let result = run(
            &desk,
            &mut tokio_stream::empty(),
            7000,
            &mut Profile::default(),
            pending(),
            |_| {},
        )
        .await;
        assert!(matches!(result, Err(Error::StreamEnded)));
        assert_eq!(*desk.commands.borrow(), [Drive::Down, Drive::Stop]);
    }
    #[tokio::test(start_paused = true)]
    async fn missing_notifications_and_hung_read_trigger_stop() {
        let desk = Fake::new(true);
        let result = run(
            &desk,
            &mut tokio_stream::pending(),
            9000,
            &mut Profile::default(),
            pending(),
            |_| {},
        )
        .await;
        assert!(matches!(result, Err(Error::Control(Fault::Stale))));
        assert_eq!(*desk.commands.borrow(), [Drive::Up, Drive::Stop]);
    }
    #[tokio::test(start_paused = true)]
    async fn stationary_desk_can_finish_without_notifications() {
        let desk = Fake::new(false);
        run(
            &desk,
            &mut tokio_stream::pending(),
            8010,
            &mut Profile::default(),
            pending(),
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(*desk.commands.borrow(), [Drive::Stop]);
    }
    #[tokio::test(start_paused = true)]
    async fn overall_timeout_stops_a_slow_but_progressing_desk() {
        let desk = Fake::new(false);
        let mut height = 8000;
        let mut samples = tokio_stream::wrappers::IntervalStream::new(tokio::time::interval(
            Duration::from_millis(80),
        ))
        .map(move |_| {
            height += 1;
            PositionSpeed {
                position: height,
                speed: 1,
            }
        });
        let result = run(
            &desk,
            &mut samples,
            12000,
            &mut Profile::default(),
            pending(),
            |_| {},
        )
        .await;
        assert!(matches!(result, Err(Error::MovementTimeout)));
        assert_eq!(desk.commands.borrow().last(), Some(&Drive::Stop));
    }
    #[tokio::test(start_paused = true)]
    async fn short_stroke_stops_even_if_telemetry_goes_silent() {
        let desk = Fake::new(true);
        let start = Instant::now();
        let cancel = async {
            desk.sent.notified().await;
            desk.sent.notified().await;
        };
        run(
            &desk,
            &mut tokio_stream::pending(),
            8030,
            &mut Profile::default(),
            cancel,
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(&desk.commands.borrow()[..2], &[Drive::Up, Drive::Stop]);
        assert!(start.elapsed() < Duration::from_millis(200));
    }
    #[test]
    fn rejects_one_queued_notification_without_masking_reversals() {
        let read = PositionSpeed {
            position: 9966,
            speed: -6208,
        };
        let queued = PositionSpeed {
            position: 9985,
            ..read
        };
        for (ms, sample, ignored) in [
            (2181, queued, true),
            (2225, queued, false),
            (
                2181,
                PositionSpeed {
                    speed: 6208,
                    ..queued
                },
                false,
            ),
            (
                2181,
                PositionSpeed {
                    position: 10003,
                    ..queued
                },
                false,
            ),
            (
                2181,
                PositionSpeed {
                    position: 9947,
                    ..queued
                },
                false,
            ),
        ] {
            let mut order = ReadOrder::default();
            assert!(!order.stale(2180, true, read));
            assert_eq!(order.stale(ms, false, sample), ignored);
            assert!(!order.stale(ms + 1, false, sample));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn keeps_settled_coast_when_correction_makes_no_progress() {
        let desk = Fake::new(false);
        let mut profile = Profile::default();
        let mut n = 0;
        let mut samples = tokio_stream::wrappers::IntervalStream::new(tokio::time::interval_at(
            Instant::now() + Duration::from_millis(45),
            Duration::from_millis(45),
        ))
        .map(move |_| {
            n += 1;
            if n <= 20 {
                PositionSpeed {
                    position: 8000 - 19 * n,
                    speed: -6208,
                }
            } else {
                PositionSpeed {
                    position: 7590,
                    speed: 0,
                }
            }
        });
        let result = run(&desk, &mut samples, 7570, &mut profile, pending(), |_| {}).await;
        assert!(
            matches!(result, Err(Error::Control(Fault::Missed { .. }))),
            "{result:?}"
        );
        assert!(profile.coast(false) < Profile::default().coast(false));
        assert_eq!(profile.coast(true), Profile::default().coast(true));
        assert_eq!(desk.commands.borrow().last(), Some(&Drive::Stop));
    }
}
