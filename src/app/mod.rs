mod actions;
pub mod config;
mod demo;
mod editor;
mod jobs;
#[cfg(test)]
mod snapshots;
mod state;
mod views;

use self::{
    actions::{AppAction, MovingDirection},
    config::Config,
    jobs::background_job::{self, Update},
    state::{State, Status},
};
use crate::{bluetooth::manager::BleManager, tui::notification_list::Notification};
use btleplug::api::{BDAddr, Peripheral};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind};
use ratatui::{backend::Backend, Terminal};
use std::{
    io,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Views {
    Movement,
    SavedPositions,
    DeviceList,
}

impl Views {
    fn next(self) -> Self {
        match self {
            Self::Movement => Self::SavedPositions,
            Self::SavedPositions => Self::DeviceList,
            Self::DeviceList => Self::Movement,
        }
    }

    fn previous(self) -> Self {
        match self {
            Self::Movement => Self::DeviceList,
            Self::SavedPositions => Self::Movement,
            Self::DeviceList => Self::SavedPositions,
        }
    }
}

pub struct App {
    state: State,
    demo: bool,
    started: Instant,
    help: bool,
    theme: views::Theme,
    editor: Option<editor::Editor>,
    default_mac: Option<String>,
    target: Option<u16>,
    notifications: Vec<Notification>,
    actions: UnboundedSender<AppAction>,
    preferred: Option<BDAddr>,
    last_device: Option<BDAddr>,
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
        let preferred = config
            .predefined_mac
            .as_ref()
            .map(|mac| mac.parse())
            .transpose();
        let mut app = Self {
            state: State::new(config.saved_positions),
            demo: false,
            started: Instant::now(),
            help: false,
            theme: config.theme,
            editor: None,
            default_mac: config.predefined_mac,
            target: None,
            notifications: vec![],
            actions,
            preferred: None,
            last_device: None,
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
            if self.actions.is_closed() {
                return Err(io::Error::other("Bluetooth worker stopped"));
            }
            terminal.draw(|frame| self.draw(frame))?;
            if event::poll(Duration::from_millis(100))? {
                if let Event::Key(key) = event::read()? {
                    if self.editor.is_none()
                        && key.kind == KeyEventKind::Press
                        && key.code == KeyCode::Char('q')
                    {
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
            Update::DiscoveryStop(result) => {
                match result {
                    Ok(()) => self.notify("Stop sent", false),
                    Err(message) => self.notify(format!("Stop failed: {message}"), true),
                }
                return;
            }
            Update::Position(sample) => {
                self.state.position = Some(sample);
                return;
            }
            Update::Disconnected => {
                self.state.status = None;
                self.target = None;
                self.state.current_view = Views::DeviceList;
                self.state.connected_device = None;
                self.state.position = None;
                self.notify("Desk disconnected • [c] Reconnect", true);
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
                    self.notify("Desk not found • [r] Scan again", true);
                } else {
                    self.notify("Device scan complete", false);
                }
            }
            Update::ManualSent if self.state.status == Some(Status::Stopping) => return,
            Update::ManualSent => {}
            Update::Connected(addr, position) => {
                if self.state.current_view == Views::DeviceList {
                    self.state.current_view = Views::Movement;
                }
                self.state.position = position;
                self.state.connected_device = Some(addr);
                self.last_device = Some(addr);
                self.notify("Desk connected", false);
            }
            Update::Finished => {}
            Update::Error(message) => {
                self.preferred = None;
                self.notify(message, true);
            }
        }
        self.target = None;
        self.state.status = None;
    }

    fn send(&mut self, action: AppAction) {
        self.state.status = match action {
            AppAction::Scan => Some(Status::Scanning),
            AppAction::StopDuringDiscovery(_) => self.state.status,
            AppAction::Connect(_) => Some(Status::Connecting),
            AppAction::Move(MovingDirection::ToHeight(h)) => {
                self.target = Some(h);
                Some(Status::Moving)
            }
            AppAction::Move(MovingDirection::Stop) => Some(Status::Stopping),
            _ => Some(Status::Manual),
        };
        let _ = self.actions.send(action);
    }

    fn handle_key(&mut self, key: KeyEvent) {
        use KeyCode::*;
        let connected = self.state.connected_device.is_some();
        let editing_idle = self.editor.is_some()
            && self.state.status.is_none()
            && self.state.position.is_some_and(|p| p.speed == 0);
        if connected
            && !editing_idle
            && matches!(
                (key.kind, key.code),
                (KeyEventKind::Release, Char('u' | 'd')) | (KeyEventKind::Press, Char(' '))
            )
        {
            match self.state.status {
                Some(Status::Scanning | Status::Connecting) => {
                    if let Some(addr) = self.state.connected_device {
                        self.send(AppAction::StopDuringDiscovery(addr));
                    }
                }
                Some(Status::Stopping) => (),
                _ => self.send(AppAction::Move(MovingDirection::Stop)),
            }
            return;
        }
        if key.kind != KeyEventKind::Press {
            return;
        }
        if self.editor.is_some() {
            self.edit_key(key.code);
            return;
        }
        match key.code {
            Char('?') => self.help = !self.help,
            Esc => self.help = false,
            _ if self.help => (),
            Char('1') => self.state.current_view = Views::Movement,
            Char('2') => self.state.current_view = Views::SavedPositions,
            Char('3') => self.state.current_view = Views::DeviceList,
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
                (Views::DeviceList, Char('f')) if !self.demo => self.toggle_default(),
                (Views::DeviceList, Char('i')) if !self.demo => {
                    if let Some(device) = self.state.devices_list.get_selected() {
                        self.notify(format!("Address: {}", device.peripheral.address()), false);
                    }
                }
                (Views::DeviceList, Char('c')) if !connected => {
                    self.preferred = self
                        .last_device
                        .or_else(|| self.default_mac.as_deref()?.parse().ok());
                    if self.preferred.is_some() {
                        self.send(AppAction::Scan);
                    } else {
                        self.notify("Select a device and press Enter", false);
                    }
                }
                (Views::DeviceList, Char('r')) if !self.demo => self.send(AppAction::Scan),
                (Views::DeviceList, Enter) => {
                    if let Some(device) = self.state.devices_list.get_selected().cloned() {
                        self.send(AppAction::Connect(device.peripheral));
                    }
                }
                (Views::SavedPositions, Char('a' | 'e') | Delete) => self.open_editor(code),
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
        for view in [Views::Movement, Views::SavedPositions, Views::DeviceList] {
            app.handle_key(key(KeyCode::Tab));
            assert_eq!(app.state.current_view, view);
            assert_eq!(view.previous().next(), view);
        }
        app.handle_key(key(KeyCode::BackTab));
        assert_eq!(app.state.current_view, Views::SavedPositions);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn release_stops_manual_motion_after_focus_changes() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut app = App::new(Config::default(), tx);
        app.apply(Update::Connected(BDAddr::default(), None));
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
    #[test]
    fn shows_target_and_stops_with_help_open() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut app = App::new(Config::default(), tx);
        app.apply(Update::Connected(
            BDAddr::default(),
            Some(crate::idasen::PositionSpeed {
                position: 8000,
                speed: 1,
            }),
        ));
        app.send(AppAction::Move(MovingDirection::ToHeight(10000)));
        for (w, h) in [(1, 1), (40, 12), (80, 24)] {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            terminal.draw(|f| app.draw(f)).unwrap();
            if w >= 40 {
                let text: String = terminal
                    .backend()
                    .buffer()
                    .content
                    .iter()
                    .map(|c| c.symbol())
                    .collect();
                assert!(text.contains("20.00 cm left"));
            }
        }
        app.handle_key(key(KeyCode::Char('?')));
        app.handle_key(key(KeyCode::Char(' ')));
        rx.try_recv().unwrap();
        assert!(matches!(
            rx.try_recv(),
            Ok(AppAction::Move(MovingDirection::Stop))
        ));
    }
    #[test]
    fn reconnect_scans_for_last_desk_only_on_request() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut app = App::new(Config::default(), tx);
        app.apply(Update::Connected(BDAddr::default(), None));
        app.apply(Update::Disconnected);
        assert!(rx.try_recv().is_err());
        app.handle_key(key(KeyCode::Char('c')));
        assert!(matches!(rx.try_recv(), Ok(AppAction::Scan)));
        app.apply(Update::Devices(vec![]));
        assert!(app.preferred.is_none());
    }
    fn screen(app: &mut App, w: u16, h: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }
    #[test]
    fn keeps_height_visible_when_switching_compact_panels() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(Config::default(), tx);
        app.apply(Update::Connected(
            BDAddr::default(),
            Some(crate::idasen::PositionSpeed {
                position: 9450,
                speed: 1,
            }),
        ));
        assert!(screen(&mut app, 80, 24).contains("3  Devices   /"));
        for label in ["2  Presets", "3  Devices", "1  Desk"] {
            app.handle_key(key(KeyCode::Tab));
            let small = screen(&mut app, 44, 12);
            for expected in [label, "94.50 cm", "Space Stop"] {
                assert!(small.contains(expected));
            }
        }
        app.handle_key(key(KeyCode::BackTab));
        assert!(screen(&mut app, 80, 24).contains("▸ 3  Devices"));
    }
    #[test]
    fn stop_during_scan_or_connect_keeps_other_commands_locked() {
        for status in [Status::Scanning, Status::Connecting] {
            let (tx, mut rx) = mpsc::unbounded_channel();
            let mut app = App::new(Config::default(), tx);
            let active = BDAddr::default();
            app.apply(Update::Connected(active, None));
            app.state.status = Some(status);
            app.handle_key(key(KeyCode::Char(' ')));
            let mut release = key(KeyCode::Char('u'));
            release.kind = KeyEventKind::Release;
            app.handle_key(release);
            for result in [Ok(()), Err("write failed".into())] {
                assert!(
                    matches!(rx.try_recv(),Ok(AppAction::StopDuringDiscovery(addr)) if addr==active)
                );
                app.apply(Update::DiscoveryStop(result));
                assert_eq!(app.state.status, Some(status));
                app.handle_key(key(KeyCode::Char('u')));
            }
            assert!(rx.try_recv().is_err());
            assert!(screen(&mut app, 80, 24).contains("Stop failed"));
        }
    }

    #[test]
    fn configured_theme_stays_fixed_when_p_is_pressed() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let config = serde_json::from_str(r#"{"theme":"terminal"}"#).unwrap();
        let mut app = App::new(config, tx);
        app.handle_key(key(KeyCode::Char('p')));
        assert_eq!(app.theme, config::Theme::Terminal);
        assert!(app.notifications.is_empty());
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn marks_only_the_closest_preset_within_one_millimeter() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let config=serde_json::from_str(r#"{"saved_positions":[{"name":"Near","height":8000},{"name":"Closer","height":8008}]}"#).unwrap();
        let mut app = App::new(config, tx);
        app.state.current_view = Views::SavedPositions;
        for (height, expected) in [(7990, "● Near"), (8007, "● Closer"), (8019, "")] {
            app.apply(Update::Position(crate::idasen::PositionSpeed {
                position: height,
                speed: 0,
            }));
            let text = screen(&mut app, 44, 12);
            assert!(text.contains(expected));
            assert_eq!(text.matches('●').count(), usize::from(!expected.is_empty()));
        }
    }
}
