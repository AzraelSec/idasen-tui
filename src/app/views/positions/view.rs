use ratatui::{
    layout::Rect,
    style::{Style, Stylize},
    widgets::{Block, BorderType, Borders},
    Frame,
};

use crate::{
    app::{App, Views},
    tui::help_bar,
};

struct PositionsView;

impl PositionsView {
    fn draw_help_bar(frame: &mut Frame, area: Rect, is_connected: bool) {
        let mut buttons = vec![
            "q: quit".to_string(),
            "j/k: move selection".to_string(),
            "arrows: move selection".to_string(),
        ];

        if is_connected {
            buttons.push("<enter>: select".to_string());
        }

        help_bar::draw(frame, area, buttons)
    }
}

impl App {
    pub fn draw_positions(&mut self, frame: &mut Frame, view_area: Rect, bar_area: Rect) {
        let state = &mut self.state;

        let mut container = Block::default()
            .borders(Borders::ALL)
            .title("Saved positions")
            .border_type(BorderType::Rounded);

        if state.current_view == Views::SavedPositions {
            container = container.border_style(Style::new().bold().light_red());
        }

        frame.render_widget(container.clone(), view_area);
        state
            .positions_list
            .draw(frame, container.inner(view_area), |_| false);

        if state.current_view == Views::SavedPositions {
            PositionsView::draw_help_bar(frame, bar_area, state.connected_device.is_some())
        }
    }
}
