//! Distances are tenths of a millimeter. Estimates live for one connection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    up: f64,
    down: f64,
}

impl Default for Profile {
    fn default() -> Self {
        // Mean remaining travel after issuing Stop, from three upward
        // and four downward full-speed stops. Includes command latency.
        Self {
            up: 39.,
            down: 42.25,
        }
    }
}

impl Profile {
    pub(super) fn coast(&self, up: bool) -> f64 {
        if up {
            self.up
        } else {
            self.down
        }
    }

    pub(super) fn learn(&mut self, up: bool, stop: u16, rest: u16) {
        use super::{MAX_HEIGHT, MIN_HEIGHT};
        let travel = f64::from(rest.abs_diff(stop));
        if rest == MIN_HEIGHT
            || rest == MAX_HEIGHT
            || (rest > stop) != up
            || !(15.0..=80.0).contains(&travel)
        {
            return;
        }
        let estimate = if up { &mut self.up } else { &mut self.down };
        *estimate = 0.8 * *estimate + 0.2 * travel;
    }
}

// Short moves from rest: fit d ≈ k*t² to recorded pulse durations. This is
// an upper time bound; live position and velocity may request Stop sooner.
pub(super) fn pulse_ms(distance: u16) -> u64 {
    ((f64::from(distance) / 255.).sqrt() * 1000.).round() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn learns_only_the_observed_direction_and_ignores_outliers() {
        let mut profile = Profile::default();
        profile.learn(true, 8000, 8045);
        assert!((profile.coast(true) - 40.2).abs() < 0.00001);
        assert_eq!(profile.coast(false), 42.25);
        let learned = profile;
        profile.learn(true, 8000, 7970);
        profile.learn(false, 8000, 6800);
        profile.learn(false, 6250, super::super::MIN_HEIGHT);
        assert_eq!(learned, profile);
    }

    #[test]
    fn short_strokes_match_measured_travel() {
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
            assert!(pulse_ms(observed).abs_diff(ms) <= 40);
        }
    }
}
