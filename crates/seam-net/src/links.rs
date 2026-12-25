use std::{collections::HashMap, time::Duration};

use quinn::{Connection, VarInt};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;

use seam_core::ComputerId;

const WINDOW_FOR_A_PAIRED_COMPUTER: VarInt = VarInt::from_u32(16 * 1024 * 1024);
const LONGEST_REQUEST: Duration = Duration::from_secs(30);
const REPLACED: VarInt = VarInt::from_u32(2);

async fn close_once_unused(connection: Connection) {
    if timeout(LONGEST_REQUEST, connection.closed()).await.is_err() {
        connection.close(REPLACED, b"another link is used");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run(pub u64);

pub struct Link {
    pub connection: Connection,
    pub dialled_by: ComputerId,
    pub run_of_the_other: Run,
}

#[derive(Default)]
pub struct Links(HashMap<ComputerId, Link>);

impl Links {
    pub fn is_up(&self, id: ComputerId) -> bool {
        self.connection_to(id).is_some()
    }

    pub fn connection_to(&self, id: ComputerId) -> Option<Connection> {
        let connection = &self.0.get(&id)?.connection;
        connection
            .close_reason()
            .is_none()
            .then(|| connection.clone())
    }

    pub fn add_unless_duplicate(&mut self, id: ComputerId, link: Link) -> bool {
        link.connection
            .set_receive_window(WINDOW_FOR_A_PAIRED_COMPUTER);
        let is_duplicate = self.is_up(id)
            && self.0.get(&id).is_some_and(|existing| {
                existing.run_of_the_other == link.run_of_the_other
                    && existing.dialled_by < link.dialled_by
            });
        let unwanted = if is_duplicate {
            Some(link)
        } else {
            self.0.insert(id, link)
        };
        if let Some(unwanted) = unwanted {
            tokio::spawn(close_once_unused(unwanted.connection));
        }
        !is_duplicate
    }
}
