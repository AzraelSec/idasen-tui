use crate::{
    app::{
        views::{section, ACCENT, MINT},
        App, Views,
    },
    idasen::{Direction, MAX_HEIGHT, MIN_HEIGHT},
};
use ratatui::{layout::Rect, style::Stylize, text::Line, widgets::Paragraph, Frame};
use tui_big_text::{BigText, PixelSize};

impl App {
    pub fn draw_movement(&self, frame: &mut Frame, area: Rect) {
        let area = section(
            self.theme,
            frame,
            area,
            "1  Desk",
            self.state.current_view == Views::Movement,
        );
        if crate::app::views::is_compact(frame.size()) {
            self.draw_reading(frame, area);
        } else {
            use ratatui::layout::{Constraint::*, Layout};
            let [reading, gauge] =
                Layout::vertical([Min(4), Length(if area.height >= 10 { 2 } else { 1 })])
                    .areas(area);
            self.draw_reading(frame, reading);
            self.draw_gauge(frame, gauge);
        }
    }
    pub fn draw_reading(&self, frame: &mut Frame, area: Rect) {
        let Some(p) = self.state.position else {
            let text = if self.state.connected_device.is_some() {
                "Waiting for height"
            } else {
                "[3] Connect a desk"
            };
            frame.render_widget(Paragraph::new(text).centered(), area);
            return;
        };
        let direction = match p.get_direction() {
            Direction::Idle => "Idle",
            Direction::Up => "↑ Moving up",
            Direction::Down => "↓ Moving down",
        };
        let compact = crate::app::views::is_compact(frame.size());
        if compact {
            let [reading, gauge, target] =
                ratatui::layout::Layout::vertical([ratatui::layout::Constraint::Length(1); 3])
                    .areas(area);
            frame.render_widget(
                Paragraph::new(format!(" {:.2} cm    {direction}", p.position_to_cm()))
                    .fg(MINT)
                    .bold(),
                reading,
            );
            self.draw_gauge(frame, gauge);
            self.draw_target(frame, target);
            return;
        }
        let height = format!("{:.2}", p.position_to_cm());
        let big = area.width >= 30 && area.height >= 7;
        let y = area.y + area.height.saturating_sub(if big { 7 } else { 4 }) / 2;
        let row = |offset| Rect::new(area.x, y + offset, area.width, 1).intersection(area);
        if big {
            let x = area.x + (area.width - height.len() as u16 * 4 - 3) / 2;
            let number = BigText::builder()
                .pixel_size(PixelSize::Quadrant)
                .lines(vec![Line::from(height.as_str()).fg(ACCENT)])
                .build()
                .unwrap();
            frame.render_widget(number, Rect::new(x, y, 24, 4));
            frame.render_widget(
                Paragraph::new("cm").fg(ACCENT),
                Rect::new(area.right() - (x - area.x) - 2, y + 3, 2, 1),
            );
        } else {
            frame.render_widget(
                Paragraph::new(format!("{height} cm")).bold().centered(),
                row(0),
            );
        }
        let base = if big { 5 } else { 1 };
        frame.render_widget(
            Paragraph::new(if big {
                format!("{height} cm   ·   {direction}")
            } else {
                direction.into()
            })
            .fg(MINT)
            .centered(),
            row(base),
        );
        self.draw_target(frame, row(base + 1));
    }

    pub fn draw_gauge(&self, frame: &mut Frame, area: Rect) {
        let Some(p) = self.state.position else {
            return;
        };
        if area.width >= 14 {
            let width = area.width - 10;
            let index = |h: u16| {
                u32::from(h.clamp(MIN_HEIGHT, MAX_HEIGHT) - MIN_HEIGHT) * u32::from(width - 1)
                    / u32::from(MAX_HEIGHT - MIN_HEIGHT)
            };
            let current = index(p.position);
            let target = self.target.map(index);
            let track: String = (0..u32::from(width))
                .map(|i| {
                    if i == current {
                        '●'
                    } else if Some(i) == target {
                        '◇'
                    } else if i < current {
                        '━'
                    } else {
                        '─'
                    }
                })
                .collect();
            frame.render_widget(
                Paragraph::new(format!(" 62 {track} 127"))
                    .fg(ACCENT)
                    .centered(),
                area,
            );
        }
    }
    fn draw_target(&self, frame: &mut Frame, area: Rect) {
        let Some(p) = self.state.position else {
            return;
        };
        if let Some(h) = self.target {
            frame.render_widget(
                Paragraph::new(format!(
                    "◇ {:.2} cm • {:.2} cm left",
                    h as f32 / 100.,
                    p.position.abs_diff(h) as f32 / 100.
                ))
                .yellow()
                .centered(),
                area,
            );
        }
    }
}
