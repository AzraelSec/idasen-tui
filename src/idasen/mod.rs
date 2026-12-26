#[cfg(test)]
mod calibration;
#[cfg(test)]
mod comparison;
#[cfg(test)]
mod controller;
#[cfg(test)]
mod simulator;
/*
 * Original code adapted from Idasen
 * License: MIT
 * Author: aklajnert
 * Repository: https://github.com/aklajnert/idasen
 */
use btleplug::api::Peripheral as _;
use btleplug::api::{BDAddr, Characteristic, WriteType};
use btleplug::platform::Peripheral;
use std::{
    cmp::{max, Ordering},
    time::{Duration, Instant},
};

use tokio_stream::{Stream, StreamExt};
use uuid::Uuid;

const CONTROL_UUID: Uuid = Uuid::from_bytes([
    0x99, 0xfa, 0x00, 0x02, 0x33, 0x8a, 0x10, 0x24, 0x8a, 0x49, 0x00, 0x9c, 0x02, 0x15, 0xf7, 0x8a,
]);
const POSITION_UUID: Uuid = Uuid::from_bytes([
    0x99, 0xfa, 0x00, 0x21, 0x33, 0x8a, 0x10, 0x24, 0x8a, 0x49, 0x00, 0x9c, 0x02, 0x15, 0xf7, 0x8a,
]);

const UP: [u8; 2] = [0x47, 0x00];
const DOWN: [u8; 2] = [0x46, 0x00];
const STOP: [u8; 2] = [0xFF, 0x00];

pub const MIN_HEIGHT: u16 = 6200;
pub const MAX_HEIGHT: u16 = 12700;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct PositionSpeed {
    // tenth mm
    pub position: u16,
    // unknown
    pub speed: i16,
}

#[derive(Debug)]
pub enum Direction {
    Idle,
    Up,
    Down,
}

impl PositionSpeed {
    fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let &[lo, hi, speed_lo, speed_hi, ..] = bytes else {
            return Err(Error::InvalidPosition);
        };
        let position = u16::from_le_bytes([lo, hi])
            .checked_add(MIN_HEIGHT)
            .filter(|&height| height <= MAX_HEIGHT)
            .ok_or(Error::InvalidPosition)?;
        Ok(Self {
            position,
            speed: i16::from_le_bytes([speed_lo, speed_hi]),
        })
    }

    pub fn position_to_cm(&self) -> f32 {
        self.position as f32 * 0.01
    }

    pub fn get_direction(&self) -> Direction {
        match self.speed.cmp(&0) {
            Ordering::Equal => Direction::Idle,
            Ordering::Greater => Direction::Up,
            Ordering::Less => Direction::Down,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Bluetooth characteristics not found: '{}'.", _0)]
    CharacteristicsNotFound(&'static str),

    #[error("Target height must be between 62 and 127 cm.")]
    PositionNotInRange,

    #[error("Desk movement timed out")]
    MovementTimeout,

    #[error("Invalid desk position packet")]
    InvalidPosition,

    #[error("bluetooth error {0}")]
    Bluetooth(#[from] btleplug::Error),
}

pub struct Idasen {
    pub mac_addr: BDAddr,
    device: Peripheral,
    control_characteristic: Characteristic,
    position_characteristic: Characteristic,
}

impl Idasen {
    pub async fn new(desk: Peripheral) -> Result<Self, Error> {
        let already_connected = desk.is_connected().await?;
        if !already_connected {
            desk.connect().await?;
        }
        let result = Self::discover(&desk).await;
        if result.is_err() && !already_connected {
            let _ = desk.disconnect().await;
        }
        result
    }

    async fn discover(desk: &Peripheral) -> Result<Self, Error> {
        desk.discover_services().await?;
        let characteristics = desk.characteristics();
        let find = |uuid, name| {
            characteristics
                .iter()
                .find(|c| c.uuid == uuid)
                .cloned()
                .ok_or(Error::CharacteristicsNotFound(name))
        };
        let control_characteristic = find(CONTROL_UUID, "Control")?;
        let position_characteristic = find(POSITION_UUID, "Position")?;
        desk.subscribe(&position_characteristic).await?;
        Ok(Self {
            device: desk.clone(),
            mac_addr: desk.address(),
            control_characteristic,
            position_characteristic,
        })
    }

    pub async fn disconnect(&self) -> Result<(), Error> {
        if self.device.is_connected().await? {
            self.device.disconnect().await?;
        }
        Ok(())
    }

    async fn command(&self, bytes: &[u8]) -> btleplug::Result<()> {
        self.device
            .write(
                &self.control_characteristic,
                bytes,
                WriteType::WithoutResponse,
            )
            .await
    }

    pub async fn up(&self) -> btleplug::Result<()> {
        self.command(&UP).await
    }
    pub async fn down(&self) -> btleplug::Result<()> {
        self.command(&DOWN).await
    }
    pub async fn stop(&self) -> btleplug::Result<()> {
        self.command(&STOP).await
    }

    /// Attempt a stop on completion, read/write failure, or timeout.
    pub async fn move_to(&self, target_position: u16) -> Result<(), Error> {
        if !(MIN_HEIGHT..=MAX_HEIGHT).contains(&target_position) {
            return Err(Error::PositionNotInRange);
        }
        let result = tokio::time::timeout(
            Duration::from_secs(60),
            self.move_to_target(target_position),
        )
        .await;
        let stopped = self.stop().await;
        result.map_err(|_| Error::MovementTimeout)??;
        Ok(stopped?)
    }

    async fn move_to_target(&self, target_position: u16) -> Result<(), Error> {
        let mut last_position = self.position().await?;
        let mut last_read = Instant::now();
        loop {
            let current = self.position().await?;
            let remaining = target_position.abs_diff(current);
            if remaining <= 10 {
                return Ok(());
            }

            // Estimate half a second of travel in tenths of a millimetre.
            let elapsed = last_read.elapsed().as_millis().max(1);
            let braking_distance = u128::from(last_position.abs_diff(current)) * 500 / elapsed;
            if current < target_position {
                self.up().await?;
            } else {
                self.down().await?;
            }
            if u128::from(remaining) < max(braking_distance, 50) {
                self.stop().await?;
            }
            last_position = self.position().await?;
            last_read = Instant::now();
        }
    }

    /// Return the desk height in tenth millimeters (1m = 10000)
    pub async fn position(&self) -> Result<u16, Error> {
        Ok(self.position_and_speed().await?.position)
    }

    /// Return the desk height in tenth millimeters and speed in unknown dimension
    pub async fn position_and_speed(&self) -> Result<PositionSpeed, Error> {
        let value = self.device.read(&self.position_characteristic).await?;
        PositionSpeed::from_bytes(&value)
    }

    /// Listen to position and speed changes
    pub async fn position_and_speed_stream(
        &self,
    ) -> Result<impl Stream<Item = PositionSpeed>, Error> {
        Ok(self
            .device
            .notifications()
            .await?
            .filter_map(|notification| {
                if notification.uuid == POSITION_UUID {
                    PositionSpeed::from_bytes(&notification.value).ok()
                } else {
                    None
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_little_endian_height_and_signed_speed() {
        let sample = PositionSpeed::from_bytes(&[0x34, 0x01, 0xfe, 0xff]).unwrap();
        assert_eq!(sample.position, MIN_HEIGHT + 308);
        assert_eq!(sample.speed, -2);
        assert!(matches!(sample.get_direction(), Direction::Down));
    }

    #[test]
    fn rejects_truncated_and_impossible_heights() {
        for bytes in [&[][..], &[1, 2, 3], &[255, 255, 0, 0], &[101, 25, 0, 0]] {
            assert!(PositionSpeed::from_bytes(bytes).is_err());
        }
        assert_eq!(
            PositionSpeed::from_bytes(&[100, 25, 0, 0])
                .unwrap()
                .position,
            MAX_HEIGHT
        );
    }
}
