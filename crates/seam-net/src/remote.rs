use std::{pin::Pin, time::Duration};

use seam_core::{
    Act, Agent, AgentName, ComputerId, ComputerName, Effect, LONGEST_SHORT_REQUEST, Look, Obstacle,
    Permission, Permissions, Presence, RealAct, Screenshot, Seen, Shared,
};
use serde::{Deserialize, Serialize};

use crate::share::ShareStream;

pub const LONGEST_WAIT_FOR_THE_PERSON: Duration = Duration::from_secs(60);
const TIME_FOR_A_LARGE_PICTURE: Duration = Duration::from_secs(30);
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
    ShowName,
    StopAgents,
    Clipboard(ClipboardRequest),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardRequest {
    Offered { number: u64 },
    Take { number: u64 },
    Copied,
    Arrived,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    pub text: Option<u32>,
    pub image: Option<u32>,
}

impl RemoteRequest {
    pub fn needs(&self) -> Option<Permission> {
        match self {
            Self::Agree(_)
            | Self::ShowName
            | Self::StopAgents
            | Self::Clipboard(ClipboardRequest::Take { .. }) => None,
            Self::Check { permission } => Some(*permission),
            Self::Share | Self::Clipboard(_) => Some(Permission::Share),
            Self::Presence | Self::Pointer | Self::Screenshot { .. } | Self::Look { .. } => {
                Some(Permission::See)
            }
            Self::Act { .. } | Self::UseRealInput { .. } => Some(Permission::Control),
        }
    }

    pub(crate) fn is_short(&self) -> bool {
        matches!(
            self,
            Self::Check { .. }
                | Self::Presence
                | Self::Pointer
                | Self::ShowName
                | Self::StopAgents
                | Self::Agree(_)
                | Self::Share
                | Self::Clipboard(_)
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
            Self::Check { .. }
            | Self::Presence
            | Self::Pointer
            | Self::ShowName
            | Self::StopAgents
            | Self::Agree(_)
            | Self::Share => LONGEST_SHORT_REQUEST - TIME_ON_THE_WAY,
            Self::Screenshot { .. } | Self::Look { .. } | Self::Act { .. } => {
                Duration::from_secs(15)
            }
            Self::Clipboard(_) => TIME_FOR_A_LARGE_PICTURE,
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
    Clipboard(Option<Clip>),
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
    fn show_name(&self);
    fn stop_agents(&self, for_computer: &ComputerName);
    fn be_shared_by(&self, stream: ShareStream) -> Pin<Box<dyn Future<Output = ()> + Send>>;
    fn share_clipboard(&self, with: ComputerId, request: ClipboardRequest) -> Answering;
    fn take_screenshot(&self, agent: Agent, monitor: Option<u32>) -> Answering;
    fn look(&self, agent: Agent, look: Look) -> Answering;
    fn act(&self, agent: Agent, act: Act) -> Answering;
    fn use_real_input(&self, agent: Agent, act: RealAct, wait: Duration) -> Answering;
}
