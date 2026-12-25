use std::collections::HashMap;

use quinn::{Connection, VarInt};
use serde::{Deserialize, Serialize};

use crate::computer::ComputerId;

const REPLACED: VarInt = VarInt::from_u32(2);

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
        self.0
            .get(&id)
            .is_some_and(|link| link.connection.close_reason().is_none())
    }

    pub fn add_unless_duplicate(&mut self, id: ComputerId, link: Link) -> bool {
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
            unwanted.connection.close(REPLACED, b"another link is used");
        }
        !is_duplicate
    }
}
