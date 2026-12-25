mod capture;
mod encode;

use seam_core::Monitor;
use thiserror::Error;

pub use capture::take_picture;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub monitor: Monitor,
    pub monitors: Vec<Monitor>,
    pub png: Vec<u8>,
}

#[derive(Debug, Error)]
pub enum ScreenError {
    #[error("there is no monitor {wanted}, only 1 to {count}")]
    NoSuchMonitor { wanted: u32, count: usize },
    #[error("its screen is locked or shows an administrator prompt")]
    SecureDesktop,
    #[error("no monitor is connected or on")]
    NoMonitor,
    #[error("Windows did not give a picture of the screen: {0}")]
    Windows(#[from] windows::core::Error),
    #[error("the picture could not be saved as a PNG: {0}")]
    Png(#[from] png::EncodingError),
}
