use crate::app::{views::panel, App, Views};
use btleplug::api::Peripheral;
use ratatui::{layout::Rect, Frame};
impl App {
    pub fn draw_device_list(&mut self, frame: &mut Frame, area: Rect) {
        let area = panel(
            frame,
            area,
            "3  Devices",
            self.state.current_view == Views::DeviceList,
        );
        let connected = self.state.connected_device;
        let empty = if self.demo {
            "● Desk 01  ·  Simulated"
        } else if connected.is_some() {
            "Connected • [r] Rescan"
        } else {
            "No desks found • [r] Scan"
        };
        self.state.devices_list.draw(frame, area, empty, |item| {
            Some(item.peripheral.address()) == connected
        });
    }
}
