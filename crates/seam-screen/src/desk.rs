use seam_core::{DeskMonitor, Millimeters, Monitor};

const MILLIMETERS_PER_INCH: f64 = 25.4;
const PLAUSIBLE_PIXELS_PER_INCH: std::ops::RangeInclusive<f64> = 30.0..=700.0;

pub struct Reported {
    pub monitor: Monitor,
    pub reported_pixels_per_inch: Option<f64>,
    pub scaled_pixels_per_inch: f64,
}

impl Reported {
    fn millimeters_per_pixel(&self) -> f64 {
        let reported = self
            .reported_pixels_per_inch
            .filter(|density| PLAUSIBLE_PIXELS_PER_INCH.contains(density));
        MILLIMETERS_PER_INCH / reported.unwrap_or(self.scaled_pixels_per_inch)
    }
}

pub fn on_the_desk(monitors: &[Reported]) -> Vec<DeskMonitor> {
    let placed = as_large_as_they_are(monitors).unwrap_or_else(|| evenly_scaled(monitors));
    let left = placed.iter().map(|each| each.millimeters.left).min();
    let top = placed.iter().map(|each| each.millimeters.top).min();
    let (left, top) = (left.unwrap_or_default(), top.unwrap_or_default());
    placed
        .into_iter()
        .map(|mut each| {
            each.millimeters.left -= left;
            each.millimeters.top -= top;
            each
        })
        .collect()
}

fn as_large_as_they_are(monitors: &[Reported]) -> Option<Vec<DeskMonitor>> {
    let mut placed: Vec<(&Reported, Millimeters)> = Vec::new();
    let mut waiting: Vec<&Reported> = monitors.iter().collect();
    while !waiting.is_empty() {
        let (at, area) = if placed.is_empty() {
            (0, sized_at(waiting[0], 0, 0))
        } else {
            waiting
                .iter()
                .enumerate()
                .find_map(|(at, next)| Some((at, beside(next, &placed)?)))?
        };
        if placed.iter().any(|(_, other)| overlap(&area, other)) {
            return None;
        }
        placed.push((waiting.remove(at), area));
    }
    let in_order = monitors.iter().filter_map(|each| {
        let (_, area) = placed
            .iter()
            .find(|(other, _)| other.monitor == each.monitor)?;
        Some(DeskMonitor {
            monitor: each.monitor,
            millimeters: *area,
        })
    });
    Some(in_order.collect())
}

fn sized_at(each: &Reported, left: i32, top: i32) -> Millimeters {
    let long = |pixels: u32| rounded(f64::from(pixels) * each.millimeters_per_pixel()).max(1);
    Millimeters {
        left,
        top,
        width: long(each.monitor.width),
        height: long(each.monitor.height),
    }
}

fn beside(next: &Reported, placed: &[(&Reported, Millimeters)]) -> Option<Millimeters> {
    let own = Pixels::of(&next.monitor);
    placed.iter().find_map(|(neighbor, area)| {
        let other = Pixels::of(&neighbor.monitor);
        let size = sized_at(next, 0, 0);
        let along = |own_start: i32, other_start: i32, area_start: i32| {
            let shared = own_start.max(other_start);
            let there = f64::from(shared - other_start) * neighbor.millimeters_per_pixel();
            let here = f64::from(shared - own_start) * next.millimeters_per_pixel();
            area_start + rounded(there - here)
        };
        let is_beside = own.top < other.bottom && other.top < own.bottom;
        let is_above_or_below = own.left < other.right && other.left < own.right;
        let (left, top) = if is_beside && own.left == other.right {
            (area.right(), along(own.top, other.top, area.top))
        } else if is_beside && own.right == other.left {
            (area.left - size.width, along(own.top, other.top, area.top))
        } else if is_above_or_below && own.top == other.bottom {
            (along(own.left, other.left, area.left), area.bottom())
        } else if is_above_or_below && own.bottom == other.top {
            (
                along(own.left, other.left, area.left),
                area.top - size.height,
            )
        } else {
            return None;
        };
        Some(Millimeters { left, top, ..size })
    })
}

fn evenly_scaled(monitors: &[Reported]) -> Vec<DeskMonitor> {
    let all: f64 = monitors.iter().map(Reported::millimeters_per_pixel).sum();
    let scale = all / monitors.len().max(1) as f64;
    let place = |pixels: i32| rounded(f64::from(pixels) * scale);
    monitors
        .iter()
        .map(|each| {
            let pixels = Pixels::of(&each.monitor);
            let (left, top) = (place(pixels.left), place(pixels.top));
            DeskMonitor {
                monitor: each.monitor,
                millimeters: Millimeters {
                    left,
                    top,
                    width: place(pixels.right) - left,
                    height: place(pixels.bottom) - top,
                },
            }
        })
        .collect()
}

struct Pixels {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Pixels {
    fn of(monitor: &Monitor) -> Self {
        Self {
            left: monitor.left,
            top: monitor.top,
            right: monitor.left.saturating_add_unsigned(monitor.width),
            bottom: monitor.top.saturating_add_unsigned(monitor.height),
        }
    }
}

fn overlap(one: &Millimeters, other: &Millimeters) -> bool {
    one.left < other.right()
        && other.left < one.right()
        && one.top < other.bottom()
        && other.top < one.bottom()
}

fn rounded(length: f64) -> i32 {
    length.round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sized(number: u32, place: (i32, i32), size: (u32, u32), density: Option<f64>) -> Reported {
        Reported {
            monitor: Monitor {
                number,
                left: place.0,
                top: place.1,
                width: size.0,
                height: size.1,
                is_primary: number == 1,
            },
            reported_pixels_per_inch: density,
            scaled_pixels_per_inch: 144.0,
        }
    }

    fn areas(monitors: &[Reported]) -> Vec<(i32, i32, i32, i32)> {
        let placed = on_the_desk(monitors);
        placed
            .iter()
            .map(|each| each.millimeters)
            .map(|area| (area.left, area.top, area.width, area.height))
            .collect()
    }

    #[test]
    fn monitors_are_as_large_as_they_say() {
        let laptop = sized(1, (0, 0), (2560, 1600), Some(188.0));

        assert_eq!(areas(&[laptop]), [(0, 0, 346, 216)]);
    }

    #[test]
    fn a_monitor_that_says_nothing_or_nonsense_gets_its_size_from_the_scaling() {
        for density in [None, Some(0.0), Some(9_999.0)] {
            assert_eq!(
                areas(&[sized(1, (0, 0), (2560, 1600), density)]),
                [(0, 0, 452, 282)]
            );
        }
    }

    #[test]
    fn monitors_of_different_density_touch_where_they_touch_in_windows() {
        let large = sized(1, (0, 0), (2560, 1440), Some(93.0));
        let small = sized(2, (2560, 720), (2560, 1600), Some(188.0));

        assert_eq!(
            areas(&[large, small]),
            [(0, 0, 699, 393), (699, 197, 346, 216)]
        );
    }

    #[test]
    fn a_monitor_to_the_left_or_above_starts_at_zero_too() {
        let main = sized(1, (0, 0), (1920, 1080), Some(96.0));
        let left = sized(2, (-1920, 0), (1920, 1080), Some(96.0));
        let above = sized(3, (0, -1080), (1920, 1080), Some(96.0));

        assert_eq!(
            areas(&[main, left, above]),
            [(508, 286, 508, 286), (0, 286, 508, 286), (508, 0, 508, 286)]
        );
    }

    #[test]
    fn monitors_that_would_overlap_are_scaled_evenly_instead() {
        let dense = sized(1, (0, 0), (3840, 2160), Some(280.0));
        let above = sized(2, (0, -1080), (1920, 1080), Some(50.0));
        let next = sized(3, (1920, -1080), (1920, 1080), Some(50.0));
        let right = sized(4, (3840, -1080), (1920, 3240), Some(50.0));

        let placed = on_the_desk(&[dense, above, next, right]);

        for (at, one) in placed.iter().enumerate() {
            for other in &placed[at + 1..] {
                assert!(!overlap(&one.millimeters, &other.millimeters));
            }
        }
        assert_eq!(placed.len(), 4);
    }
}
