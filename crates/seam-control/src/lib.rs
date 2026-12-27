mod background;
mod cua_driver;
mod window;

pub use background::BackgroundControl;
pub use cua_driver::{CuaError, CuaSettings};

use seam_screen::ScreenError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ControlError {
    #[error(transparent)]
    Cua(#[from] CuaError),
    #[error(transparent)]
    Screen(#[from] ScreenError),
    #[error("too many agents from that computer are at work")]
    TooManyAgents,
    #[error("only the person may answer Seam's own question")]
    OnlyForThePerson,
    #[error("there is no window {0}")]
    NoSuchWindow(u32),
    #[error("there is no window at that position")]
    NothingThere,
}
