mod capture;
mod encode;

use seam_core::Monitor;
use thiserror::Error;

use capture::{PhysicalPixels, copy_pixels, is_ordinary_desktop_shown, unnumbered_monitors};
use encode::png_from_bgrx;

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

pub fn take_picture(number: Option<u32>) -> Result<Picture, ScreenError> {
    let _physical_pixels = PhysicalPixels::on_this_thread();
    if !is_ordinary_desktop_shown() {
        return Err(ScreenError::SecureDesktop);
    }
    let monitors = numbered(unnumbered_monitors()?);
    let wanted = number.unwrap_or(1);
    let monitor = *monitors
        .iter()
        .find(|monitor| monitor.number == wanted)
        .ok_or(match monitors.len() {
            0 => ScreenError::NoMonitor,
            count => ScreenError::NoSuchMonitor { wanted, count },
        })?;
    let pixels = copy_pixels(&monitor)?;
    Ok(Picture {
        monitor,
        png: png_from_bgrx(monitor.width, monitor.height, &pixels)?,
        monitors,
    })
}

fn numbered(mut monitors: Vec<Monitor>) -> Vec<Monitor> {
    monitors.sort_by_key(|monitor| (!monitor.is_primary, monitor.left, monitor.top));
    for (number, monitor) in (1..).zip(&mut monitors) {
        monitor.number = number;
    }
    monitors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(left: i32, top: i32, is_primary: bool) -> Monitor {
        Monitor {
            number: 0,
            left,
            top,
            width: 1920,
            height: 1080,
            is_primary,
        }
    }

    #[test]
    fn the_primary_monitor_is_first_and_the_rest_go_from_left_to_right() {
        let monitors = numbered(vec![
            at(1920, 0, false),
            at(0, 0, true),
            at(-1920, 0, false),
            at(-1920, -1080, false),
        ]);

        let order: Vec<_> = monitors
            .iter()
            .map(|monitor| (monitor.number, monitor.left, monitor.top))
            .collect();
        assert_eq!(
            order,
            [(1, 0, 0), (2, -1920, -1080), (3, -1920, 0), (4, 1920, 0)]
        );
    }
}
