use std::time::Duration;

use btleplug::api::{Central, Manager as _, ScanFilter};
use btleplug::platform::{Adapter, Manager};
use tokio::task::JoinSet;

use super::ble_device::BleDevice;

pub struct BleManager(Manager);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("No Bluetooth adapter found")]
    NoAdapter,
    #[error(transparent)]
    Bluetooth(#[from] btleplug::Error),
    #[error(transparent)]
    ScanTask(#[from] tokio::task::JoinError),
}

impl BleManager {
    pub async fn new() -> Result<Self, Error> {
        Ok(Self(Manager::new().await?))
    }

    pub async fn scan(&self) -> Result<Vec<BleDevice>, Error> {
        let mut jobs = JoinSet::new();
        for adapter in self.0.adapters().await? {
            jobs.spawn(Self::collect_peripherals(adapter));
        }

        // Let every adapter stop scanning even if a different adapter fails.
        let mut devices = Vec::new();
        let mut failure = Error::NoAdapter;
        let mut succeeded = false;
        while let Some(result) = jobs.join_next().await {
            match result {
                Ok(Ok(found)) => {
                    succeeded = true;
                    devices.extend(found);
                }
                Ok(Err(err)) => failure = err,
                Err(err) => failure = err.into(),
            }
        }
        if succeeded {
            Ok(devices)
        } else {
            Err(failure)
        }
    }

    async fn collect_peripherals(adapter: Adapter) -> Result<Vec<BleDevice>, Error> {
        adapter.start_scan(ScanFilter::default()).await?;
        tokio::time::sleep(Duration::from_secs(5)).await;
        let peripherals = adapter.peripherals().await;
        adapter.stop_scan().await?;
        let mut devices = Vec::new();
        for peripheral in peripherals? {
            if let Ok(device) = BleDevice::new(peripheral).await {
                devices.push(device);
            }
        }
        Ok(devices)
    }
}
