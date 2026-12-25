use btleplug::{api::Peripheral as _, api::PeripheralProperties, platform::Peripheral};

use crate::tui::list::ListableItem;

#[derive(Clone)]
pub struct BleDevice {
    pub peripheral: Peripheral,
    pub properties: PeripheralProperties,
}

impl BleDevice {
    pub async fn new(peripheral: Peripheral) -> btleplug::Result<Self> {
        let properties = peripheral.properties().await?.unwrap_or_default();
        Ok(Self {
            peripheral,
            properties,
        })
    }
}

impl ListableItem for BleDevice {
    fn render_row(&self, _width: usize) -> String {
        self.properties
            .local_name
            .clone()
            .unwrap_or_else(|| "Unnamed device".into())
    }
}
