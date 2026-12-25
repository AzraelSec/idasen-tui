use btleplug::api::Peripheral;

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

struct DevicesListView;

impl DevicesListView {
    fn draw_help_bar(frame: &mut Frame, area: Rect, is_connected: bool) {
        let mut buttons = vec![
            "q: quit".to_string(),
            "r: refresh".to_string(),
            "j/k: move selection".to_string(),
            "arrows: move selection".to_string(),
        ];

        if !is_connected {
            buttons.push("<enter>: connect".to_string());
        }

        help_bar::draw(frame, area, buttons)
    }
}

impl App {
    pub fn draw_device_list(&mut self, frame: &mut Frame, view_area: Rect, bar_area: Rect) {
        let state = &mut self.state;

        let mut container = Block::default()
            .title("Devices")
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded);

        if state.current_view == Views::DeviceList {
            container = container.border_style(Style::new().bold().light_red());
        }

        frame.render_widget(container.clone(), view_area);

        let is_highlighted = state
            .devices_list
            .get_selected()
            .is_some_and(|d| Some(d.peripheral.address()) == state.connected_device);
        state
            .devices_list
            .draw(frame, container.inner(view_area), |f| {
                match state.connected_device {
                    None => false,
                    Some(d) => f.peripheral.address() == d,
                }
            });

        if state.current_view == Views::DeviceList {
            DevicesListView::draw_help_bar(frame, bar_area, is_highlighted);
        }
    }
}
