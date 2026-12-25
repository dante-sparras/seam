use std::io;

use seam_core::{ComputerId, ComputerName, Permission, Permissions};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const LONGEST_MESSAGE: u64 = 64 * 1024;

pub trait Program {
    type Request: Serialize + DeserializeOwned + Send + Sync;
    type Reply: Serialize + DeserializeOwned + Send + Sync;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum App {}

impl Program for App {
    type Request = AppRequest;
    type Reply = AppReply;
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
    Computers,
    WaitToPair,
    PairWith {
        computer: String,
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppReply {
    Status(Status),
    ThisComputer { name: ComputerName, id: ComputerId },
    Computers(Vec<Computer>),
    Pairing(Pairing),
    Check(Check),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceRequest {
    Status,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceReply {
    Status(Status),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Computer {
    pub id: ComputerId,
    pub name: ComputerName,
    pub connected: bool,
    pub may: Permissions,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    Allowed,
    Refused { known_as: ComputerName },
    NotConnected,
    NoAnswer,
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
