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
    fn render_row(&self) -> String {
        format!("{} ({:.2}cm)", self.name, self.height as f32 * 0.01)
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
            current_view: Views::Connection,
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
