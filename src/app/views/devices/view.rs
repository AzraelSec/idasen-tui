use crate::app::{views::section, App, Views};
use btleplug::api::Peripheral;
use ratatui::{layout::Rect, Frame};
impl App {
    pub fn device_summary(&self, frame: &mut Frame, area: Rect) {
        use ratatui::{style::Stylize, widgets::Paragraph};
        let addr = self.state.connected_device;
        let name = if self.demo {
            "Desk 01 · Simulated"
        } else {
            self.state
                .devices_list
                .iter()
                .find(|d| Some(d.peripheral.address()) == addr)
                .and_then(|d| d.properties.local_name.as_deref())
                .unwrap_or("Connected desk")
        };
        let suffix = if self.default_mac.as_deref().and_then(|m| m.parse().ok()) == addr {
            " · Default"
        } else {
            ""
        };
        frame.render_widget(
            Paragraph::new(format!("   3  Devices   /   {name}{suffix}"))
                .fg(crate::app::views::MUTED),
            area,
        );
    }

    pub fn draw_device_list(&mut self, frame: &mut Frame, area: Rect) {
        let area = section(
            self.theme,
            frame,
            area,
            "3  Devices",
            self.state.current_view == Views::DeviceList,
        );
        let connected = self.state.connected_device;
        let empty = if self.demo {
            "● Desk 01  ·  Simulated"
        } else if self.state.status == Some(crate::app::state::Status::Scanning) {
            "Looking for nearby desks…"
        } else if connected.is_some() {
            "Connected • [r] Rescan"
        } else {
            "No desks found • [r] Scan"
        };
        let default = self.default_mac.as_deref().and_then(|m| m.parse().ok());
        self.state
            .devices_list
            .draw(frame, area, empty, 0, |_, item| {
                let addr = Some(item.peripheral.address());
                let suffix = match (addr == connected, addr == default) {
                    (true, true) => "  Connected · Default",
                    (true, false) => "  Connected",
                    (false, true) => "  Default",
                    _ => "",
                };
                (addr == connected, false, suffix)
            });
    }

    pub fn toggle_default(&mut self) {
        let Some(device) = self.state.devices_list.get_selected() else {
            self.notify("Select a device first", true);
            return;
        };
        let addr = device.peripheral.address();
        let same = self.default_mac.as_deref().and_then(|m| m.parse().ok()) == Some(addr);
        let config = crate::app::config::Config {
            theme: self.theme,
            predefined_mac: (!same).then(|| addr.to_string()),
            saved_positions: self.state.positions_list.iter().cloned().collect(),
        };
        let index = self.state.positions_list.selected_index();
        if self.persist(config) {
            if let Some(i) = index {
                self.state.positions_list.select(i);
            }
            self.notify(
                if same {
                    "Default cleared"
                } else {
                    "Will connect on startup"
                },
                false,
            );
        }
    }
}
