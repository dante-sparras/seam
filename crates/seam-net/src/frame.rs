use std::{io, time::Duration};

use serde::{Serialize, de::DeserializeOwned};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    time::timeout,
};

pub const LONGEST_FROM_A_STRANGER: u32 = 16 * 1024;
pub const LONGEST_FROM_A_PAIRED_COMPUTER: u32 = 1024 * 1024;
const LARGEST_PAYLOAD: u32 = 128 * 1024 * 1024;
const CHUNK: usize = 64 * 1024;
const LONGEST_SILENCE: Duration = Duration::from_secs(5);

pub async fn send(
    stream: &mut (impl AsyncWrite + Unpin),
    message: &impl Serialize,
) -> io::Result<()> {
    let body = serde_json::to_vec(message)?;
    let length = u32::try_from(body.len()).map_err(io::Error::other)?;
    stream.write_all(&length.to_be_bytes()).await?;
    stream.write_all(&body).await
}

pub async fn receive<M: DeserializeOwned>(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<M> {
    receive_up_to(LONGEST_FROM_A_STRANGER, stream).await
}

pub async fn receive_up_to<M: DeserializeOwned>(
    longest: u32,
    stream: &mut (impl AsyncRead + Unpin),
) -> io::Result<M> {
    let length = stream.read_u32().await?;
    if length > longest {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the message is too long",
        ));
    }
    let mut body = vec![0; length as usize];
    stream.read_exact(&mut body).await?;
    Ok(serde_json::from_slice(&body)?)
}

pub fn is_short_enough(message: &impl Serialize) -> bool {
    const ROOM_FOR_ITS_ENVELOPE: usize = 1024;
    let longest = LONGEST_FROM_A_PAIRED_COMPUTER as usize - ROOM_FOR_ITS_ENVELOPE;
    serde_json::to_vec(message).is_ok_and(|body| body.len() <= longest)
}

pub fn fits(payload: &[u8]) -> bool {
    payload.len() <= LARGEST_PAYLOAD as usize
}

pub async fn send_payload(
    stream: &mut (impl AsyncWrite + Unpin),
    payload: &[u8],
) -> io::Result<()> {
    let length = u32::try_from(payload.len()).map_err(io::Error::other)?;
    stream.write_all(&length.to_be_bytes()).await?;
    stream.write_all(payload).await
}

pub async fn receive_payload(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
    let length = stream.read_u32().await?;
    if length > LARGEST_PAYLOAD {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the payload is too large",
        ));
    }
    let mut payload = Vec::new();
    let mut chunk = vec![0; CHUNK];
    while payload.len() < length as usize {
        let wanted = CHUNK.min(length as usize - payload.len());
        let arrived = timeout(LONGEST_SILENCE, stream.read(&mut chunk[..wanted])).await??;
        if arrived == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        payload.extend_from_slice(&chunk[..arrived]);
    }
    Ok(payload)
}
