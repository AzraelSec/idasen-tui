use super::*;
use crate::idasen::PositionSpeed;
use ratatui::backend::TestBackend;

fn snapshot(app: &mut App, name: &str, width: u16, height: u16) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let mut text = String::new();
    for row in terminal.backend().buffer().content.chunks(width.into()) {
        let line: String = row.iter().map(|cell| cell.symbol()).collect();
        text.push_str(line.trim_end());
        text.push('\n');
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/app/snapshots")
        .join(format!("{name}.txt"));
    if std::env::var("UPDATE_IDASEN_SNAPSHOTS").as_deref() == Ok("1") {
        std::fs::write(&path, &text).unwrap();
    }
    assert_eq!(std::fs::read_to_string(path).unwrap(), text, "{name}");
}

#[test]
fn dashboard_layouts_match_snapshots() {
    let (tx, _rx) = mpsc::unbounded_channel();
    let mut app=App::new(serde_json::from_str(r#"{"saved_positions":[{"name":"Sitting","height":7250},{"name":"Focus","height":9000},{"name":"Standing","height":11000}]}"#).unwrap(),tx);
    snapshot(&mut app, "disconnected", 80, 24);
    app.demo = true;
    app.theme = views::Theme::Nordic;
    app.apply(Update::Connected(
        BDAddr::default(),
        Some(PositionSpeed {
            position: 7250,
            speed: 0,
        }),
    ));
    app.notifications.clear();
    snapshot(&mut app, "nordic", 80, 24);
    app.state.current_view = Views::SavedPositions;
    app.state.positions_list.select(1);
    app.target = Some(11000);
    snapshot(&mut app, "compact", 44, 12);
}

#[test]
fn focus_moves_between_surfaces_and_terminal_uses_dividers() {
    use crossterm::event::KeyModifiers;
    use ratatui::style::Color;
    let (tx, _rx) = mpsc::unbounded_channel();
    let mut app = App::new(Config::default(), tx);
    app.apply(Update::Connected(BDAddr::default(), None));
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    for theme in [views::Theme::Nordic, views::Theme::Light] {
        app.theme = theme;
        terminal.draw(|frame| app.draw(frame)).unwrap();
        let b = terminal.backend().buffer();
        let focused = b.get(2, 4).bg;
        let idle = b.get(47, 4).bg;
        let rail = b.get(0, 4).bg;
        assert_ne!(focused, idle);
        assert_ne!(rail, focused);
        assert_eq!(rail, b.get(2, 3).fg);
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        terminal.draw(|frame| app.draw(frame)).unwrap();
        let b = terminal.backend().buffer();
        assert_eq!(b.get(2, 4).bg, idle);
        assert_eq!(b.get(47, 4).bg, focused);
        assert_eq!(b.get(45, 4).bg, rail);
        app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
    }
    app.theme = views::Theme::Terminal;
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let b = terminal.backend().buffer();
    assert_eq!(b.get(44, 4).symbol(), "│");
    assert!(b.content.iter().all(|cell| cell.bg == Color::Reset));
}

#[test]
fn preset_selection_survives_resizing_and_scrolls_into_view() {
    let (tx, _rx) = mpsc::unbounded_channel();
    let mut app = App::new(Config::default(), tx);
    app.apply(Update::Connected(
        BDAddr::default(),
        Some(PositionSpeed {
            position: 7250,
            speed: 0,
        }),
    ));
    app.state.current_view = Views::SavedPositions;
    app.state.positions_list.set(
        (0..10)
            .map(|i| state::SavedPosition {
                name: format!("Preset {i}"),
                height: 7200 + i * 100,
            })
            .collect(),
    );
    app.state.positions_list.select_prev();
    for (w, h) in [(44, 12), (70, 18), (80, 40), (80, 24), (12, 6)] {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        if w >= 44 {
            assert!(text.contains("▸   Preset 9"), "{w}×{h}");
        }
    }
}

#[test]
fn selection_highlight_stops_before_preset_spacing() {
    use ratatui::style::Modifier;
    let (tx, _rx) = mpsc::unbounded_channel();
    let mut app = App::new(Config::default(), tx);
    app.state.current_view = Views::SavedPositions;
    app.state.positions_list.set(vec![state::SavedPosition {
        name: "Standing".into(),
        height: 11000,
    }]);
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let highlighted = terminal
        .backend()
        .buffer()
        .content
        .chunks(80)
        .filter(|row| {
            row.iter()
                .any(|cell| cell.modifier.contains(Modifier::REVERSED))
        })
        .count();
    assert_eq!(highlighted, 1);
}

#[test]
fn preset_miss_shows_both_heights_and_reason_above_stop() {
    use crate::idasen::controller::{Fault, MissReason};
    let (tx, _rx) = mpsc::unbounded_channel();
    let mut app = App::new(Config::default(), tx);
    app.demo = true;
    app.apply(Update::Connected(
        BDAddr::default(),
        Some(PositionSpeed {
            position: 8910,
            speed: 0,
        }),
    ));
    app.apply(Update::Error(
        Fault::Missed {
            position: 8910,
            target: 9000,
            reason: MissReason::TooFar,
        }
        .to_string(),
    ));
    for (w, h) in [(44, 12), (80, 24)] {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        let lines: Vec<String> = terminal
            .backend()
            .buffer()
            .content
            .chunks(w.into())
            .map(|row| row.iter().map(|c| c.symbol()).collect())
            .collect();
        let footer = &lines[lines.len() - 4..];
        assert_eq!(footer[0].trim(), "Stopped 89.10 cm · Target 90.00 cm");
        assert_eq!(footer[1].trim(), "-9.0 mm · Beyond 8 mm correction range");
        assert!(footer[2].contains("Stop"));
    }
}
