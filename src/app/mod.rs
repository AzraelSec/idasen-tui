mod actions;
pub mod config;
mod demo;
mod jobs;
mod state;
mod views;

use self::{
    actions::{AppAction, MovingDirection},
    config::Config,
    jobs::background_job::{self, Update},
    state::{State, Status},
};
use crate::{
    bluetooth::manager::BleManager,
    tui::{
        centered_rect::centered_rect_text,
        notification_list::{self, Notification},
    },
};
use btleplug::api::{BDAddr, Peripheral};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind};
use ratatui::{
    backend::Backend,
    layout::{Alignment, Constraint, Direction, Layout},
    text::Text,
    widgets::{Block, BorderType, Clear, Paragraph},
    Frame, Terminal,
};
use std::{
    io,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Views {
    Connection,
    Movement,
    SavedPositions,
    DeviceList,
}

impl Views {
    fn next(self) -> Self {
        match self {
            Self::Connection => Self::Movement,
            Self::Movement => Self::SavedPositions,
            Self::SavedPositions => Self::DeviceList,
            Self::DeviceList => Self::Connection,
        }
    }

    fn previous(self) -> Self {
        match self {
            Self::Connection => Self::DeviceList,
            Self::Movement => Self::Connection,
            Self::SavedPositions => Self::Movement,
            Self::DeviceList => Self::SavedPositions,
        }
    }
}

pub struct App {
    state: State,
    demo: bool,
    notifications: Vec<Notification>,
    actions: UnboundedSender<AppAction>,
    preferred: Option<BDAddr>,
}

impl App {
    pub async fn run<B: Backend>(
        manager: BleManager,
        config: Config,
        terminal: &mut Terminal<B>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let (actions, rx) = mpsc::unbounded_channel();
        let (tx, updates) = mpsc::unbounded_channel();
        let mut app = Self::new(config, actions);
        let worker = tokio::spawn(background_job::run(manager, rx, tx));
        app.send(AppAction::Scan);
        // This runs on the main thread. Tokio's worker threads handle Bluetooth.
        let result = app.event_loop(terminal, updates);
        drop(app);
        let joined = tokio::time::timeout(Duration::from_secs(8), worker).await?;
        let shutdown = joined?;
        shutdown?;
        Ok(result?)
    }

    fn new(config: Config, actions: UnboundedSender<AppAction>) -> Self {
        let preferred = config.predefined_mac.map(|mac| mac.parse()).transpose();
        let mut app = Self {
            state: State::new(config.saved_positions),
            demo: false,
            notifications: vec![],
            actions,
            preferred: None,
        };
        match preferred {
            Ok(addr) => app.preferred = addr,
            Err(_) => app.notify("Invalid MAC address in configuration", true),
        }
        app
    }

    fn event_loop<B: Backend>(
        &mut self,
        terminal: &mut Terminal<B>,
        mut updates: UnboundedReceiver<Update>,
    ) -> io::Result<()> {
        loop {
            while let Ok(update) = updates.try_recv() {
                self.apply(update);
            }
            if !self.demo && self.actions.is_closed() {
                return Err(io::Error::other("Bluetooth worker stopped"));
            }
            terminal.draw(|frame| self.draw(frame))?;
            if event::poll(Duration::from_millis(100))? {
                if let Event::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press && key.code == KeyCode::Char('q') {
                        return Ok(());
                    }
                    self.handle_key(key);
                }
            }
        }
    }

    fn notify(&mut self, message: impl Into<String>, error: bool) {
        self.notifications.push(Notification {
            message: message.into(),
            error,
            created: Instant::now(),
        });
    }

    fn apply(&mut self, update: Update) {
        match update {
            Update::Position(sample) => {
                self.state.position = Some(sample);
                return;
            }
            Update::Disconnected => {
                self.state.status = None;
                self.state.connected_device = None;
                self.state.position = None;
                self.notify("Desk disconnected", true);
                return;
            }
            Update::Devices(devices) => {
                self.state.devices_list.set(devices);
                if let Some(addr) = self.preferred.take() {
                    if let Some(device) = self
                        .state
                        .devices_list
                        .iter()
                        .find(|d| d.peripheral.address() == addr)
                        .cloned()
                    {
                        self.send(AppAction::Connect(device.peripheral));
                        return;
                    }
                    self.notify("Configured desk not found", true);
                } else {
                    self.notify("Device scan complete", false);
                }
            }
            Update::ManualSent if self.state.status == Some(Status::Stopping) => return,
            Update::ManualSent => {}
            Update::Connected(addr, position) => {
                self.state.position = position;
                self.state.connected_device = Some(addr);
                self.notify("Desk connected", false);
            }
            Update::Finished => {}
            Update::Error(message) => self.notify(message, true),
        }
        self.state.status = None;
    }

    fn send(&mut self, action: AppAction) {
        self.state.status = match action {
            AppAction::Scan => Some(Status::Scanning),
            AppAction::Connect(_) => Some(Status::Connecting),
            AppAction::Move(MovingDirection::ToHeight(_)) => Some(Status::Moving),
            AppAction::Move(MovingDirection::Stop) => Some(Status::Stopping),
            _ => Some(Status::Manual),
        };
        let _ = self.actions.send(action);
    }

    fn handle_key(&mut self, key: KeyEvent) {
        use KeyCode::*;
        let connected = self.state.connected_device.is_some();
        if connected
            && matches!(
                (key.kind, key.code),
                (KeyEventKind::Release, Char('u' | 'd')) | (KeyEventKind::Press, Char(' '))
            )
        {
            if matches!(
                self.state.status,
                None | Some(Status::Moving | Status::Manual)
            ) {
                self.send(AppAction::Move(MovingDirection::Stop));
            }
            return;
        }
        if key.kind != KeyEventKind::Press {
            return;
        }
        match key.code {
            Tab => self.state.current_view = self.state.current_view.next(),
            BackTab => self.state.current_view = self.state.current_view.previous(),
            _ if self.state.status.is_some() => (),
            code => match (self.state.current_view, code) {
                (Views::Movement, Char('u')) if connected => {
                    self.send(AppAction::Move(MovingDirection::Up))
                }
                (Views::Movement, Char('d')) if connected => {
                    self.send(AppAction::Move(MovingDirection::Down))
                }
                (Views::DeviceList, Char('r')) => self.send(AppAction::Scan),
                (Views::DeviceList, Enter) => {
                    if let Some(device) = self.state.devices_list.get_selected().cloned() {
                        self.send(AppAction::Connect(device.peripheral));
                    }
                }
                (Views::SavedPositions, Enter) if connected => {
                    if let Some(position) = self.state.positions_list.get_selected() {
                        self.send(AppAction::Move(MovingDirection::ToHeight(position.height)));
                    }
                }
                (Views::SavedPositions, Up | Char('k')) => self.state.positions_list.select_prev(),
                (Views::SavedPositions, Down | Char('j')) => {
                    self.state.positions_list.select_next()
                }
                (Views::DeviceList, Up | Char('k')) => self.state.devices_list.select_prev(),
                (Views::DeviceList, Down | Char('j')) => self.state.devices_list.select_next(),
                _ => (),
            },
        }
    }
    fn draw(&mut self, frame: &mut Frame) {
        let layout = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(1), Constraint::Max(3)].as_ref())
            .split(frame.size());

        let (view_area, bar_area) = (layout[0], layout[1]);

        let layout = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(view_area);
        let (view_left_area, view_right_area) = (layout[0], layout[1]);

        let layout = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(view_left_area);
        let (view_left_top_area, view_left_bottom_area) = (layout[0], layout[1]);

        let layout = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(view_right_area);
        let (view_right_top_area, view_right_bottom_area) = (layout[0], layout[1]);

        self.draw_connections(frame, view_left_top_area, bar_area);
        self.draw_movement(frame, view_right_top_area, bar_area);
        self.draw_positions(frame, view_left_bottom_area, bar_area);
        self.draw_device_list(frame, view_right_bottom_area, bar_area);

        if let Some(status) = self.state.status {
            let reason = status.message();
            let area = centered_rect_text(frame.size(), Text::from(reason));
            frame.render_widget(Clear, area);
            frame.render_widget(
                Paragraph::new(reason)
                    .alignment(Alignment::Center)
                    .block(Block::bordered().border_type(BorderType::Rounded)),
                area,
            );
        }
        notification_list::draw(frame, &mut self.notifications);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;
    use ratatui::backend::TestBackend;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn tab_cycles_in_both_directions_without_dispatching_commands() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut app = App::new(Config::default(), tx);
        for view in [
            Views::Movement,
            Views::SavedPositions,
            Views::DeviceList,
            Views::Connection,
        ] {
            app.handle_key(key(KeyCode::Tab));
            assert_eq!(app.state.current_view, view);
            assert_eq!(view.previous().next(), view);
        }
        app.handle_key(key(KeyCode::BackTab));
        assert_eq!(app.state.current_view, Views::DeviceList);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn release_stops_manual_motion_after_focus_changes() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut app = App::new(Config::default(), tx);
        app.apply(Update::Connected(BDAddr::default(), None));
        app.handle_key(key(KeyCode::Tab));
        let mut up = key(KeyCode::Char('u'));
        app.handle_key(up);
        app.handle_key(key(KeyCode::Tab));
        up.kind = KeyEventKind::Release;
        app.handle_key(up);
        assert!(matches!(
            rx.try_recv(),
            Ok(AppAction::Move(MovingDirection::Up))
        ));
        assert!(matches!(
            rx.try_recv(),
            Ok(AppAction::Move(MovingDirection::Stop))
        ));
        app.apply(Update::ManualSent);
        assert_eq!(app.state.status, Some(Status::Stopping));
        app.apply(Update::Finished);
        assert!(app.state.status.is_none());
    }

    #[test]
    fn preset_accepts_stop_and_ignores_duplicate_moves() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut app = App::new(
            serde_json::from_str(r#"{"saved_positions":[{"name":"sit","height":6691}]}"#).unwrap(),
            tx,
        );
        app.state.current_view = Views::SavedPositions;
        app.handle_key(key(KeyCode::Enter));
        assert!(rx.try_recv().is_err());
        app.apply(Update::Connected(BDAddr::default(), None));
        app.handle_key(key(KeyCode::Enter));
        app.handle_key(key(KeyCode::Enter));
        app.handle_key(key(KeyCode::Char(' ')));
        assert!(matches!(
            rx.try_recv(),
            Ok(AppAction::Move(MovingDirection::ToHeight(6691)))
        ));
        assert!(matches!(
            rx.try_recv(),
            Ok(AppAction::Move(MovingDirection::Stop))
        ));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn renders_busy_and_error_states_in_small_terminals() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(Config::default(), tx);
        app.apply(Update::Error("Connection failed".into()));
        assert!(app.state.connected_device.is_none());
        assert!(app.notifications[0].error);
        app.send(AppAction::Scan);
        for (w, h) in [(1, 1), (10, 5), (40, 12), (100, 32)] {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            terminal.draw(|frame| app.draw(frame)).unwrap();
        }
    }
}
