use std::{pin::Pin, time::Duration};

use seam_core::{
    Act, Agent, AgentName, ComputerId, Effect, LONGEST_SHORT_REQUEST, Look, Obstacle, Permission,
    Permissions, Presence, RealAct, Screenshot, Seen, Shared,
};
use serde::{Deserialize, Serialize};

use crate::share::ShareStream;

pub const LONGEST_WAIT_FOR_THE_PERSON: Duration = Duration::from_secs(60);
const TIME_FOR_THE_LONGEST_TEXT: Duration = Duration::from_secs(85);
pub(crate) const TIME_ON_THE_WAY: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteRequest {
    Check {
        permission: Permission,
    },
    Presence,
    Agree(Box<Shared>),
    Share,
    Pointer,
    Screenshot {
        agent: AgentName,
        monitor: Option<u32>,
    },
    Look {
        agent: AgentName,
        look: Look,
    },
    Act {
        agent: AgentName,
        act: Act,
    },
    UseRealInput {
        agent: AgentName,
        act: RealAct,
        wait_seconds: u8,
    },
}

impl RemoteRequest {
    pub fn needs(&self) -> Option<Permission> {
        match self {
            Self::Agree(_) => None,
            Self::Check { permission } => Some(*permission),
            Self::Share => Some(Permission::Share),
            Self::Presence | Self::Pointer | Self::Screenshot { .. } | Self::Look { .. } => {
                Some(Permission::See)
            }
            Self::Act { .. } | Self::UseRealInput { .. } => Some(Permission::Control),
        }
    }

    pub(crate) fn is_short(&self) -> bool {
        matches!(
            self,
            Self::Check { .. } | Self::Presence | Self::Pointer | Self::Agree(_) | Self::Share
        )
    }

    pub(crate) fn ends_with_its_asker(&self) -> bool {
        matches!(self, Self::Act { .. } | Self::UseRealInput { .. })
    }

    pub(crate) fn may_wait_for_the_person(&self) -> bool {
        matches!(self, Self::UseRealInput { .. })
    }

    pub(crate) fn time_to_answer(&self) -> Duration {
        match self {
            Self::Check { .. } | Self::Presence | Self::Pointer | Self::Agree(_) | Self::Share => {
                LONGEST_SHORT_REQUEST - TIME_ON_THE_WAY
            }
            Self::Screenshot { .. } | Self::Look { .. } | Self::Act { .. } => {
                Duration::from_secs(15)
            }
            Self::UseRealInput { wait_seconds, .. } => {
                LONGEST_WAIT_FOR_THE_PERSON.min(Duration::from_secs((*wait_seconds).into()))
                    + TIME_FOR_THE_LONGEST_TEXT
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteReply {
    Allowed,
    Presence(Presence),
    Agreed(Box<Shared>),
    Pointer(Option<ComputerId>),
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

pub type Answering = Pin<Box<dyn Future<Output = Result<RemoteAnswer, Obstacle>> + Send>>;

pub trait ThisComputer: Send + Sync + 'static {
    fn permissions_of(&self, other: ComputerId) -> Permissions;
    fn presence(&self) -> Presence;
    fn agree_with(&self, theirs: Shared) -> Shared;
    fn pointer_is_on(&self) -> Option<ComputerId>;
    fn be_shared_by(
        &self,
        main: ComputerId,
        stream: ShareStream,
    ) -> Pin<Box<dyn Future<Output = ()> + Send>>;
    fn take_screenshot(&self, agent: Agent, monitor: Option<u32>) -> Answering;
    fn look(&self, agent: Agent, look: Look) -> Answering;
    fn act(&self, agent: Agent, act: Act) -> Answering;
    fn use_real_input(&self, agent: Agent, act: RealAct, wait: Duration) -> Answering;
}
