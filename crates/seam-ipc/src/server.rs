use std::{io, marker::PhantomData, sync::Arc, time::Duration};

use thiserror::Error;
use tokio::{
    io::{AsyncReadExt, BufReader},
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    task::JoinSet,
    time::{sleep, timeout},
};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY};

use crate::{
    endpoint::Endpoint,
    message::{Answered, Program, receive, send_answered},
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

pub struct Listener<P: Program> {
    pipes: Vec<NamedPipeServer>,
    program: PhantomData<P>,
}

impl<P: Program + 'static> Listener<P> {
    pub fn bind(endpoint: &Endpoint<P>) -> Result<Self, BindError> {
        let owner = current_account()?;
        let path = endpoint.path_to_listen_on(&owner);
        let mut options = ServerOptions::new();
        options.reject_remote_clients(true);

        options.first_pipe_instance(true);
        let first = create_pipe(path, &owner, &options).map_err(|error| {
            let taken = [ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY].map(|code| code.0 as i32);
            match error.raw_os_error() {
                Some(code) if taken.contains(&code) => BindError::AlreadyRunning,
                _ => BindError::Io(error),
            }
        })?;

        options.first_pipe_instance(false);
        let mut pipes = vec![first];
        while pipes.len() < CALLERS_AT_ONCE {
            pipes.push(create_pipe(path, &owner, &options)?);
        }
        Ok(Self {
            pipes,
            program: PhantomData,
        })
    }

    pub async fn serve<H, F>(self, handler: H) -> io::Result<()>
    where
        H: Fn(P::Request) -> F + Send + Sync + 'static,
        F: Future<Output = Answered<P::Reply>> + Send + 'static,
    {
        let handler = Arc::new(handler);
        let mut workers = JoinSet::new();
        for pipe in self.pipes {
            workers.spawn(answer_one_caller_after_another::<P, H, F>(
                pipe,
                Arc::clone(&handler),
            ));
        }
        while let Some(ended) = workers.join_next().await {
            ended.map_err(io::Error::other)?;
        }
        Ok(())
    }
}

async fn answer_one_caller_after_another<P, H, F>(mut pipe: NamedPipeServer, handler: Arc<H>)
where
    P: Program,
    H: Fn(P::Request) -> F,
    F: Future<Output = Answered<P::Reply>>,
{
    loop {
        if pipe.connect().await.is_ok() {
            let _ = answer::<P, H, F>(&mut pipe, handler.as_ref()).await;
        } else {
            sleep(PAUSE_AFTER_FAILURE).await;
        }
        let _ = pipe.disconnect();
    }
}

async fn answer<P, H, F>(pipe: &mut NamedPipeServer, handler: &H) -> io::Result<()>
where
    P: Program,
    H: Fn(P::Request) -> F,
    F: Future<Output = Answered<P::Reply>>,
{
    let mut pipe = BufReader::new(pipe);
    let request = timeout(TIME_TO_TALK, receive(&mut pipe)).await??;
    let answered = tokio::select! {
        answered = handler(request) => answered,
        _ = pipe.read_u8() => return Err(io::ErrorKind::BrokenPipe.into()),
    };
    timeout(TIME_TO_TALK, async {
        send_answered(&mut pipe, &answered).await?;
        let _ = pipe.read(&mut [0]).await;
        Ok(())
    })
    .await?
}
