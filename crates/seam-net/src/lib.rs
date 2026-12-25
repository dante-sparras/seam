mod attempt;
mod callers;
mod computer;
mod discovery;
mod durable;
mod frame;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod hostile_tests;
mod identity;
mod links;
mod network;
mod pairing;
mod secure;
mod trust;

pub use attempt::PairingState;
pub use computer::{ComputerId, ComputerName, InvalidName};
pub use network::{DEFAULT_PORT, Network, PairedComputer, Settings, StartError};
pub use pairing::PairingCode;
