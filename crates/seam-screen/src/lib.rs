mod capture;
mod desk;
mod encode;

use seam_core::{DeskMonitor, Monitor, Position};
use thiserror::Error;

pub use capture::PhysicalPixels;
pub use capture::is_ordinary_desktop_shown;
use capture::{copy_pixels, found_monitors, unnumbered_monitors};
pub use encode::png_from_bgrx;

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
    #[error("monitor {number} has only {width}x{height} pixels, counted from 0")]
    OutsideTheMonitor {
        number: u32,
        width: u32,
        height: u32,
    },
    #[error("its monitors changed since that picture. Take a new screenshot")]
    MonitorsChanged,
    #[error("its screen is locked or shows an administrator prompt")]
    SecureDesktop,
    #[error("no monitor is connected or on")]
    NoMonitor,
    #[error("Windows did not give a picture of the screen: {0}")]
    Windows(#[from] windows::core::Error),
    #[error("the picture could not be saved as a PNG: {0}")]
    Png(#[from] png::EncodingError),
}

pub fn monitors_on_the_desk() -> Result<Vec<DeskMonitor>, ScreenError> {
    let _physical_pixels = PhysicalPixels::on_this_thread();
    let found = found_monitors()?;
    let numbered = numbered(found.iter().map(|each| each.monitor).collect());
    let number_of = |monitor: &Monitor| {
        let is_it = |other: &&Monitor| (other.left, other.top) == (monitor.left, monitor.top);
        numbered.iter().find(is_it).copied().unwrap_or(*monitor)
    };
    let sized: Vec<_> = found
        .into_iter()
        .map(|each| desk::Reported {
            monitor: number_of(&each.monitor),
            reported_pixels_per_inch: each.reported_pixels_per_inch,
            scaled_pixels_per_inch: each.scaled_pixels_per_inch,
        })
        .collect();
    let mut monitors = desk::on_the_desk(&sized);
    monitors.sort_by_key(|each| each.monitor.number);
    Ok(monitors)
}

pub fn take_picture(number: Option<u32>) -> Result<Picture, ScreenError> {
    let _physical_pixels = PhysicalPixels::on_this_thread();
    if !is_ordinary_desktop_shown() {
        return Err(ScreenError::SecureDesktop);
    }
    let monitors = numbered(unnumbered_monitors()?);
    let monitor = find(&monitors, number.unwrap_or(1))?;
    let pixels = copy_pixels(&monitor)?;
    Ok(Picture {
        monitor,
        png: png_from_bgrx(monitor.width, monitor.height, &pixels)?,
        monitors,
    })
}

pub fn position_on_the_desktop(position: Position) -> Result<(i32, i32), ScreenError> {
    let Position {
        monitor,
        x,
        y,
        seen_on,
    } = position;
    let _physical_pixels = PhysicalPixels::on_this_thread();
    let monitors = numbered(unnumbered_monitors()?);
    let monitor = find(&monitors, monitor)?;
    if seen_on.is_some_and(|seen_on| seen_on != monitor) {
        return Err(ScreenError::MonitorsChanged);
    }
    if x >= monitor.width || y >= monitor.height {
        return Err(ScreenError::OutsideTheMonitor {
            number: monitor.number,
            width: monitor.width,
            height: monitor.height,
        });
    }
    Ok((monitor.left + x as i32, monitor.top + y as i32))
}

fn find(monitors: &[Monitor], wanted: u32) -> Result<Monitor, ScreenError> {
    let mut monitors_with_that_number = monitors.iter().filter(|each| each.number == wanted);
    monitors_with_that_number
        .next()
        .copied()
        .ok_or(match monitors.len() {
            0 => ScreenError::NoMonitor,
            count => ScreenError::NoSuchMonitor { wanted, count },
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
