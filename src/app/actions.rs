use btleplug::platform::Peripheral;

pub enum AppAction {
    Scan,
    StopDuringDiscovery(btleplug::api::BDAddr),
    Connect(Peripheral),
    Move(MovingDirection),
}

pub enum MovingDirection {
    Up,
    Down,
    Stop,
    ToHeight(u16),
}
