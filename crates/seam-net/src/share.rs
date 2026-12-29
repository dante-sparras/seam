use std::io;

use quinn::{RecvStream, SendStream};
use serde::{Serialize, de::DeserializeOwned};

use crate::frame;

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
    pub async fn send(&mut self, message: &impl Serialize) -> io::Result<()> {
        frame::send(&mut self.0, message).await
    }
}

impl ShareReceiver {
    pub async fn receive<M: DeserializeOwned>(&mut self) -> io::Result<M> {
        frame::receive(&mut self.0).await
    }
}
