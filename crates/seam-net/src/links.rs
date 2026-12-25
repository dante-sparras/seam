use std::collections::HashMap;

use quinn::{Connection, VarInt};

use crate::computer::ComputerId;

const REPLACED: VarInt = VarInt::from_u32(2);

pub struct Link {
    pub connection: Connection,
    pub dialled_by: ComputerId,
}

#[derive(Default)]
pub struct Links(HashMap<ComputerId, Link>);

impl Links {
    pub fn is_up(&self, id: ComputerId) -> bool {
        self.0
            .get(&id)
            .is_some_and(|link| link.connection.close_reason().is_none())
    }

    pub fn add(&mut self, id: ComputerId, link: Link) -> bool {
        let keep_existing = self.is_up(id)
            && self
                .0
                .get(&id)
                .is_some_and(|existing| existing.dialled_by < link.dialled_by);
        let unwanted = if keep_existing {
            Some(link)
        } else {
            self.0.insert(id, link)
        };
        if let Some(unwanted) = unwanted {
            unwanted.connection.close(REPLACED, b"another link is used");
        }
        !keep_existing
    }
}
