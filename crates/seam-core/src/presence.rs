use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const USUAL_IDLE_TIME: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Presence {
    idle_ms: u64,
    is_active: bool,
}

impl Presence {
    pub fn new(idle: Duration, idle_time: Duration) -> Self {
        Self {
            idle_ms: u64::try_from(idle.as_millis()).unwrap_or(u64::MAX),
            is_active: idle < idle_time,
        }
    }

    pub fn idle(self) -> Duration {
        Duration::from_millis(self.idle_ms)
    }

    pub fn is_active(self) -> bool {
        self.is_active
    }
}
