use std::{io, time::Duration};

use seam_core::ComputerName;
use thiserror::Error;
use tokio::{sync::oneshot, time::Instant};

use crate::pairing::PairingCode;

pub const TIME_TO_PAIR: Duration = Duration::from_secs(120);
const TIME_WITHOUT_A_LOOK: Duration = Duration::from_secs(5);
const MOST_BROKEN_CALLS: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingState {
    Idle,
    Waiting {
        as_name: ComputerName,
    },
    Connecting,
    Compare {
        computer: ComputerName,
        code: PairingCode,
    },
    Paired {
        computer: ComputerName,
    },
    Failed {
        reason: String,
    },
}

#[derive(Debug, Error)]
pub enum PairingError {
    #[error("no computer named {0} answered on the local network, and it is not a known address")]
    NotFound(String),
    #[error("more than one computer is named {0}. Use its address instead")]
    Ambiguous(String),
    #[error("the other computer did not answer")]
    NoAnswer,
    #[error("the other computer is not waiting to pair, or stopped")]
    Stopped,
    #[error("that is this computer")]
    Itself,
    #[error("you said the codes differ")]
    RefusedHere,
    #[error("the other computer said the codes differ")]
    RefusedThere,
    #[error("nobody answered within {} seconds", TIME_TO_PAIR.as_secs())]
    TooLate,
    #[error("nobody was looking at it any more")]
    Unwatched,
    #[error("{MOST_BROKEN_CALLS} calls broke off before a code could be shown")]
    KeptBreakingOff,
    #[error("it was unpaired in the meantime")]
    Unpaired,
    #[error("the pairing could not be saved: {0}")]
    NotSaved(io::Error),
}

pub struct Attempt {
    number: u64,
    state: PairingState,
    answer: Option<oneshot::Sender<bool>>,
    last_look: Instant,
    broken_calls: u8,
}

impl Attempt {
    pub fn none() -> Self {
        Self {
            number: 0,
            state: PairingState::Idle,
            answer: None,
            last_look: Instant::now(),
            broken_calls: 0,
        }
    }

    pub fn restart(&mut self, state: PairingState) -> u64 {
        *self = Self {
            number: self.number + 1,
            state,
            ..Self::none()
        };
        self.number
    }

    pub fn is(&self, number: u64) -> bool {
        self.number == number
    }

    pub fn look(&mut self) -> PairingState {
        self.last_look = Instant::now();
        self.state.clone()
    }

    pub fn is_unwatched(&self) -> bool {
        self.last_look.elapsed() > TIME_WITHOUT_A_LOOK
    }

    pub fn is_waiting(&self) -> bool {
        matches!(self.state, PairingState::Waiting { .. })
    }

    pub fn take_call(&mut self) -> Option<u64> {
        if !self.is_waiting() {
            return None;
        }
        self.state = PairingState::Connecting;
        Some(self.number)
    }

    pub fn call_broke_off(&mut self, number: u64, as_name: ComputerName) {
        if !self.is(number) || self.state != PairingState::Connecting {
            return;
        }
        self.broken_calls += 1;
        self.state = if self.broken_calls < MOST_BROKEN_CALLS {
            PairingState::Waiting { as_name }
        } else {
            failed(&PairingError::KeptBreakingOff)
        };
    }

    pub fn compare(
        &mut self,
        number: u64,
        computer: ComputerName,
        code: PairingCode,
    ) -> Option<oneshot::Receiver<bool>> {
        if !self.is(number) || self.state != PairingState::Connecting {
            return None;
        }
        let (answer, answered) = oneshot::channel();
        self.answer = Some(answer);
        self.state = PairingState::Compare { computer, code };
        Some(answered)
    }

    pub fn answer(&mut self, about: &str, codes_match: bool) {
        let PairingState::Compare { code, .. } = &self.state else {
            return;
        };
        if code.to_string() == about
            && let Some(answer) = self.answer.take()
        {
            let _ = answer.send(codes_match);
        }
    }

    pub fn finish(&mut self, number: u64, result: Result<ComputerName, PairingError>) {
        if self.is(number) {
            self.answer = None;
            self.state = match result {
                Ok(computer) => PairingState::Paired { computer },
                Err(error) => failed(&error),
            };
        }
    }

    pub fn stop_waiting(&mut self, number: u64, reason: &PairingError) {
        if self.is(number) && (self.is_waiting() || self.state == PairingState::Connecting) {
            self.state = failed(reason);
        }
    }
}

fn failed(error: &PairingError) -> PairingState {
    PairingState::Failed {
        reason: error.to_string(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn someone_in_the_middle_gets_only_a_few_tries_at_the_code() {
        let laptop: ComputerName = "laptop".parse().unwrap();
        let mut attempt = Attempt::none();
        attempt.restart(PairingState::Waiting {
            as_name: laptop.clone(),
        });

        let mut tries = 0;
        while let Some(number) = attempt.take_call() {
            attempt.call_broke_off(number, laptop.clone());
            tries += 1;
        }

        assert_eq!(tries, 3);
    }
}
