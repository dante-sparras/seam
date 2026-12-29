use std::{io, time::Duration};

use seam_core::{
    Act, Agent, AgentName, ComputerId, ComputerName, CrossingSettings, Destination, Effect,
    KeyCombination, LONGEST_REQUEST, LONGEST_SHORT_REQUEST, Layout, Look, Obstacle, Permission,
    Permissions, Presence, RealAct, Screenshot, Seen, Side,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const LONGEST_MESSAGE: u64 = 2 * 1024 * 1024;

pub trait Program {
    type Request: Serialize + DeserializeOwned + Send + Sync;
    type Reply: Serialize + DeserializeOwned + Send + Sync;

    fn time_to_answer(_: &Self::Request) -> Duration {
        Duration::from_secs(3)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum App {}

impl Program for App {
    type Request = AppRequest;
    type Reply = AppReply;

    fn time_to_answer(request: &AppRequest) -> Duration {
        match request {
            AppRequest::Screenshot { .. }
            | AppRequest::Look { .. }
            | AppRequest::Act { .. }
            | AppRequest::UseRealInput { .. } => LONGEST_REQUEST,
            AppRequest::Check { .. }
            | AppRequest::Whereabouts
            | AppRequest::ShowName { .. }
            | AppRequest::StopAgents { .. } => LONGEST_SHORT_REQUEST + Duration::from_secs(2),
            _ => Duration::from_secs(3),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Service {}

impl Program for Service {
    type Request = ServiceRequest;
    type Reply = ServiceReply;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppRequest {
    Status,
    ThisComputer,
    Whereabouts,
    Computers,
    WaitToPair,
    PairWith {
        computer: String,
    },
    Layout,
    ChangeLayout(LayoutChange),
    ShowName {
        computer: ComputerId,
    },
    Sharing,
    TurnSharing {
        is_on: bool,
    },
    ChangeCrossing(CrossingChange),
    ChangeConfig(ConfigChange),
    Agents,
    StopAgents {
        everywhere: bool,
    },
    LetAgentsBack,
    Unpair {
        computer: ComputerId,
    },
    Pairing,
    AnswerPairing {
        code: String,
        codes_match: bool,
    },
    Check {
        computer: ComputerId,
        permission: Permission,
    },
    Screenshot {
        computer: ComputerId,
        agent: AgentName,
        monitor: Option<u32>,
    },
    Look {
        computer: ComputerId,
        agent: AgentName,
        look: Look,
    },
    Act {
        computer: ComputerId,
        agent: AgentName,
        act: Act,
    },
    UseRealInput {
        computer: ComputerId,
        agent: AgentName,
        act: RealAct,
        wait_seconds: u8,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppReply {
    Status(Status),
    ThisComputer(ThisComputer),
    Computers(Vec<Computer>),
    Whereabouts(Whereabouts),
    Pairing(Pairing),
    Unpaired(Result<bool, String>),
    Layout(Layout),
    LayoutChanged(Result<Layout, String>),
    NameShown(Result<(), Obstacle>),
    ConfigChanged(Result<(), String>),
    Agents(AgentsHere),
    AgentsStopped { not_on: Vec<ComputerName> },
    Sharing(Sharing),
    SharingTurned(Result<Sharing, String>),
    Check(Result<(), Obstacle>),
    Screenshot(Result<Screenshot, Obstacle>),
    Look(Result<Seen, Obstacle>),
    Act(Result<Effect, Obstacle>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sharing {
    pub is_on: bool,
    pub is_locked: bool,
    pub crossing: CrossingSettings,
    pub reaches_administrator_programs: bool,
    pub main: Option<ComputerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigChange {
    StopHotkey(KeyCombination),
    IdleSeconds(u64),
    StartAtSignIn(bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentsHere {
    pub are_stopped: bool,
    pub at_work: Vec<Agent>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossingChange {
    Delay {
        milliseconds: u16,
    },
    DoubleTap(bool),
    LockKey(Option<KeyCombination>),
    Hotkey {
        keys: KeyCombination,
        to: Option<Destination>,
    },
    Clipboard(bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutChange {
    ChooseMain {
        computer: ComputerId,
    },
    LeaveOut {
        computer: ComputerId,
        is_left_out: bool,
    },
    MoveTo {
        computer: ComputerId,
        left: i32,
        top: i32,
    },
    MoveBeside {
        computer: ComputerId,
        side: Side,
        other: ComputerId,
    },
    TakeOut {
        computer: ComputerId,
    },
    PutBack {
        before: Layout,
        also_the_main_computer: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceRequest {
    Status,
    LendHands { session: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceReply {
    Status(Status),
    Hands(Result<String, String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Computer {
    pub id: ComputerId,
    pub name: ComputerName,
    pub connected: bool,
    pub may: Permissions,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThisComputer {
    pub name: ComputerName,
    pub id: ComputerId,
    pub agents_are_stopped: bool,
    pub starts_at_sign_in: bool,
    pub idle_seconds: u64,
    pub stop_hotkey: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_hotkey_problem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Whereabouts {
    pub here: Presence,
    pub elsewhere: Vec<(ComputerId, Result<Presence, Obstacle>)>,
    pub shared_pointer_is_on: Option<ComputerId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Pairing {
    Idle,
    Waiting { as_name: String },
    Connecting,
    Compare { computer: String, code: String },
    Paired { computer: String },
    Failed { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub version: String,
    pub pid: u32,
}

impl Status {
    pub fn of_this_process(version: &str) -> Self {
        Self {
            version: version.to_owned(),
            pid: std::process::id(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Answered<R> {
    pub reply: R,
    pub payload: Vec<u8>,
}

impl<R> From<R> for Answered<R> {
    fn from(reply: R) -> Self {
        Self {
            reply,
            payload: Vec::new(),
        }
    }
}

pub(crate) async fn send(
    pipe: &mut (impl AsyncWrite + Unpin),
    message: &impl Serialize,
) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    pipe.write_all(&line).await?;
    pipe.flush().await
}

pub(crate) async fn receive<M: DeserializeOwned>(
    pipe: &mut (impl AsyncBufRead + Unpin),
) -> io::Result<M> {
    let mut line = Vec::new();
    pipe.take(LONGEST_MESSAGE)
        .read_until(b'\n', &mut line)
        .await?;
    Ok(serde_json::from_slice(&line)?)
}

pub(crate) async fn send_answered<R: Serialize>(
    pipe: &mut (impl AsyncWrite + Unpin),
    answered: &Answered<R>,
) -> io::Result<()> {
    send(pipe, &answered.reply).await?;
    pipe.write_u64(answered.payload.len() as u64).await?;
    pipe.write_all(&answered.payload).await?;
    pipe.flush().await
}

pub(crate) async fn receive_answered<R: DeserializeOwned>(
    pipe: &mut (impl AsyncBufRead + Unpin),
) -> io::Result<Answered<R>> {
    let reply = receive(pipe).await?;
    let length = pipe.read_u64().await?;
    let mut payload = Vec::new();
    pipe.take(length).read_to_end(&mut payload).await?;
    if payload.len() as u64 != length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(Answered { reply, payload })
}
