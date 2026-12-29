use std::collections::HashMap;

use quinn::{Connection, VarInt};
use seam_core::{ComputerId, LONGEST_REQUEST};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;

const WINDOW_FOR_A_PAIRED_COMPUTER: VarInt = VarInt::from_u32(16 * 1024 * 1024);
const REPLACED: VarInt = VarInt::from_u32(2);
const UNPAIRED: VarInt = VarInt::from_u32(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run(pub u64);

pub struct Link {
    pub connection: Connection,
    pub dialled_by: ComputerId,
    pub run_of_the_other: Run,
}

#[derive(Default)]
pub struct Links {
    current: HashMap<ComputerId, Link>,
    finishing: HashMap<ComputerId, Connection>,
}

impl Links {
    pub fn is_up(&self, id: ComputerId) -> bool {
        self.connection_to(id).is_some()
    }

    pub fn connection_to(&self, id: ComputerId) -> Option<Connection> {
        let connection = &self.current.get(&id)?.connection;
        connection
            .close_reason()
            .is_none()
            .then(|| connection.clone())
    }

    pub fn add_unless_duplicate(&mut self, id: ComputerId, link: Link) -> bool {
        link.connection
            .set_receive_window(WINDOW_FOR_A_PAIRED_COMPUTER);
        let is_duplicate = self.is_up(id)
            && self.current.get(&id).is_some_and(|existing| {
                existing.run_of_the_other == link.run_of_the_other
                    && existing.dialled_by < link.dialled_by
            });
        let unwanted = if is_duplicate {
            Some(link)
        } else {
            self.current.insert(id, link)
        };
        if let Some(Link { connection, .. }) = unwanted {
            tokio::spawn(close_after_the_longest_request(connection.clone()));
            if let Some(older) = self.finishing.insert(id, connection) {
                older.close(REPLACED, b"another link is used");
            }
        }
        !is_duplicate
    }

    pub fn cut(&mut self, id: ComputerId) {
        let current = self.current.remove(&id).map(|link| link.connection);
        for connection in current.into_iter().chain(self.finishing.remove(&id)) {
            close_as_unpaired(&connection);
        }
    }
}

pub fn close_as_unpaired(connection: &Connection) {
    connection.close(UNPAIRED, b"not paired any more");
}

async fn close_after_the_longest_request(connection: Connection) {
    if timeout(LONGEST_REQUEST, connection.closed()).await.is_err() {
        connection.close(REPLACED, b"another link is used");
    }
}
