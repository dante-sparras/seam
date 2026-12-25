use serde::{Deserialize, Serialize};

use crate::{ComputerName, Permission};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Obstacle {
    NotConnected,
    Refused {
        permission: Permission,
        known_as: ComputerName,
    },
    NoAnswer,
    Failed {
        reason: String,
    },
}
