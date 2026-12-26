//! Reproducible comparison with the polling loop from 48c60f7.
//! Run with cargo test compare_controllers -- --nocapture.
use super::{
    controller::{Controller, Decision, Drive, TOLERANCE},
    simulator::Simulator,
};

struct Trial {
    desk: Simulator,
    target: u16,
    writes: u32,
    reversals: u32,
    last: Option<Drive>,
    peak: u16,
    up: bool,
    rtt: u64,
}

impl Trial {
    fn new(start: u16, target: u16, latency: u64, braking: f64, rtt: u64) -> Self {
        let mut desk = Simulator::new(start);
        desk.encoder = false;
        desk.up_speed = 300.;
        desk.down_speed = 340.;
        desk.acceleration = 1200.;
        desk.latency = latency;
        desk.braking = braking;
        Self {
            desk,
            target,
            writes: 0,
            reversals: 0,
            last: None,
            peak: 0,
            up: start < target,
            rtt,
        }
    }
    fn write(&mut self, drive: Drive) {
        self.writes += 1;
        if drive != Drive::Stop {
            if self.last.is_some_and(|d| d != drive) {
                self.reversals += 1;
            }
            self.last = Some(drive);
        }
        self.desk.command(drive);
    }
    fn advance(&mut self, ms: u64) -> u16 {
        // Measure both trajectories on the same 1 ms grid, independently
        // of when the polling loop or the notification consumer sees a sample.
        for _ in 0..ms {
            let h = self.desk.advance(1).position;
            self.peak = self.peak.max(if self.up {
                h.saturating_sub(self.target)
            } else {
                self.target.saturating_sub(h)
            });
        }
        self.desk.sample().position
    }
    fn legacy(&mut self) -> bool {
        let mut previous = self.advance(self.rtt);
        while self.desk.ms < 60000 {
            let h = self.advance(self.rtt);
            let remaining = h.abs_diff(self.target);
            if remaining <= 10 {
                self.write(Drive::Stop);
                return true;
            }
            let braking = u64::from(previous.abs_diff(h)) * 500 / self.rtt;
            self.write(if h < self.target {
                Drive::Up
            } else {
                Drive::Down
            });
            self.advance(self.rtt);
            if u64::from(remaining) < braking.max(50) {
                self.write(Drive::Stop);
                self.advance(self.rtt);
            }
            previous = self.advance(self.rtt);
        }
        self.write(Drive::Stop);
        false
    }
    fn predictive(&mut self) -> bool {
        let mut c = Controller::new(self.target).unwrap();
        let mut tick = 0;
        while self.desk.ms < 60000 {
            match c.update(self.desk.ms, self.desk.sample()) {
                Ok(Decision::Complete) => return true,
                Ok(Decision::Write(drive)) => self.write(drive),
                Ok(Decision::Wait) => (),
                Err(_) => break,
            }
            // Jitter plus a missed notification every fifth sample.
            let delay = [40, 60, 50, 45, 105][tick % 5];
            if let Some(end) = c.deadline().filter(|end| *end <= self.desk.ms + delay) {
                let remaining = end - self.desk.ms;
                self.advance(remaining);
                if let Decision::Write(cmd) = c.brake(end) {
                    self.write(cmd);
                }
                self.advance(delay - remaining);
            } else {
                self.advance(delay);
            }
            tick += 1;
        }
        self.write(Drive::Stop);
        false
    }
}

#[derive(Default)]
struct Metrics {
    runs: u32,
    success: u32,
    failed: u32,
    error: u32,
    worst: u16,
    writes: u32,
    reversals: u32,
    elapsed: u64,
}
impl Metrics {
    fn record(&mut self, mut trial: Trial, completed: bool) {
        self.runs += 1;
        self.elapsed += trial.desk.ms;
        let target = trial.target;
        let error = trial.advance(1000).abs_diff(target);
        assert_eq!(trial.desk.sample().speed, 0);
        self.success += u32::from(completed && error <= TOLERANCE);
        self.failed += u32::from(!completed);
        self.error += u32::from(error);
        self.worst = self.worst.max(trial.peak);
        self.writes += trial.writes;
        self.reversals += trial.reversals;
    }
    fn report(&self, label: &str) {
        let n = f64::from(self.runs);
        println!("{label}: {}/{} within 1 mm, {} aborted, MAE {:.2} mm, max sampled overshoot {:.1} mm, {:.1} writes/move, {} reversals, {:.2} s to return",
            self.success,self.runs,self.failed,self.error as f64/n/10.,self.worst as f64/10.,self.writes as f64/n,self.reversals,self.elapsed as f64/n/1000.);
    }
}

#[test]
fn compare_controllers() {
    let mut baseline = Metrics::default();
    let mut predictive = Metrics::default();
    for (start, target) in [
        (7250, 11000),
        (11000, 7250),
        (8200, 8400),
        (8400, 8200),
        (9000, 9030),
        (9030, 9000),
    ] {
        for (latency, rtt) in [(30, 15), (60, 25), (90, 35), (120, 45)] {
            for braking in [1100., 1800.] {
                let trial = || Trial::new(start, target, latency, braking, rtt);
                let mut a = trial();
                let mut b = trial();
                let old = a.legacy();
                let new = b.predictive();
                if new {
                    assert!(b.desk.sample().position.abs_diff(target) <= TOLERANCE);
                }
                baseline.record(a, old);
                predictive.record(b, new);
            }
        }
    }
    baseline.report("Polling");
    predictive.report("Predictive");
    assert_eq!(predictive.success, predictive.runs);
    assert!(predictive.writes < baseline.writes);
    assert!(predictive.worst <= baseline.worst);
    assert!(predictive.error < baseline.error);
}

#[test]
fn compare_controllers_other_motor_profiles() {
    let mut baseline = Metrics::default();
    let mut predictive = Metrics::default();
    for travel in [15, 65, 125, 670, 2010, 2990] {
        for target in [9300 - travel, 9300 + travel] {
            for (latency, rtt) in [(45, 20), (105, 40)] {
                for (speed, acceleration, braking) in [(245., 900., 1300.), (385., 1450., 1600.)] {
                    let trial = || {
                        let mut t = Trial::new(9300, target, latency, braking, rtt);
                        t.desk.acceleration = acceleration;
                        t.desk.up_speed = speed;
                        t.desk.down_speed = speed + 20.;
                        t
                    };
                    let mut a = trial();
                    let mut b = trial();
                    let old = a.legacy();
                    let new = b.predictive();
                    baseline.record(a, old);
                    predictive.record(b, new);
                }
            }
        }
    }
    baseline.report("Other motors, polling");
    predictive.report("Other motors, predictive");
    assert_eq!(predictive.success, predictive.runs);
    assert!(predictive.writes < baseline.writes);
    assert!(predictive.worst <= baseline.worst);
}

#[test]
fn compare_controllers_measured_desk() {
    let mut baseline = Metrics::default();
    let mut predictive = Metrics::default();
    for travel in [14, 23, 43, 73, 100, 300, 2473, 3104] {
        for target in [9350 - travel, 9350 + travel] {
            for latency in [36, 50, 60] {
                let trial = || {
                    let mut t = Trial::new(9350, target, latency, 4200., 45);
                    t.desk = Simulator::new(9350);
                    t.desk.latency = latency;
                    t
                };
                let mut a = trial();
                let mut b = trial();
                let old = a.legacy();
                let new = b.predictive();
                if !new {
                    println!(
                        "miss {target} latency {latency} ended {}",
                        b.desk.sample().position
                    );
                }
                baseline.record(a, old);
                predictive.record(b, new);
            }
        }
    }
    baseline.report("Measured model, polling");
    predictive.report("Measured model, predictive");
    assert_eq!(predictive.success, predictive.runs);
}
