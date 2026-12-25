use std::{io, time::Duration};

use thiserror::Error;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::windows::named_pipe::NamedPipeClient,
    time::{sleep, timeout},
};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY};

use crate::{
    instance::Endpoint,
    message::{LONGEST_MESSAGE, Reply, Request},
    win32::{Account, connect, current_account, owner_of},
};

const TIME_TO_ANSWER: Duration = Duration::from_secs(3);
const BUSY_PAUSE: Duration = Duration::from_millis(20);

#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub reply: Reply,
    pub from: Account,
}

#[derive(Debug, Error)]
pub enum AskError {
    #[error("not running")]
    NotRunning,
    #[error("another account, {0}, has taken its place")]
    Impostor(Account),
    #[error("no answer within {} seconds", TIME_TO_ANSWER.as_secs())]
    TimedOut,
    #[error("an answer that is not understood: {0}")]
    Garbled(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub async fn ask(endpoint: &Endpoint, request: &Request) -> Result<Answer, AskError> {
    timeout(TIME_TO_ANSWER, exchange(endpoint, request))
        .await
        .map_err(|_| AskError::TimedOut)?
}

async fn exchange(endpoint: &Endpoint, request: &Request) -> Result<Answer, AskError> {
    let pipe = connect_when_free(endpoint).await?;
    let from = owner_of(&pipe)?;
    if !from.is_system() && from != current_account()? {
        return Err(AskError::Impostor(from));
    }

    let mut pipe = BufReader::new(pipe);
    let mut line = serde_json::to_vec(request)?;
    line.push(b'\n');
    pipe.write_all(&line).await?;
    line.clear();
    (&mut pipe)
        .take(LONGEST_MESSAGE)
        .read_until(b'\n', &mut line)
        .await?;
    let reply = serde_json::from_slice(&line)?;
    Ok(Answer { reply, from })
}

async fn connect_when_free(endpoint: &Endpoint) -> Result<NamedPipeClient, AskError> {
    loop {
        match connect(endpoint.path()) {
            Ok(pipe) => return Ok(pipe),
            Err(error) if is(&error, ERROR_FILE_NOT_FOUND.0) => return Err(AskError::NotRunning),
            Err(error) if is(&error, ERROR_PIPE_BUSY.0) => sleep(BUSY_PAUSE).await,
            Err(error) => return Err(error.into()),
        }
    }
}

fn is(error: &io::Error, code: u32) -> bool {
    error.raw_os_error() == Some(code as i32)
}
