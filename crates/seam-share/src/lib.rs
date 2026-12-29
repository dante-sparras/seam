mod capture;
mod geometry;
mod main_side;
mod other_side;
mod synergy;
mod windows_input;
mod wire;

pub use capture::Capture;
pub use main_side::{Effect, MainSide};
pub use other_side::OtherSide;
pub use synergy::program_that_shares_the_mouse;
pub use windows_input::{Hands, pointer, toggles};
pub use wire::{ToMain, ToOther};
