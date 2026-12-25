use crate::app::{views::section, App, Views};
use ratatui::{layout::Rect, Frame};
impl App {
    pub fn draw_positions(&mut self, frame: &mut Frame, area: Rect) {
        let area = section(
            self.theme,
            frame,
            area,
            "2  Presets",
            self.state.current_view == Views::SavedPositions,
        );
        let padding = (area
            .height
            .saturating_sub(self.state.positions_list.iter().len() as u16)
            / 3)
        .min(4);
        let area = Rect::new(area.x, area.y + padding, area.width, area.height - padding);
        let position = self.state.position;
        self.state
            .positions_list
            .draw(frame, area, "No presets • [a] Add", |item| {
                (
                    position.is_some_and(|p| p.position == item.height),
                    self.target == Some(item.height),
                    "",
                )
            });
    }
}
