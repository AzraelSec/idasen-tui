mod app;
mod bluetooth;
mod idasen;
mod tui;

use std::io;

use app::{config::Config, App};
use bluetooth::manager::BleManager;
use crossterm::{
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, crossterm::cursor::Show);
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let demo = std::env::args_os().skip(1).any(|arg| arg == "--demo");
    let live = if demo {
        None
    } else {
        Some((Config::load()?, BleManager::new().await?))
    };
    enable_raw_mode()?;
    let _guard = TerminalGuard;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout))?;
    if let Some((config, manager)) = live {
        App::run(manager, config, &mut terminal).await
    } else {
        Ok(App::demo(&mut terminal)?)
    }
}
