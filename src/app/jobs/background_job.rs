use std::{pin::Pin, time::Duration};

use btleplug::{
    api::{BDAddr, Peripheral as _},
    platform::Peripheral,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_stream::{Stream, StreamExt};

use crate::{
    app::actions::{AppAction, MovingDirection},
    bluetooth::{ble_device::BleDevice, manager::BleManager},
    idasen::{Idasen, PositionSpeed},
};

pub enum Update {
    Devices(Vec<BleDevice>),
    Connected(BDAddr, Option<PositionSpeed>),
    ManualSent,
    Disconnected,
    Position(PositionSpeed),
    Finished,
    Error(String),
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Positions = Pin<Box<dyn Stream<Item = PositionSpeed> + Send>>;

struct Session {
    desk: Idasen,
    positions: Positions,
}

impl Session {
    async fn connect(device: Peripheral) -> Result<Self> {
        let desk = Idasen::new(device).await?;
        let positions = match desk.position_and_speed_stream().await {
            Ok(stream) => Box::pin(stream.fuse()),
            Err(error) => {
                let _ = desk.disconnect().await;
                return Err(error.into());
            }
        };
        Ok(Self { desk, positions })
    }

    async fn move_to(
        &mut self,
        height: u16,
        actions: &mut UnboundedReceiver<AppAction>,
        updates: &UnboundedSender<Update>,
    ) -> Result<()> {
        let movement = self.desk.move_to(height);
        tokio::pin!(movement);
        loop {
            tokio::select! {
                biased;
                // The UI allows only Stop or shutdown while moving to a preset.
                _ = actions.recv() => {
                    self.desk.stop().await?;
                    return Ok(());
                }
                result = &mut movement => return Ok(result?),
                sample = self.positions.next() => {
                    let Some(sample) = sample else {
                        self.desk.stop().await?;
                        return Err("Position stream ended".into());
                    };
                    let _ = updates.send(Update::Position(sample));
                }
            }
        }
    }

    async fn close(&mut self) -> Result<()> {
        let stopped = self.desk.stop().await;
        self.desk.disconnect().await?;
        stopped?;
        Ok(())
    }
}

struct Worker {
    manager: BleManager,
    actions: UnboundedReceiver<AppAction>,
    updates: UnboundedSender<Update>,
    session: Option<Session>,
}

pub async fn run(
    manager: BleManager,
    actions: UnboundedReceiver<AppAction>,
    updates: UnboundedSender<Update>,
) -> Result<()> {
    let mut worker = Worker {
        manager,
        actions,
        updates,
        session: None,
    };
    while let Some(action) = worker.next_action().await {
        if worker.updates.is_closed() {
            break;
        }
        let result = worker.execute(action).await;
        let update = result.unwrap_or_else(|error| Update::Error(error.to_string()));
        if worker.updates.send(update).is_err() {
            break;
        }
    }
    if let Some(mut session) = worker.session {
        session.close().await?;
    }
    Ok(())
}

impl Worker {
    async fn next_action(&mut self) -> Option<AppAction> {
        while let Some(session) = &mut self.session {
            tokio::select! {
                action = self.actions.recv() => return action,
                sample = session.positions.next() => match sample {
                    Some(sample) => {
                        let _ = self.updates.send(Update::Position(sample));
                    }
                    None => {
                        let _ = session.close().await;
                        self.session = None;
                        let _ = self.updates.send(Update::Disconnected);
                    }
                }
            }
        }
        self.actions.recv().await
    }

    async fn execute(&mut self, action: AppAction) -> Result<Update> {
        match action {
            AppAction::Scan => Ok(Update::Devices(self.manager.scan().await?)),
            AppAction::Connect(device) => self.connect(device).await,
            AppAction::Move(direction) => {
                let session = self.session.as_mut().ok_or("Desk disconnected")?;
                let desk = &session.desk;
                match direction {
                    MovingDirection::Up => {
                        desk.up().await?;
                        return Ok(Update::ManualSent);
                    }
                    MovingDirection::Down => {
                        desk.down().await?;
                        return Ok(Update::ManualSent);
                    }
                    MovingDirection::Stop => desk.stop().await?,
                    MovingDirection::ToHeight(height) => {
                        session
                            .move_to(height, &mut self.actions, &self.updates)
                            .await?;
                    }
                }
                Ok(Update::Finished)
            }
        }
    }

    async fn connect(&mut self, device: Peripheral) -> Result<Update> {
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.desk.mac_addr == device.address())
        {
            return Ok(Update::Finished);
        }
        let mut new = Session::connect(device).await?;
        if let Some(old) = &mut self.session {
            if let Err(error) = old.close().await {
                let _ = new.close().await;
                return Err(error);
            }
        }
        let addr = new.desk.mac_addr;

        let initial =
            tokio::time::timeout(Duration::from_secs(2), new.desk.position_and_speed()).await;
        self.session = Some(new);
        Ok(Update::Connected(
            addr,
            initial.ok().and_then(|sample| sample.ok()),
        ))
    }
}
