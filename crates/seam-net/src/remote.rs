use seam_core::{ComputerName, Permission};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteRequest {
    Check { permission: Permission },
}

impl RemoteRequest {
    pub fn needs(&self) -> Permission {
        match self {
            Self::Check { permission } => *permission,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteReply {
    Allowed,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum RemoteError {
    #[error("the computer is not connected")]
    NotConnected,
    #[error("the computer does not allow this")]
    Refused { known_as: ComputerName },
    #[error("the computer did not answer")]
    NoAnswer,
}
