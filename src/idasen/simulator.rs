//! Deterministic plant for tests and demo. Defaults approximate measured coast and short strokes.
//! Distances are tenths of a millimeter, time is in milliseconds.
use super::{PositionSpeed, MAX_HEIGHT, MIN_HEIGHT};
use std::collections::VecDeque;

use super::controller::Drive;

pub struct Simulator {
    position: f64,
    velocity: f64,
    drive: Drive,
    queue: VecDeque<(u64, Drive)>,
    pub ms: u64,
    pub latency: u64,
    pub up_speed: f64,
    pub down_speed: f64,
    pub acceleration: f64,
    pub braking: f64,
    pub encoder: bool,
}

impl Simulator {
    pub fn new(start: u16) -> Self {
        Self {
            position: start.into(),
            velocity: 0.,
            drive: Drive::Stop,
            queue: VecDeque::new(),
            ms: 0,
            latency: 50,
            up_speed: 420.,
            down_speed: 420.,
            acceleration: 460.,
            braking: 4200.,
            encoder: true,
        }
    }

    pub fn command(&mut self, drive: Drive) {
        self.queue.push_back((self.ms + self.latency, drive));
    }

    pub fn sample(&self) -> PositionSpeed {
        PositionSpeed {
            position: self.position.round() as u16,
            speed: if self.encoder {
                (self.velocity * (6208. / 420.) / 16.).round() as i16 * 16
            } else {
                self.velocity.round() as i16
            },
        }
    }

    pub fn advance(&mut self, ms: u64) -> PositionSpeed {
        for _ in 0..ms {
            while self.queue.front().is_some_and(|(due, _)| *due <= self.ms) {
                self.drive = self.queue.pop_front().unwrap().1;
            }
            let goal = match self.drive {
                Drive::Up => self.up_speed,
                Drive::Down => -self.down_speed,
                Drive::Stop => 0.,
            };
            let rate = if self.drive == Drive::Stop {
                self.braking
            } else {
                self.acceleration
            } / 1000.;
            self.velocity += (goal - self.velocity).clamp(-rate, rate);
            self.position += self.velocity / 1000.;
            let bounded = self.position.clamp(MIN_HEIGHT.into(), MAX_HEIGHT.into());
            if bounded != self.position {
                self.position = bounded;
                self.velocity = 0.;
            }
            self.ms += 1;
        }
        self.sample()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stop_has_latency_and_residual_travel() {
        let mut desk = Simulator::new(7000);
        desk.command(Drive::Up);
        assert_eq!(desk.advance(60).position, 7000);
        assert_eq!(desk.advance(1000).speed, 6208);
        desk.command(Drive::Stop);
        let before = desk.sample().position;
        assert!(desk.advance(120).speed > 0);
        let rest = desk.advance(500);
        assert_eq!(rest.speed, 0);
        assert!((36..=46).contains(&(rest.position - before)));
    }
    #[test]
    fn obeys_lower_limit_and_models_a_stall() {
        let mut desk = Simulator::new(6300);
        desk.command(Drive::Down);
        assert_eq!(desk.advance(1500).position, MIN_HEIGHT);
        desk.up_speed = 0.;
        desk.command(Drive::Up);
        assert_eq!(desk.advance(1000).speed, 0);
    }

    #[test]
    fn reproduces_recorded_short_strokes_within_half_a_millimeter() {
        // Command duration in ms and total travel in tenths of a mm.
        for (ms, observed) in [
            (133, 7u16),
            (151, 6),
            (160, 7),
            (172, 6),
            (185, 11),
            (197, 11),
            (211, 10),
            (215, 10),
            (221, 9),
            (221, 10),
            (237, 14),
            (243, 15),
            (245, 14),
            (248, 15),
        ] {
            let mut desk = Simulator::new(7000);
            desk.command(Drive::Up);
            desk.advance(ms);
            desk.command(Drive::Stop);
            let distance = desk.advance(500).position - 7000;
            assert!(distance.abs_diff(observed) <= 5);
        }
    }
}
