use btleplug::{
    api::{Peripheral as _, PeripheralProperties},
    platform::Peripheral,
};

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
    fn render_row(&self) -> String {
        format!(
            "{} ({})",
            self.properties.local_name.as_deref().unwrap_or("unknown"),
            self.peripheral.address()
        )
    }
}
