use std::time::Instant;

pub struct Notification {
    pub message: String,
    pub error: bool,
    pub created: Instant,
}
