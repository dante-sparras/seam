use std::time::Duration;

use serde::{Deserialize, Serialize};

const IDLE_TIME: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Presence {
    idle_ms: u64,
}

impl Presence {
    pub fn idle_for(idle: Duration) -> Self {
        Self {
            idle_ms: u64::try_from(idle.as_millis()).unwrap_or(u64::MAX),
        }
    }

    pub fn idle(self) -> Duration {
        Duration::from_millis(self.idle_ms)
    }

    pub fn is_active(self) -> bool {
        self.idle() < IDLE_TIME
    }
}
