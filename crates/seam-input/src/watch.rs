use std::{
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use seam_core::Presence;

use crate::{
    ledger::{Ledger, Source},
    raw_input::{Listener, last_input_in_this_session, listen, now},
};

#[derive(Clone)]
pub struct PersonWatch(Arc<Mutex<Ledger>>);

pub struct AgentActing(PersonWatch);

impl PersonWatch {
    pub fn start() -> io::Result<Self> {
        let ledger = Ledger::starting_at(last_input_in_this_session());
        let watch = Self(Arc::new(Mutex::new(ledger)));
        listen(watch.clone())?;
        Ok(watch)
    }

    pub fn presence(&self) -> Presence {
        Presence::idle_for(self.ledger().idle(now()))
    }

    pub fn an_agent_acts(&self) -> AgentActing {
        self.ledger().act_starts();
        AgentActing(self.clone())
    }

    fn ledger(&self) -> MutexGuard<'_, Ledger> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Listener for PersonWatch {
    fn hear(&self, source: Source) {
        self.ledger().hear(source, now());
    }

    fn check(&self) {
        self.ledger()
            .windows_counted(last_input_in_this_session(), now());
    }
}

impl Drop for AgentActing {
    fn drop(&mut self) {
        self.0.ledger().act_ends(now());
    }
}
