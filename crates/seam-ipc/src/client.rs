use std::{io, time::Duration};

use thiserror::Error;
use tokio::{
    io::BufReader,
    net::windows::named_pipe::NamedPipeClient,
    time::{sleep, timeout},
};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY};

use crate::{
    instance::Endpoint,
    message::{Program, receive, send},
    win32::{Account, connect, current_account, owner_of},
};

const TIME_TO_ANSWER: Duration = Duration::from_secs(3);
const BUSY_PAUSE: Duration = Duration::from_millis(20);

#[derive(Debug, PartialEq, Eq)]
pub struct Answer<R> {
    pub reply: R,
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
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub async fn ask<P: Program>(
    endpoint: &Endpoint<P>,
    request: &P::Request,
) -> Result<Answer<P::Reply>, AskError> {
    timeout(TIME_TO_ANSWER, exchange(endpoint, request))
        .await
        .map_err(|_| AskError::TimedOut)?
}

async fn exchange<P: Program>(
    endpoint: &Endpoint<P>,
    request: &P::Request,
) -> Result<Answer<P::Reply>, AskError> {
    let pipe = connect_when_free(endpoint).await?;
    let from = owner_of(&pipe)?;
    if !from.is_system() && from != current_account()? {
        return Err(AskError::Impostor(from));
    }

    let mut pipe = BufReader::new(pipe);
    send(&mut pipe, request).await?;
    let reply = receive(&mut pipe).await?;
    Ok(Answer { reply, from })
}

async fn connect_when_free<P: Program>(
    endpoint: &Endpoint<P>,
) -> Result<NamedPipeClient, AskError> {
    loop {
        let mut busy = false;
        for path in endpoint.paths_to_try() {
            match connect(path) {
                Ok(pipe) => return Ok(pipe),
                Err(error) if has_code(&error, ERROR_FILE_NOT_FOUND.0) => {}
                Err(error) if has_code(&error, ERROR_PIPE_BUSY.0) => {
                    busy = true;
                    break;
                }
                Err(error) => return Err(error.into()),
            }
        }
        if !busy {
            return Err(AskError::NotRunning);
        }
        sleep(BUSY_PAUSE).await;
    }
}

fn has_code(error: &io::Error, code: u32) -> bool {
    error.raw_os_error() == Some(code as i32)
}
