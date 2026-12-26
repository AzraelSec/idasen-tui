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
    DiscoveryStop(std::result::Result<(), String>),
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

async fn stop_if_active<E: std::fmt::Display>(
    requested: BDAddr,
    active: BDAddr,
    stop: impl std::future::Future<Output = std::result::Result<(), E>>,
) -> Update {
    // Constructing the future does not issue the write. Only poll it for the original desk.
    let result = if requested == active {
        stop.await.map_err(|e| e.to_string())
    } else {
        Err("Desk no longer connected".into())
    };
    Update::DiscoveryStop(result)
}

// Keep the operation alive across Stop requests so scans still stop their
// adapters and a partially connected peripheral is never abandoned.
async fn during_discovery<T, F, E>(
    operation: impl std::future::Future<Output = T>,
    active: BDAddr,
    actions: &mut UnboundedReceiver<AppAction>,
    updates: &UnboundedSender<Update>,
    stop: impl Fn() -> F,
) -> T
where
    F: std::future::Future<Output = std::result::Result<(), E>>,
    E: std::fmt::Display,
{
    tokio::pin!(operation);
    loop {
        tokio::select! {
            biased;
            action = actions.recv() => match action {
                Some(AppAction::StopDuringDiscovery(addr)) => {
                    let _ = updates.send(stop_if_active(addr, active, stop()).await);
                }
                None => {
                    let _ = stop().await;
                    return operation.await;
                }
                // The UI blocks every other command during discovery.
                Some(_) => {}
            },
            result = &mut operation => return result,
        }
    }
}

async fn prepare(device: Peripheral) -> Result<(Session, Option<PositionSpeed>)> {
    let new = Session::connect(device).await?;
    let initial = tokio::time::timeout(Duration::from_secs(2), new.desk.position_and_speed()).await;
    Ok((new, initial.ok().and_then(|sample| sample.ok())))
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
            AppAction::Scan => {
                let scan = self.manager.scan();
                let devices = if let Some(active) = self.session.as_ref().map(|s| &s.desk) {
                    during_discovery(
                        scan,
                        active.mac_addr,
                        &mut self.actions,
                        &self.updates,
                        || active.stop(),
                    )
                    .await?
                } else {
                    scan.await?
                };
                Ok(Update::Devices(devices))
            }
            // Discovery may have finished between the key press and dispatch.
            AppAction::StopDuringDiscovery(addr) => {
                let Some(active) = self.session.as_ref().map(|s| &s.desk) else {
                    return Ok(Update::DiscoveryStop(Err("Desk disconnected".into())));
                };
                Ok(stop_if_active(addr, active.mac_addr, active.stop()).await)
            }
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
        let connect = prepare(device);
        let (mut new, initial) = if let Some(active) = self.session.as_ref().map(|s| &s.desk) {
            during_discovery(
                connect,
                active.mac_addr,
                &mut self.actions,
                &self.updates,
                || active.stop(),
            )
            .await?
        } else {
            connect.await?
        };
        if let Some(old) = &mut self.session {
            if let Err(error) = old.close().await {
                let _ = new.close().await;
                return Err(error);
            }
        }
        let addr = new.desk.mac_addr;

        self.session = Some(new);
        Ok(Update::Connected(addr, initial))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::{mpsc, oneshot};

    #[tokio::test]
    async fn stop_preempts_pending_discovery_without_cancelling_it() {
        let (send, mut actions) = mpsc::unbounded_channel();
        let (updates, mut received) = mpsc::unbounded_channel();
        let (finish, pending) = oneshot::channel();
        let addr = BDAddr::default();
        let worker = during_discovery(pending, addr, &mut actions, &updates, || async {
            Ok::<_, String>(())
        });
        tokio::pin!(worker);
        // Poll once before sending Stop to exercise an already suspended operation.
        tokio::select! {
            biased;
            _ = &mut worker => panic!("completed before discovery finished"),
            _ = tokio::task::yield_now()=>{}
        }
        send.send(AppAction::StopDuringDiscovery(addr)).unwrap();
        tokio::select! {
            _ = &mut worker => panic!("stop cancelled discovery"),
            event = received.recv()=>assert!(matches!(event,Some(Update::DiscoveryStop(Ok(()))))),
            _ = tokio::time::sleep(Duration::from_secs(1))=>panic!("stop blocked on discovery"),
        }
        finish.send(42).unwrap();
        assert_eq!(worker.await.unwrap(), 42);
    }

    #[tokio::test]
    async fn prioritizes_stop_over_ready_result_and_reports_write_failure() {
        let (send, mut actions) = mpsc::unbounded_channel();
        let (updates, mut received) = mpsc::unbounded_channel();
        let active = BDAddr::default();
        send.send(AppAction::StopDuringDiscovery(active)).unwrap();
        during_discovery(async {}, active, &mut actions, &updates, || async {
            Err("write failed")
        })
        .await;
        assert!(
            matches!(received.try_recv(),Ok(Update::DiscoveryStop(Err(e))) if e=="write failed")
        );
    }

    #[tokio::test]
    async fn stale_stop_does_not_write_to_replacement_desk() {
        let other = BDAddr::from([1, 0, 0, 0, 0, 0]);
        let result = stop_if_active::<String>(BDAddr::default(), other, async {
            panic!("unexpected write to replacement desk");
        })
        .await;
        assert!(matches!(result, Update::DiscoveryStop(Err(_))));
    }
}
