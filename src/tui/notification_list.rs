use ratatui::{
    layout::{Alignment, Rect},
    style::{Style, Stylize},
    widgets::{Block, BorderType, Clear, Paragraph, Wrap},
    Frame,
};
use std::time::{Duration, Instant};

pub struct Notification {
    pub message: String,
    pub error: bool,
    pub created: Instant,
}

pub fn draw(frame: &mut Frame, notifications: &mut Vec<Notification>) {
    notifications.retain(|n| n.created.elapsed() < Duration::from_secs(5));
    let area = frame.size();
    let width = area.width.min(45);
    for (i, n) in notifications
        .iter()
        .rev()
        .take(usize::from(area.height / 5))
        .enumerate()
    {
        let rect = Rect::new(
            area.right() - width,
            area.bottom() - 5 * (i as u16 + 1),
            width,
            5,
        );
        let (title, style) = if n.error {
            ("error", Style::new().red())
        } else {
            ("info", Style::new().blue())
        };
        let block = Block::bordered()
            .title(title)
            .border_type(BorderType::Rounded)
            .border_style(style);
        frame.render_widget(Clear, rect);
        frame.render_widget(
            Paragraph::new(n.message.as_str())
                .alignment(Alignment::Center)
                .wrap(Wrap::default())
                .block(block),
            rect,
        );
    }
}
