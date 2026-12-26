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
    if matches!(result, Err(Error::Control(Fault::Missed))) {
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
