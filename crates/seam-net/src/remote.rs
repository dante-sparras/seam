use std::{pin::Pin, time::Duration};

use seam_core::{
    Act, AgentName, ComputerId, ComputerName, Effect, Look, Permission, Permissions, Screenshot,
    Seen,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteRequest {
    Check { permission: Permission },
    Screenshot { monitor: Option<u32> },
    Look { agent: AgentName, look: Look },
    Act { agent: AgentName, act: Act },
}

impl RemoteRequest {
    pub fn needs(&self) -> Permission {
        match self {
            Self::Check { permission } => *permission,
            Self::Screenshot { .. } | Self::Look { .. } => Permission::See,
            Self::Act { .. } => Permission::Control,
        }
    }

    pub(crate) fn time_to_answer(&self) -> Duration {
        match self {
            Self::Check { .. } => Duration::from_secs(2),
            Self::Screenshot { .. } | Self::Look { .. } | Self::Act { .. } => {
                Duration::from_secs(15)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteReply {
    Allowed,
    Screenshot(Screenshot),
    Seen(Seen),
    Done(Effect),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteAnswer {
    pub reply: RemoteReply,
    pub payload: Vec<u8>,
}

impl From<RemoteReply> for RemoteAnswer {
    fn from(reply: RemoteReply) -> Self {
        Self {
            reply,
            payload: Vec::new(),
        }
    }
}

pub type Answering = Pin<Box<dyn Future<Output = Result<RemoteAnswer, String>> + Send>>;

pub trait ThisComputer: Send + Sync + 'static {
    fn permissions_of(&self, other: ComputerId) -> Permissions;
    fn take_screenshot(&self, monitor: Option<u32>) -> Answering;
    fn look(&self, from: ComputerName, agent: AgentName, look: Look) -> Answering;
    fn act(&self, from: ComputerName, agent: AgentName, act: Act) -> Answering;
}
