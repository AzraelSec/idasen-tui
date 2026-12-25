use btleplug::platform::Peripheral;

pub enum AppAction {
    Scan,
    Connect(Peripheral),
    Move(MovingDirection),
}

pub enum MovingDirection {
    Up,
    Down,
    Stop,
    ToHeight(u16),
}
