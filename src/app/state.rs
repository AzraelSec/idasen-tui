use btleplug::api::BDAddr;
use serde::{Deserialize, Serialize};

use crate::{
    bluetooth::ble_device::BleDevice,
    idasen::PositionSpeed,
    tui::list::{ListableItem, StatefulList},
};

use super::Views;

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct SavedPosition {
    pub name: String,
    pub height: u16,
}

impl ListableItem for SavedPosition {
    fn render_row(&self, width: usize) -> String {
        use ratatui::text::Line;
        let height = format!("{:.2} cm ", self.height as f32 / 100.);
        let available = width.saturating_sub(height.len());
        let mut name = String::new();
        for ch in self.name.chars().take(available) {
            name.push(ch);
            if Line::from(name.as_str()).width() > available {
                name.pop();
                break;
            }
        }
        let gap = available.saturating_sub(Line::from(name.as_str()).width());
        format!("{name}{}{height}", " ".repeat(gap))
    }
}

pub struct State {
    pub positions_list: StatefulList<SavedPosition>,
    pub devices_list: StatefulList<BleDevice>,
    pub current_view: Views,
    pub status: Option<Status>,
    pub connected_device: Option<BDAddr>,
    pub position: Option<PositionSpeed>,
}

impl State {
    pub fn new(positions: Vec<SavedPosition>) -> Self {
        Self {
            positions_list: StatefulList::with_items(positions),
            devices_list: StatefulList::new(),
            current_view: Views::DeviceList,
            status: None,
            connected_device: None,
            position: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Scanning,
    Connecting,
    Moving,
    Manual,
    Stopping,
}

impl Status {
    pub fn message(self) -> &'static str {
        match self {
            Self::Scanning => "Scanning for devices...",
            Self::Connecting => "Connecting...",
            Self::Moving => "Moving... Space to stop",
            Self::Manual => "Sending command...",
            Self::Stopping => "Stopping...",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_height_aligned_after_wide_preset_names() {
        let item = SavedPosition {
            name: "工作工作工作".into(),
            height: 11000,
        };
        let row = item.render_row(17);
        assert!(row.ends_with("110.00 cm "));
        assert_eq!(ratatui::text::Line::from(row).width(), 17);
    }
}
