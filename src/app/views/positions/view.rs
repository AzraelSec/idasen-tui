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
        let count = self.state.positions_list.iter().len();
        let height = usize::from(area.height);
        let roomy = !crate::app::views::is_compact(frame.size()) && count > 0;
        let padding = u16::from(roomy && count < height);
        // One row below the heading plus one gap between each pair of presets.
        let gap = u16::from(roomy && count <= height / 2);
        let area = Rect::new(area.x, area.y + padding, area.width, area.height - padding);
        let position = self.state.position;
        self.state
            .positions_list
            .draw(frame, area, "No presets • [a] Add", gap, |item| {
                (
                    position.is_some_and(|p| p.position == item.height),
                    self.target == Some(item.height),
                    "",
                )
            });
    }
}
