use std::io;

use seam_core::Instance;
use serde::{Serialize, de::DeserializeOwned};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::windows::named_pipe::{NamedPipeClient, NamedPipeServer, ServerOptions},
};

use crate::win32::{Account, connect, create_pipe_for, owner_of};

const LONGEST: u32 = 1024 * 1024;

pub fn hands_path(instance: &Instance, session: u32) -> String {
    format!(r"\\.\pipe\ProtectedPrefix\Administrators\seam.{instance}.hands.{session}")
}

pub struct HandsListener {
    path: String,
    person: Account,
    next: NamedPipeServer,
}

impl HandsListener {
    pub fn bind(path: &str, person: &Account) -> io::Result<Self> {
        Ok(Self {
            path: path.to_owned(),
            person: person.clone(),
            next: pipe(path, person, true)?,
        })
    }

    pub async fn next(&mut self) -> io::Result<NamedPipeServer> {
        self.next.connect().await?;
        let after = pipe(&self.path, &self.person, false)?;
        Ok(std::mem::replace(&mut self.next, after))
    }
}

fn pipe(path: &str, person: &Account, is_first: bool) -> io::Result<NamedPipeServer> {
    let mut options = ServerOptions::new();
    options
        .reject_remote_clients(true)
        .first_pipe_instance(is_first);
    create_pipe_for(path, person, &options)
}

pub fn borrow_hands(path: &str) -> io::Result<NamedPipeClient> {
    let pipe = connect(path)?;
    if !owner_of(&pipe)?.is_system() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(pipe)
}

pub async fn write_message(
    to: &mut (impl AsyncWrite + Unpin),
    message: &impl Serialize,
) -> io::Result<()> {
    let body = serde_json::to_vec(message)?;
    let length = u32::try_from(body.len()).map_err(io::Error::other)?;
    let mut whole = length.to_be_bytes().to_vec();
    whole.extend(body);
    to.write_all(&whole).await
}

pub async fn read_message<M: DeserializeOwned>(
    from: &mut (impl AsyncRead + Unpin),
) -> io::Result<M> {
    let length = from.read_u32().await?;
    if length > LONGEST {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; length as usize];
    from.read_exact(&mut body).await?;
    Ok(serde_json::from_slice(&body)?)
}
