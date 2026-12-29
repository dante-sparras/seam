use seam_core::{ComputerId, DeskMonitor, Layout, Side};

use crate::wire::Spot;

const STEP_INSIDE: i32 = 2;

pub fn beyond_the_edge(
    layout: &Layout,
    from: ComputerId,
    (x, y): (i32, i32),
    may_enter: impl Fn(ComputerId) -> bool,
) -> Option<(ComputerId, Spot)> {
    let placed = layout.computers.get(&from)?;
    let monitor = placed
        .monitors
        .iter()
        .min_by_key(|monitor| distance_to(monitor, x, y))?;
    let edges = Edges::of(monitor);
    let sides = [
        (Side::Left, x <= edges.left),
        (Side::Right, x >= edges.right - 1),
        (Side::Above, y <= edges.top),
        (Side::Below, y >= edges.bottom - 1),
    ];
    let reached = |side| sides.iter().any(|(each, is_at)| *each == side && *is_at);
    let along = |side| match side {
        Side::Left | Side::Right => {
            placed.top
                + monitor.millimeters.top
                + to_millimeters(y - edges.top, edges.height(), monitor.millimeters.height)
        }
        Side::Above | Side::Below => {
            placed.left
                + monitor.millimeters.left
                + to_millimeters(x - edges.left, edges.width(), monitor.millimeters.width)
        }
    };
    let touches = layout.touches();
    let touch = touches.iter().find(|touch| {
        touch.from == from
            && touch.from_monitor == monitor.monitor.number
            && reached(touch.side)
            && (touch.starts..touch.ends).contains(&along(touch.side))
            && may_enter(touch.to)
    })?;
    let next = layout.computers.get(&touch.to)?;
    let landing = next
        .monitors
        .iter()
        .find(|monitor| monitor.monitor.number == touch.to_monitor)?;
    Some((
        touch.to,
        spot_at(landing, next.left, next.top, touch.side, along(touch.side)),
    ))
}

fn spot_at(monitor: &DeskMonitor, left: i32, top: i32, side: Side, along: i32) -> Spot {
    let area = monitor.millimeters;
    let edges = Edges::of(monitor);
    let across = |along: i32| {
        let pixels = to_pixels(along - left - area.left, area.width, edges.width());
        inside(edges.left + pixels, edges.left, edges.right)
    };
    let down = |along: i32| {
        let pixels = to_pixels(along - top - area.top, area.height, edges.height());
        inside(edges.top + pixels, edges.top, edges.bottom)
    };
    let (x, y) = match side {
        Side::Right => (edges.left + STEP_INSIDE, down(along)),
        Side::Left => (edges.right - 1 - STEP_INSIDE, down(along)),
        Side::Below => (across(along), edges.top + STEP_INSIDE),
        Side::Above => (across(along), edges.bottom - 1 - STEP_INSIDE),
    };
    Spot {
        monitor: monitor.monitor.number,
        x,
        y,
    }
}

fn inside(at: i32, start: i32, end: i32) -> i32 {
    at.clamp(start + STEP_INSIDE, end - 1 - STEP_INSIDE)
}

pub fn middle_of_the_first_monitor(layout: &Layout, computer: ComputerId) -> Option<(i32, i32)> {
    let monitor = layout.computers.get(&computer)?.monitors.first()?;
    let edges = Edges::of(monitor);
    Some((
        edges.left + edges.width() / 2,
        edges.top + edges.height() / 2,
    ))
}

pub fn micrometers_per_pixel(layout: &Layout, computer: ComputerId, at: (i32, i32)) -> f64 {
    const USUAL: f64 = 265.0;
    let monitor = layout.computers.get(&computer).and_then(|placed| {
        placed
            .monitors
            .iter()
            .min_by_key(|monitor| distance_to(monitor, at.0, at.1))
    });
    monitor.map_or(USUAL, |monitor| {
        let pixels = f64::from(monitor.monitor.width.max(1));
        f64::from(monitor.millimeters.width) * 1_000.0 / pixels
    })
}

pub struct Edges {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Edges {
    pub fn of(monitor: &DeskMonitor) -> Self {
        let pixels = monitor.monitor;
        Self {
            left: pixels.left,
            top: pixels.top,
            right: pixels.left.saturating_add_unsigned(pixels.width),
            bottom: pixels.top.saturating_add_unsigned(pixels.height),
        }
    }

    fn width(&self) -> i32 {
        self.right - self.left
    }

    fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

fn distance_to(monitor: &DeskMonitor, x: i32, y: i32) -> i64 {
    let edges = Edges::of(monitor);
    let off = |at: i32, start: i32, end: i32| {
        let (at, start, end) = (i64::from(at), i64::from(start), i64::from(end));
        (start - at).max(at - (end - 1)).max(0)
    };
    off(x, edges.left, edges.right) + off(y, edges.top, edges.bottom)
}

fn to_millimeters(pixels: i32, all_pixels: i32, all_millimeters: i32) -> i32 {
    let pixels = i64::from(pixels.clamp(0, (all_pixels - 1).max(0)));
    let millimeters = pixels * i64::from(all_millimeters) / i64::from(all_pixels.max(1));
    i32::try_from(millimeters).unwrap_or(0)
}

fn to_pixels(millimeters: i32, all_millimeters: i32, all_pixels: i32) -> i32 {
    let pixels = i64::from(millimeters) * i64::from(all_pixels) / i64::from(all_millimeters.max(1));
    i32::try_from(pixels).unwrap_or(0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub mod tests {
    use seam_core::{Millimeters, Monitor};

    use super::*;

    pub const DESKTOP: ComputerId = ComputerId::from_bytes([1; 32]);
    pub const LAPTOP: ComputerId = ComputerId::from_bytes([2; 32]);
    pub const STUDIO: ComputerId = ComputerId::from_bytes([3; 32]);

    pub fn monitor(
        number: u32,
        left: i32,
        pixels: (u32, u32),
        millimeters: (i32, i32, i32),
    ) -> DeskMonitor {
        DeskMonitor {
            monitor: Monitor {
                number,
                left,
                top: 0,
                width: pixels.0,
                height: pixels.1,
                is_primary: number == 1,
            },
            millimeters: Millimeters {
                left: millimeters.0,
                top: 0,
                width: millimeters.1,
                height: millimeters.2,
            },
        }
    }

    pub fn desk() -> Layout {
        let mut layout = Layout::default();
        let two = vec![
            monitor(1, 0, (2560, 1440), (0, 700, 390)),
            monitor(2, 2560, (2560, 1440), (700, 700, 390)),
        ];
        layout.put_in(DESKTOP, "desktop".parse().unwrap(), two);
        let laptop = vec![monitor(1, 0, (2560, 1600), (0, 345, 215))];
        layout.put_in(LAPTOP, "laptop".parse().unwrap(), laptop);
        layout.choose_main(DESKTOP).unwrap();
        layout
    }

    fn from_desktop(x: i32, y: i32) -> Option<(ComputerId, Spot)> {
        beyond_the_edge(&desk(), DESKTOP, (x, y), |_| true)
    }

    #[test]
    fn the_pointer_crosses_only_where_the_computers_touch() {
        assert_eq!(from_desktop(5118, 1200), None);
        assert_eq!(from_desktop(5119, 100), None);
        assert_eq!(from_desktop(0, 1200), None);
        assert_eq!(from_desktop(2559, 1200), None);
        assert_eq!(from_desktop(5119, 1200).unwrap().0, LAPTOP);
        assert_eq!(from_desktop(5300, 1200).unwrap().0, LAPTOP);
    }

    #[test]
    fn it_arrives_at_the_same_height_on_the_desk() {
        let (_, top) = from_desktop(5119, 650).unwrap();
        let (_, middle) = from_desktop(5119, 1043).unwrap();
        let (_, bottom) = from_desktop(5119, 1439).unwrap();

        assert_eq!((top.monitor, top.x), (1, 2));
        assert!(top.y < 20, "{top:?}");
        assert!((780..820).contains(&middle.y), "{middle:?}");
        assert!(bottom.y > 1580, "{bottom:?}");
    }

    #[test]
    fn going_there_and_back_ends_where_it_started() {
        for y in (660..1430).step_by(77) {
            let (to, there) = from_desktop(5119, y).unwrap();
            assert_eq!(to, LAPTOP);
            assert_eq!(
                beyond_the_edge(&desk(), LAPTOP, (there.x, there.y), |_| true),
                None
            );
            let (back, home) = beyond_the_edge(&desk(), LAPTOP, (0, there.y), |_| true).unwrap();

            assert_eq!((back, home.monitor, home.x), (DESKTOP, 2, 5117));
            assert!((home.y - y).abs() <= 8, "{y} came back as {}", home.y);
        }
    }

    #[test]
    fn a_computer_that_may_not_be_entered_is_a_wall() {
        assert_eq!(
            beyond_the_edge(&desk(), DESKTOP, (5119, 1200), |id| id != LAPTOP),
            None
        );
    }

    #[test]
    fn above_and_below_work_too() {
        let mut layout = desk();
        layout.move_beside(LAPTOP, Side::Above, DESKTOP).unwrap();

        let (to, there) = beyond_the_edge(&layout, DESKTOP, (2500, 0), |_| true).unwrap();
        assert_eq!((to, there.y), (LAPTOP, 1597));
        let (back, home) = beyond_the_edge(&layout, LAPTOP, (there.x, 1599), |_| true).unwrap();
        assert_eq!((back, home.y), (DESKTOP, 2));
        assert!((home.x - 2500).abs() < 10, "{home:?}");
    }

    #[test]
    fn the_pointer_keeps_its_speed_on_the_desk() {
        let layout = desk();

        let on_desktop = micrometers_per_pixel(&layout, DESKTOP, (10, 10));
        let on_laptop = micrometers_per_pixel(&layout, LAPTOP, (10, 10));

        assert!((on_desktop - 273.0).abs() < 1.0);
        assert!((on_laptop - 134.8).abs() < 1.0);
    }
}
