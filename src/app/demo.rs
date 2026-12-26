use super::*;
use crate::idasen::{
    controller::{Drive, Profile},
    movement::{self, Motor},
    simulator::Simulator,
    Error, PositionSpeed,
};
use state::SavedPosition;
use std::sync::Mutex;
use tokio_stream::{wrappers::IntervalStream, StreamExt};

impl App {
    pub fn demo<B: Backend>(terminal: &mut Terminal<B>) -> io::Result<()> {
        let config = Config {
            theme: config::Theme::Nordic,
            predefined_mac: None,
            saved_positions: [("Sitting", 7250), ("Focus", 9000), ("Standing", 11000)]
                .into_iter()
                .map(|(name, height)| SavedPosition {
                    name: name.into(),
                    height,
                })
                .collect(),
        };
        let (actions, rx) = mpsc::unbounded_channel();
        let (tx, updates) = mpsc::unbounded_channel();
        let mut app = Self::new(config, actions);
        app.demo = true;
        app.apply(Update::Connected(
            BDAddr::default(),
            Some(PositionSpeed {
                position: 7250,
                speed: 0,
            }),
        ));
        app.state.current_view = Views::Movement;
        tokio::spawn(simulate(rx, tx));
        app.event_loop(terminal, updates)
    }
}

// Both the periodic telemetry stream and the command path advance the same
// motor to the current time. No lock is held across an await.
struct DemoDesk {
    start: tokio::time::Instant,
    motor: Mutex<Simulator>,
}

impl DemoDesk {
    fn tick(&self, command: Option<Drive>) -> PositionSpeed {
        let mut desk = self.motor.lock().unwrap();
        let delta = (self.start.elapsed().as_millis() as u64).saturating_sub(desk.ms);
        let sample = desk.advance(delta);
        if let Some(cmd) = command {
            desk.command(cmd);
        }
        sample
    }
}
impl Motor for DemoDesk {
    async fn read(&self) -> Result<PositionSpeed, Error> {
        Ok(self.tick(None))
    }
    async fn send(&self, cmd: Drive) -> Result<(), Error> {
        self.tick(Some(cmd));
        Ok(())
    }
}

async fn simulate(mut actions: UnboundedReceiver<AppAction>, updates: UnboundedSender<Update>) {
    let desk = DemoDesk {
        start: tokio::time::Instant::now(),
        motor: Mutex::new(Simulator::new(7250)),
    };
    let mut profile = Profile::default();
    let mut timer = tokio::time::interval(Duration::from_millis(50));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut positions = IntervalStream::new(timer).map(|_| desk.tick(None));
    let publish = |sample| {
        let _ = updates.send(Update::Position(sample));
    };
    loop {
        let action = tokio::select! {
            biased;
            action = actions.recv()=>action,
            Some(sample) = positions.next()=>{publish(sample);continue;}
        };
        let Some(action) = action else {
            break;
        };
        let update = match action {
            AppAction::Move(MovingDirection::ToHeight(height)) => {
                match movement::run(
                    &desk,
                    &mut positions,
                    height,
                    &mut profile,
                    async {
                        let _ = actions.recv().await;
                    },
                    publish,
                )
                .await
                {
                    Ok(()) => Update::Finished,
                    Err(error) => Update::Error(error.to_string()),
                }
            }
            AppAction::Move(MovingDirection::Up) => {
                desk.tick(Some(Drive::Up));
                Update::ManualSent
            }
            AppAction::Move(MovingDirection::Down) => {
                desk.tick(Some(Drive::Down));
                Update::ManualSent
            }
            AppAction::Move(MovingDirection::Stop) => {
                desk.tick(Some(Drive::Stop));
                Update::Finished
            }
            _ => Update::Finished,
        };
        if updates.send(update).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test(start_paused = true)]
    async fn repeated_presets_settle_and_reuse_directional_calibration() {
        let desk = DemoDesk {
            start: tokio::time::Instant::now(),
            motor: Mutex::new(Simulator::new(7250)),
        };
        let mut positions = IntervalStream::new(tokio::time::interval(Duration::from_millis(50)))
            .map(|_| desk.tick(None));
        let mut profile = Profile::default();
        for target in [11000, 7250, 11000, 7250, 9000, 9030, 9010] {
            movement::run(
                &desk,
                &mut positions,
                target,
                &mut profile,
                std::future::pending(),
                |_| {},
            )
            .await
            .unwrap();
            let rest = desk.tick(None);
            assert_eq!(rest.speed, 0);
            assert!(rest.position.abs_diff(target) <= crate::idasen::controller::TOLERANCE);
        }
        assert_ne!(profile, Profile::default());
    }
}
