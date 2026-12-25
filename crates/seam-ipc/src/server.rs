use std::{io, sync::Arc, time::Duration};

use thiserror::Error;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    task::JoinSet,
    time::{sleep, timeout},
};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY};

use crate::{
    instance::Endpoint,
    message::{LONGEST_MESSAGE, Reply, Request},
    win32::{create_pipe, current_account},
};

const CALLERS_AT_ONCE: usize = 16;
const PAUSE_AFTER_FAILURE: Duration = Duration::from_millis(20);
const TIME_TO_TALK: Duration = Duration::from_secs(5);

#[derive(Debug, Error)]
pub enum BindError {
    #[error("this instance is already running")]
    AlreadyRunning,
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub struct Listener {
    pipes: Vec<NamedPipeServer>,
}

impl Listener {
    pub fn bind(endpoint: &Endpoint) -> Result<Self, BindError> {
        let owner = current_account()?;
        let mut options = ServerOptions::new();
        options.reject_remote_clients(true);

        options.first_pipe_instance(true);
        let first = create_pipe(endpoint.path(), &owner, &options).map_err(|error| {
            let taken = [ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY].map(|code| code.0 as i32);
            match error.raw_os_error() {
                Some(code) if taken.contains(&code) => BindError::AlreadyRunning,
                _ => BindError::Io(error),
            }
        })?;

        options.first_pipe_instance(false);
        let mut pipes = vec![first];
        while pipes.len() < CALLERS_AT_ONCE {
            pipes.push(create_pipe(endpoint.path(), &owner, &options)?);
        }
        Ok(Self { pipes })
    }

    pub async fn serve<H>(self, handler: H) -> io::Result<()>
    where
        H: Fn(Request) -> Reply + Send + Sync + 'static,
    {
        let handler = Arc::new(handler);
        let mut workers = JoinSet::new();
        for pipe in self.pipes {
            workers.spawn(answer_one_caller_after_another(pipe, Arc::clone(&handler)));
        }
        while let Some(ended) = workers.join_next().await {
            ended.map_err(io::Error::other)?;
        }
        Ok(())
    }
}

async fn answer_one_caller_after_another<H>(mut pipe: NamedPipeServer, handler: Arc<H>)
where
    H: Fn(Request) -> Reply,
{
    loop {
        if pipe.connect().await.is_ok() {
            let _ = timeout(TIME_TO_TALK, answer(&mut pipe, handler.as_ref())).await;
        } else {
            sleep(PAUSE_AFTER_FAILURE).await;
        }
        let _ = pipe.disconnect();
    }
}

async fn answer<H>(pipe: &mut NamedPipeServer, handler: &H) -> io::Result<()>
where
    H: Fn(Request) -> Reply,
{
    let mut pipe = BufReader::new(pipe);
    let mut line = Vec::new();
    (&mut pipe)
        .take(LONGEST_MESSAGE)
        .read_until(b'\n', &mut line)
        .await?;
    let request = serde_json::from_slice(&line)?;
    let mut reply = serde_json::to_vec(&handler(request))?;
    reply.push(b'\n');
    pipe.write_all(&reply).await?;
    pipe.flush().await?;
    let _ = pipe.read(&mut [0]).await;
    Ok(())
}
