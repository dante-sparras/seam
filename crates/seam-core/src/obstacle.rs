use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{ComputerName, Permission};

pub const LONGEST_REQUEST: Duration = Duration::from_secs(150);
pub const LONGEST_SHORT_REQUEST: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Obstacle {
    NotConnected,
    Refused {
        permission: Permission,
        known_as: ComputerName,
    },
    NoAnswer,
    PersonActive,
    PersonTookOver,
    StoppedByThePerson,
    Failed {
        reason: String,
    },
}

impl Obstacle {
    pub fn failed(reason: impl ToString) -> Self {
        Self::Failed {
            reason: reason.to_string(),
        }
    }

    pub fn made_safe_to_show(self) -> Self {
        match self {
            Self::Failed { reason } => Self::Failed {
                reason: reason.replace(char::is_control, " "),
            },
            other => other,
        }
    }
}
