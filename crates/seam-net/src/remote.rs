use std::{pin::Pin, time::Duration};

use seam_core::{
    Act, Agent, AgentName, ComputerId, Effect, LONGEST_SHORT_REQUEST, Look, Permission,
    Permissions, Presence, Screenshot, Seen,
};
use serde::{Deserialize, Serialize};

pub(crate) const TIME_ON_THE_WAY: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteRequest {
    Check { permission: Permission },
    Presence,
    Screenshot { monitor: Option<u32> },
    Look { agent: AgentName, look: Look },
    Act { agent: AgentName, act: Act },
}

impl RemoteRequest {
    pub fn needs(&self) -> Permission {
        match self {
            Self::Check { permission } => *permission,
            Self::Presence | Self::Screenshot { .. } | Self::Look { .. } => Permission::See,
            Self::Act { .. } => Permission::Control,
        }
    }

    pub(crate) fn is_short(&self) -> bool {
        matches!(self, Self::Check { .. } | Self::Presence)
    }

    pub(crate) fn time_to_answer(&self) -> Duration {
        match self {
            Self::Check { .. } | Self::Presence => LONGEST_SHORT_REQUEST - TIME_ON_THE_WAY,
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
    Presence(Presence),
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
    fn presence(&self) -> Presence;
    fn take_screenshot(&self, monitor: Option<u32>) -> Answering;
    fn look(&self, agent: Agent, look: Look) -> Answering;
    fn act(&self, agent: Agent, act: Act) -> Answering;
}
