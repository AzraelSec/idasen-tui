//! Pure preset controller. Time is elapsed milliseconds; distance is 0.1 mm.
use super::{PositionSpeed, MAX_HEIGHT, MIN_HEIGHT};
use std::collections::VecDeque;

pub const TOLERANCE: u16 = 10;
pub const STALE_MS: u64 = 500;
const VELOCITY_WINDOW_MIN_MS: u64 = 60;
const CRUISE_RAW: u16 = 6208;
const CRUISE_TENTHS_MM_PER_SEC: f64 = 420.;

// Recorded raw speeds are multiples of 16 at roughly 15 times the
// position-derived rate. Allow for acceleration, but require a signal
// above the noise floor even when position samples have barely changed.
fn matches_encoder(raw: u16, velocity: f64) -> bool {
    const MIN_RATIO: f64 = 8.;
    const RATE_FLOOR: f64 = 20.;
    raw <= CRUISE_RAW
        && raw.is_multiple_of(16)
        && f64::from(raw) > MIN_RATIO * velocity.max(RATE_FLOOR)
}

const REFRESH_MS: u64 = 150;
const STILL_MS: u64 = 300;
const MAX_CORRECTIONS: u8 = 2;
// Never restart a long move automatically after a Stop.
const MAX_STROKE: u16 = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drive {
    Up,
    Down,
    Stop,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Write(Drive),
    Wait,
    Complete,
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum MissReason {
    #[error("Beyond {} mm correction range", MAX_STROKE / 10)]
    TooFar,
    #[error("Error did not decrease")]
    NoImprovement,
    #[error("Correction limit reached")]
    Limit,
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum Fault {
    #[error("Target height must be between 62 and 127 cm")]
    Range,
    #[error("Desk telemetry expired")]
    Stale,
    #[error("Desk stopped making progress")]
    Stalled,
    #[error("Unexpected desk motion")]
    Reversed,
    #[error("Desk did not settle")]
    Unstable,
    #[error("Stopped {:.2} cm · Target {:.2} cm\n{:+.1} mm · {}", f64::from(*.position)/100., f64::from(*.target)/100., (f64::from(*.position)-f64::from(*.target))/10., .reason)]
    Missed {
        position: u16,
        target: u16,
        reason: MissReason,
    },
}

#[derive(Default)]
struct Velocity(VecDeque<(u64, u16)>);
impl Velocity {
    // Least squares over recent positions. Reported speed units are unknown.
    fn push(&mut self, ms: u64, height: u16) -> f64 {
        while self.0.front().is_some_and(|(t, _)| ms - t > 350) {
            self.0.pop_front();
        }
        if self.0.back().is_none_or(|(t, _)| *t < ms) {
            self.0.push_back((ms, height));
        }
        let start = self.0[0].0;
        if ms - start < VELOCITY_WINDOW_MIN_MS {
            return 0.;
        }
        let (mut x, mut y, mut xx, mut xy) = (0., 0., 0., 0.);
        for &(t, h) in &self.0 {
            let time = (t - start) as f64 / 1000.;
            x += time;
            y += h as f64;
            xx += time * time;
            xy += time * h as f64;
        }
        let n = self.0.len() as f64;
        (n * xy - x * y) / (n * xx - x * x)
    }
}

enum Phase {
    Start,
    Driving {
        drive: Drive,
        pulse_end: Option<u64>,
        best: u16,
        progress: u64,
        sent: u64,
        started: u64,
    },
    Settling {
        direction: Drive,
        since: u64,
        still: Option<(u64, u16)>,
    },
}

pub use super::calibration::Profile;

pub struct Controller {
    pub profile: Profile,
    pending: Option<(bool, u16)>,
    target: u16,
    phase: Phase,
    velocity: Velocity,
    last: u64,
    attempts: u8,
    previous_error: u16,
    measured: bool,
}

impl Controller {
    pub fn new(target: u16) -> Result<Self, Fault> {
        if !(MIN_HEIGHT..=MAX_HEIGHT).contains(&target) {
            return Err(Fault::Range);
        }
        Ok(Self {
            target,
            profile: Profile::default(),
            pending: None,
            phase: Phase::Start,
            velocity: Velocity::default(),
            last: 0,
            attempts: 0,
            previous_error: u16::MAX,
            measured: false,
        })
    }
    fn begin(&mut self, ms: u64, height: u16) -> Decision {
        let drive = if self.target > height {
            Drive::Up
        } else {
            Drive::Down
        };
        self.velocity = Velocity::default();
        self.velocity.push(ms, height);
        self.phase = Phase::Driving {
            drive,
            pulse_end: self.short_stroke(ms, height),
            best: self.target.abs_diff(height),
            progress: ms,
            sent: ms,
            started: ms,
        };
        Decision::Write(drive)
    }
    fn short_stroke(&self, ms: u64, height: u16) -> Option<u64> {
        let travel = self.target.abs_diff(height);
        (travel <= MAX_STROKE).then(|| {
            ms + if self.measured {
                super::calibration::pulse_ms(travel)
            } else {
                ((travel as f64 / 1200.).sqrt() * 1000.).round() as u64
            }
        })
    }
    pub fn deadline(&self) -> Option<u64> {
        match self.phase {
            Phase::Driving { pulse_end, .. } => pulse_end,
            _ => None,
        }
    }

    pub fn brake(&mut self, ms: u64) -> Decision {
        let direction = match self.phase {
            Phase::Driving { drive, .. } => drive,
            _ => Drive::Stop,
        };
        self.phase = Phase::Settling {
            direction,
            since: ms,
            still: None,
        };
        Decision::Write(Drive::Stop)
    }

    pub fn update(&mut self, ms: u64, s: PositionSpeed) -> Result<Decision, Fault> {
        use Decision::*;
        let interval = ms.saturating_sub(self.last);
        if interval > STALE_MS || ms < self.last {
            return Err(Fault::Stale);
        }
        self.last = ms;
        let h = s.position;
        let error = self.target.abs_diff(h);
        match &mut self.phase {
            Phase::Start => {
                if s.speed != 0 {
                    return Err(Fault::Reversed);
                }
                self.previous_error = error;
                if error <= TOLERANCE {
                    return Ok(self.brake(ms));
                }
                Ok(self.begin(ms, h))
            }
            Phase::Driving {
                drive,
                pulse_end,
                best,
                progress,
                sent,
                started,
            } => {
                let up = *drive == Drive::Up;
                let crossed = if up {
                    h >= self.target
                } else {
                    h <= self.target
                };
                if (up && s.speed < 0)
                    || (!up && s.speed > 0)
                    || error > best.saturating_add(TOLERANCE)
                {
                    return Err(Fault::Reversed);
                }
                if crossed || error <= TOLERANCE {
                    return Ok(self.brake(ms));
                }
                if error < *best {
                    *best = error;
                    *progress = ms;
                }
                if ms - *progress >= 1000 {
                    return Err(Fault::Stalled);
                }
                let velocity = self.velocity.push(ms, h).abs();
                // Use the measured profile only after recognizing a moving
                // sample in the recorded encoder format. Never infer speed units
                // from the sign alone. Unknown scales keep conservative braking.
                let raw = s.speed.unsigned_abs();
                if !self.measured
                    && pulse_end.is_none_or(|end| ms < end)
                    && ms - *started >= VELOCITY_WINDOW_MIN_MS
                    && matches_encoder(raw, velocity)
                {
                    self.measured = true;
                    if let Some(end) = pulse_end {
                        *end = *started + super::calibration::pulse_ms(self.previous_error);
                    }
                }
                let plateau = raw == CRUISE_RAW;
                let distance = if self.measured {
                    let speed = if plateau {
                        CRUISE_TENTHS_MM_PER_SEC
                    } else {
                        velocity
                    };
                    let coast =
                        self.profile.coast(up) * (speed / CRUISE_TENTHS_MM_PER_SEC).clamp(0., 1.25);
                    coast + speed * interval.min(60) as f64 / 2000.
                } else {
                    velocity * (0.120 + interval.min(150) as f64 / 2000. + velocity / 3000.)
                };
                if pulse_end.is_some_and(|end| ms >= end)
                    || ((pulse_end.is_none() || self.measured) && error as f64 <= distance)
                {
                    if self.attempts == 0 && ms >= 800 && interval <= 100 && plateau {
                        self.pending = Some((up, h));
                    }
                    return Ok(self.brake(ms));
                }
                if ms - *sent >= REFRESH_MS {
                    *sent = ms;
                    return Ok(Write(*drive));
                }
                Ok(Wait)
            }
            Phase::Settling {
                direction,
                since,
                still,
            } => {
                if s.speed != 0
                    && (*direction == Drive::Stop || (*direction == Drive::Up) != (s.speed > 0))
                {
                    return Err(Fault::Reversed);
                }
                if s.speed != 0 && ms - *since > 600 {
                    return Err(Fault::Unstable);
                }
                if ms - *since > 2500 {
                    return Err(Fault::Unstable);
                }
                if s.speed != 0 {
                    *still = None;
                    return Ok(Wait);
                }
                let (t, position) = *still.get_or_insert((ms, h));
                if h != position {
                    *still = Some((ms, h));
                    return Ok(Wait);
                }
                if ms - t < STILL_MS {
                    return Ok(Wait);
                }
                if let Some((up, stop)) = self.pending.take() {
                    self.profile.learn(up, stop, h);
                }
                if error <= TOLERANCE {
                    return Ok(Complete);
                }
                let reason = if error > MAX_STROKE {
                    Some(MissReason::TooFar)
                } else if error >= self.previous_error {
                    Some(MissReason::NoImprovement)
                } else if self.attempts >= MAX_CORRECTIONS {
                    Some(MissReason::Limit)
                } else {
                    None
                };
                if let Some(reason) = reason {
                    return Err(Fault::Missed {
                        position: h,
                        target: self.target,
                        reason,
                    });
                }
                self.attempts += 1;
                self.previous_error = error;
                Ok(self.begin(ms, h))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(position: u16, speed: i16) -> PositionSpeed {
        PositionSpeed { position, speed }
    }
    #[test]
    fn verifies_rest_after_crossing_before_reversing() {
        let mut c = Controller::new(8000).unwrap();
        assert_eq!(c.update(0, sample(7900, 0)), Ok(Decision::Write(Drive::Up)));
        assert_eq!(
            c.update(200, sample(8001, 20)),
            Ok(Decision::Write(Drive::Stop))
        );
        assert_eq!(c.update(300, sample(8020, 0)), Ok(Decision::Wait));
        assert_eq!(
            c.update(600, sample(8020, 0)),
            Ok(Decision::Write(Drive::Down))
        );
        assert_eq!(
            c.update(700, sample(8000, -1)),
            Ok(Decision::Write(Drive::Stop))
        );
        assert_eq!(c.update(850, sample(7990, 0)), Ok(Decision::Wait));
        assert_eq!(c.update(1150, sample(7990, 0)), Ok(Decision::Complete));
    }
    #[test]
    fn rejects_invalid_targets_stale_samples_and_stalls() {
        assert!(matches!(Controller::new(0), Err(Fault::Range)));
        let mut c = Controller::new(9000).unwrap();
        let s = sample(7000, 0);
        c.update(0, s).unwrap();
        c.update(500, s).unwrap();
        assert_eq!(c.update(1000, s), Err(Fault::Stalled));
        assert_eq!(c.update(1600, s), Err(Fault::Stale));
    }
    #[test]
    fn estimates_velocity_at_irregular_intervals() {
        let mut v = Velocity::default();
        for t in [0, 30, 110, 150, 240] {
            v.push(t, 9000 - (t / 5) as u16);
        }
        assert!((v.push(320, 8936) + 200.).abs() < 0.01);
    }

    #[test]
    fn aborts_after_two_corrections_even_when_error_is_decreasing() {
        let mut c = Controller::new(9000).unwrap();
        c.update(0, sample(8900, 0)).unwrap();
        for (i, h) in [8960, 8970, 8980].into_iter().enumerate() {
            let ms = i as u64 * 500 + 100;
            c.brake(ms);
            c.update(ms + 50, sample(h, 0)).unwrap();
            let decision = c.update(ms + 350, sample(h, 0));
            if i == 2 {
                assert_eq!(
                    decision,
                    Err(Fault::Missed {
                        position: 8980,
                        target: 9000,
                        reason: MissReason::Limit
                    })
                );
            } else {
                assert_eq!(decision, Ok(Decision::Write(Drive::Up)));
            }
        }
    }

    #[test]
    fn rejects_motion_after_stop_and_large_corrections() {
        for (sample, ms, expected) in [
            (sample(8010, -10), 200, Fault::Reversed),
            (sample(8020, 5), 800, Fault::Unstable),
            (
                sample(8120, 0),
                500,
                Fault::Missed {
                    position: 8120,
                    target: 8000,
                    reason: MissReason::TooFar,
                },
            ),
        ] {
            let mut c = Controller::new(8000).unwrap();
            c.update(
                0,
                PositionSpeed {
                    position: 7000,
                    speed: 0,
                },
            )
            .unwrap();
            c.brake(100);
            if ms > 500 {
                c.update(400, sample).unwrap();
            }
            if sample.speed == 0 {
                c.update(150, sample).unwrap();
            }
            assert_eq!(c.update(ms, sample), Err(expected));
        }
    }

    #[test]
    fn keeps_driving_at_the_seven_recorded_premature_stops() {
        for (height, target) in [
            (7536u16, 7428),
            (10466, 10575),
            (7541, 7428),
            (10469, 10575),
            (7515, 7428),
            (10489, 10575),
            (7501, 7428),
        ] {
            let sign = if height < target { 1 } else { -1 };
            let mut c = Controller::new(target).unwrap();
            for i in 0..=20 {
                let h = height.checked_add_signed((i - 20) * 19 * sign).unwrap();
                let result = c
                    .update(
                        i as u64 * 45,
                        sample(h, if i == 0 { 0 } else { 6208 * sign }),
                    )
                    .unwrap();
                assert_ne!(result, Decision::Write(Drive::Stop));
            }
            assert_eq!(c.deadline(), None);
        }
    }

    #[test]
    fn describes_resting_error_in_both_directions() {
        for (target, error) in [(8036, "-3.6"), (7964, "+3.6")] {
            let mut c = Controller::new(target).unwrap();
            c.update(0, sample(8000, 0)).unwrap();
            c.brake(100);
            c.update(150, sample(8000, 0)).unwrap();
            let miss = c.update(450, sample(8000, 0)).unwrap_err();
            assert_eq!(
                miss.to_string(),
                format!(
                    "Stopped 80.00 cm · Target {:.2} cm\n{error} mm · Error did not decrease",
                    target as f64 / 100.
                )
            );
        }
    }
}
