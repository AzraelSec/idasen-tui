use crate::app::{views::panel, App, Views};
use ratatui::{layout::Rect, Frame};
impl App {
    pub fn draw_positions(&mut self, frame: &mut Frame, area: Rect) {
        let area = panel(
            frame,
            area,
            "2  Presets",
            self.state.current_view == Views::SavedPositions,
        );
        let position = self.state.position;
        self.state
            .positions_list
            .draw(frame, area, "No presets • [a] Add", |item| {
                (position.is_some_and(|p| p.position == item.height), "")
            });
    }
}
