use std::io;

use quinn::{RecvStream, SendStream};
use tokio::io::AsyncReadExt;

const LONGEST: u32 = 64 * 1024;

pub struct ShareStream {
    send: ShareSender,
    receive: ShareReceiver,
}

pub struct ShareSender(SendStream);

pub struct ShareReceiver(RecvStream);

impl ShareStream {
    pub(crate) fn new(send: SendStream, receive: RecvStream) -> Self {
        Self {
            send: ShareSender(send),
            receive: ShareReceiver(receive),
        }
    }

    pub fn halves(&mut self) -> (&mut ShareSender, &mut ShareReceiver) {
        (&mut self.send, &mut self.receive)
    }
}

impl ShareSender {
    pub async fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let length = u32::try_from(bytes.len()).map_err(io::Error::other)?;
        let whole = [&length.to_be_bytes(), bytes].concat();
        self.0.write_all(&whole).await.map_err(io::Error::other)
    }
}

impl ShareReceiver {
    pub async fn receive(&mut self) -> io::Result<Vec<u8>> {
        let length = self.0.read_u32().await?;
        if length > LONGEST {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = vec![0; length as usize];
        self.0
            .read_exact(&mut bytes)
            .await
            .map_err(io::Error::other)?;
        Ok(bytes)
    }
}
