use super::*;
use crate::idasen::{PositionSpeed, MAX_HEIGHT, MIN_HEIGHT};
use state::SavedPosition;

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

async fn simulate(mut actions: UnboundedReceiver<AppAction>, updates: UnboundedSender<Update>) {
    let mut position = 7250u16;
    let mut target = None;
    let mut clock = tokio::time::interval(Duration::from_millis(100));
    loop {
        tokio::select! {
            action = actions.recv() => match action {
                None => break,
                Some(AppAction::Move(direction)) => {
                    target = Some(match direction {
                        MovingDirection::Up => MAX_HEIGHT,
                        MovingDirection::Down => MIN_HEIGHT,
                        MovingDirection::ToHeight(h) => h,
                        MovingDirection::Stop => position,
                    });
                }
                Some(_) => {let _ = updates.send(Update::Finished);}
            },
            _ = clock.tick() => if let Some(goal) = target {
                let delta = (i32::from(goal)-i32::from(position)).clamp(-40,40) as i16;
                position = position.saturating_add_signed(delta);
                let speed = if position == goal {0} else {delta};
                let _ = updates.send(Update::Position(PositionSpeed{position,speed}));
                if speed == 0 {
                    target = None;
                    let _ = updates.send(Update::Finished);
                }
            }
        }
    }
}
