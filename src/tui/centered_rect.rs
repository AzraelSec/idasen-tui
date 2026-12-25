use ratatui::{layout::Rect, text::Text};

pub fn centered_rect_text(area: Rect, content: Text) -> Rect {
    let width = (content.width() + 2).min(area.width as usize) as u16;
    let height = (content.height() + 2).min(area.height as usize) as u16;
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}
