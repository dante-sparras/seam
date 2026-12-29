use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{ComputerId, ComputerName, Monitor};

const LEAST_TOUCH: i32 = 30;
const PULL: i32 = 25;
const MOST_COMPUTERS: usize = 16;
const MOST_MONITORS: usize = 8;
const MOST_MONITORS_TOGETHER: usize = 40;
const SMALLEST: i32 = 10;
const LARGEST: i32 = 20_000;
const FARTHEST: i32 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Millimeters {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskMonitor {
    #[serde(flatten)]
    pub monitor: Monitor,
    pub millimeters: Millimeters,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    pub name: ComputerName,
    pub monitors: Vec<DeskMonitor>,
    pub left: i32,
    pub top: i32,
    #[serde(default)]
    pub is_left_out: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    pub main: Option<ComputerId>,
    pub computers: BTreeMap<ComputerId, Placed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
    Above,
    Below,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Touch {
    pub from: ComputerId,
    pub from_monitor: u32,
    pub side: Side,
    pub to: ComputerId,
    pub to_monitor: u32,
    pub starts: i32,
    pub ends: i32,
}

#[derive(Clone, Copy, Debug, Error, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutError {
    #[error("that computer is not in the layout")]
    Unknown,
    #[error("the main computer cannot be left out")]
    MainLeftOut,
}

impl Millimeters {
    pub fn right(&self) -> i32 {
        self.left + self.width
    }

    pub fn bottom(&self) -> i32 {
        self.top + self.height
    }

    fn moved(&self, right: i32, down: i32) -> Self {
        Self {
            left: self.left + right,
            top: self.top + down,
            ..*self
        }
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.left < other.right()
            && other.left < self.right()
            && self.top < other.bottom()
            && other.top < self.bottom()
    }

    fn touch(&self, other: &Self) -> Option<(Side, i32, i32)> {
        let across = (self.left.max(other.left), self.right().min(other.right()));
        let down = (self.top.max(other.top), self.bottom().min(other.bottom()));
        let is_long = |(starts, ends): (i32, i32)| ends > starts;
        if is_long(down) && self.right() == other.left {
            Some((Side::Right, down.0, down.1))
        } else if is_long(down) && self.left == other.right() {
            Some((Side::Left, down.0, down.1))
        } else if is_long(across) && self.bottom() == other.top {
            Some((Side::Below, across.0, across.1))
        } else if is_long(across) && self.top == other.bottom() {
            Some((Side::Above, across.0, across.1))
        } else {
            None
        }
    }

    fn is_plausible(&self) -> bool {
        let sizes = [self.width, self.height];
        let places = [self.left, self.top];
        sizes.iter().all(|size| (SMALLEST..=LARGEST).contains(size))
            && places.into_iter().all(is_near)
    }
}

impl Placed {
    pub fn areas(&self) -> impl Iterator<Item = (u32, Millimeters)> {
        self.areas_at(self.left, self.top)
    }

    fn areas_at(&self, left: i32, top: i32) -> impl Iterator<Item = (u32, Millimeters)> {
        self.monitors
            .iter()
            .map(move |monitor| (monitor.monitor.number, monitor.millimeters.moved(left, top)))
    }
}

impl Layout {
    pub fn put_in(&mut self, computer: ComputerId, name: ComputerName, monitors: Vec<DeskMonitor>) {
        if let Some(known) = self.computers.get_mut(&computer) {
            (known.name, known.monitors) = (name, monitors);
            return;
        }
        let shown = self.settled();
        let areas = shown.computers.values().flat_map(Placed::areas);
        let beside = areas.max_by_key(|(_, area)| (area.right(), area.bottom()));
        let leftmost = monitors.iter().map(|each| each.millimeters.left).min();
        let lowest = monitors.iter().map(|each| each.millimeters.bottom()).max();
        let (right, bottom) = beside.map_or((0, lowest.unwrap_or_default()), |(_, area)| {
            (area.right(), area.bottom())
        });
        let placed = Placed {
            name,
            monitors,
            left: right - leftmost.unwrap_or_default(),
            top: bottom - lowest.unwrap_or_default(),
            is_left_out: false,
        };
        self.computers.insert(computer, placed);
    }

    pub fn take_out(&mut self, computer: ComputerId) {
        self.computers.remove(&computer);
        if self.main == Some(computer) {
            self.main = None;
        }
    }

    pub fn choose_main(&mut self, computer: ComputerId) -> Result<(), LayoutError> {
        let chosen = self
            .computers
            .get_mut(&computer)
            .ok_or(LayoutError::Unknown)?;
        chosen.is_left_out = false;
        self.main = Some(computer);
        Ok(())
    }

    pub fn leave_out(
        &mut self,
        computer: ComputerId,
        is_left_out: bool,
    ) -> Result<(), LayoutError> {
        if is_left_out && self.main == Some(computer) {
            return Err(LayoutError::MainLeftOut);
        }
        let placed = self
            .computers
            .get_mut(&computer)
            .ok_or(LayoutError::Unknown)?;
        placed.is_left_out = is_left_out;
        Ok(())
    }

    pub fn move_to(
        &mut self,
        computer: ComputerId,
        left: i32,
        top: i32,
    ) -> Result<(), LayoutError> {
        let shown = self.settled();
        let (left, top) = shown.landing(computer, left, top)?;
        *self = shown;
        if let Some(placed) = self.computers.get_mut(&computer) {
            (placed.left, placed.top) = (left, top);
        }
        self.bring_together_around(Some(computer));
        Ok(())
    }

    pub fn put_back(&mut self, before: &Self, also_the_main_computer: bool) {
        for (computer, was) in &before.computers {
            if let Some(placed) = self.computers.get_mut(computer) {
                (placed.left, placed.top) = (was.left, was.top);
                placed.is_left_out = was.is_left_out;
            }
        }
        if also_the_main_computer {
            let is_known = |main: &ComputerId| self.computers.contains_key(main);
            self.main = before.main.filter(is_known);
        }
        let main = self.main.and_then(|main| self.computers.get_mut(&main));
        if let Some(main) = main {
            main.is_left_out = false;
        }
    }

    pub fn move_beside(
        &mut self,
        computer: ComputerId,
        side: Side,
        other: ComputerId,
    ) -> Result<(), LayoutError> {
        let shown = self.settled();
        let bounds = |id| shown.bounds_of(id).ok_or(LayoutError::Unknown);
        let (own, other) = (bounds(computer)?, bounds(other)?);
        let placed = &shown.computers[&computer];
        let middle = |start: i32, length: i32, own: i32| start + (length - own) / 2;
        let (left, top) = match side {
            Side::Left => (other.left - own.width, other.bottom() - own.height),
            Side::Right => (other.right(), other.bottom() - own.height),
            Side::Above => (
                middle(other.left, other.width, own.width),
                other.top - own.height,
            ),
            Side::Below => (middle(other.left, other.width, own.width), other.bottom()),
        };
        let (left, top) = (left + placed.left - own.left, top + placed.top - own.top);
        self.move_to(computer, left, top)
    }

    pub fn landing(
        &self,
        computer: ComputerId,
        left: i32,
        top: i32,
    ) -> Result<(i32, i32), LayoutError> {
        let own = self.computers.get(&computer).ok_or(LayoutError::Unknown)?;
        let near = |place: i32| place.clamp(-FARTHEST, FARTHEST);
        let (left, top) = (near(left), near(top));
        let others: Vec<_> = self.computers.keys().copied().collect();
        Ok(self
            .nearest_place(computer, left, top, &others)
            .unwrap_or((own.left, own.top)))
    }

    pub fn touches(&self) -> Vec<Touch> {
        let areas = |id: &ComputerId| {
            let areas = self.computers.get(id).into_iter().flat_map(Placed::areas);
            areas.collect::<Vec<_>>()
        };
        let mut touches = Vec::new();
        for from in self.computers.keys() {
            for to in self.computers.keys().filter(|to| *to != from) {
                for (from_monitor, own) in areas(from) {
                    for (to_monitor, other) in areas(to) {
                        if let Some((side, starts, ends)) = own.touch(&other) {
                            touches.push(Touch {
                                from: *from,
                                from_monitor,
                                side,
                                to: *to,
                                to_monitor,
                                starts,
                                ends,
                            });
                        }
                    }
                }
            }
        }
        touches
    }

    pub fn settled(&self) -> Self {
        let mut settled = self.clone();
        settled.bring_together_around(self.main);
        settled
    }

    pub fn is_sound(&self) -> bool {
        let is_plausible = |placed: &Placed| {
            let numbers: BTreeSet<_> = placed
                .monitors
                .iter()
                .map(|each| each.monitor.number)
                .collect();
            (1..=MOST_MONITORS).contains(&placed.monitors.len())
                && numbers.len() == placed.monitors.len()
                && !numbers.contains(&0)
                && is_near(placed.left)
                && is_near(placed.top)
                && placed
                    .monitors
                    .iter()
                    .all(|each| each.millimeters.is_plausible())
        };
        let is_main_fine = |main: &ComputerId| {
            let main = self.computers.get(main);
            main.is_some_and(|main| !main.is_left_out)
        };
        let monitors: usize = self
            .computers
            .values()
            .map(|placed| placed.monitors.len())
            .sum();
        self.computers.len() <= MOST_COMPUTERS
            && monitors <= MOST_MONITORS_TOGETHER
            && self.computers.values().all(is_plausible)
            && self.main.as_ref().is_none_or(is_main_fine)
    }

    fn bounds_of(&self, computer: ComputerId) -> Option<Millimeters> {
        let areas = || {
            self.computers
                .get(&computer)
                .into_iter()
                .flat_map(Placed::areas)
        };
        let left = areas().map(|(_, area)| area.left).min()?;
        let top = areas().map(|(_, area)| area.top).min()?;
        Some(Millimeters {
            left,
            top,
            width: areas().map(|(_, area)| area.right()).max()? - left,
            height: areas().map(|(_, area)| area.bottom()).max()? - top,
        })
    }

    fn bring_together_around(&mut self, fixed: Option<ComputerId>) {
        let first = fixed.or_else(|| self.computers.keys().next().copied());
        let mut settled: Vec<ComputerId> = first.into_iter().collect();
        while settled.len() < self.computers.len() {
            let waiting = || self.computers.keys().filter(|id| !settled.contains(id));
            let next = waiting()
                .find(|id| self.is_fine_among(**id, &settled))
                .or_else(|| waiting().next())
                .copied();
            let Some(next) = next else { return };
            if !self.is_fine_among(next, &settled) {
                let (left, top) = (self.computers[&next].left, self.computers[&next].top);
                let nearest = self
                    .candidates(next, left, top, &settled)
                    .filter(|(left, top)| self.is_free_among(next, *left, *top, &settled))
                    .min_by_key(|place| distance(*place, (left, top)));
                if let (Some((left, top)), Some(placed)) = (nearest, self.computers.get_mut(&next))
                {
                    (placed.left, placed.top) = (left, top);
                }
            }
            settled.push(next);
        }
    }

    fn is_fine_among(&self, computer: ComputerId, settled: &[ComputerId]) -> bool {
        let placed = &self.computers[&computer];
        let touches = placed.areas().any(|(_, own)| {
            let mut areas = settled.iter().flat_map(|id| self.computers[id].areas());
            areas.any(|(_, other)| own.touch(&other).is_some())
        });
        touches && self.is_free_among(computer, placed.left, placed.top, settled)
    }

    fn nearest_place(
        &self,
        computer: ComputerId,
        left: i32,
        top: i32,
        others: &[ComputerId],
    ) -> Option<(i32, i32)> {
        let others: Vec<_> = others
            .iter()
            .copied()
            .filter(|id| *id != computer)
            .collect();
        self.candidates(computer, left, top, &others)
            .filter(|(left, top)| self.is_free_at(computer, *left, *top))
            .min_by_key(|place| distance(*place, (left, top)))
    }

    fn candidates(
        &self,
        computer: ComputerId,
        left: i32,
        top: i32,
        others: &[ComputerId],
    ) -> impl Iterator<Item = (i32, i32)> {
        let own: Vec<_> = self.computers[&computer]
            .monitors
            .iter()
            .map(|each| each.millimeters)
            .collect();
        let areas = others.iter().flat_map(|id| self.computers[id].areas());
        let areas: Vec<_> = areas.map(|(_, area)| area).collect();
        areas.into_iter().flat_map(move |other| {
            own.clone().into_iter().flat_map(move |own| {
                let beside = slide(top + own.top, own.height, other.top, other.height) - own.top;
                let above = slide(left + own.left, own.width, other.left, other.width) - own.left;
                [
                    (other.left - own.right(), beside),
                    (other.right() - own.left, beside),
                    (above, other.top - own.bottom()),
                    (above, other.bottom() - own.top),
                ]
            })
        })
    }

    fn is_free_at(&self, computer: ComputerId, left: i32, top: i32) -> bool {
        let all: Vec<_> = self.computers.keys().copied().collect();
        self.is_free_among(computer, left, top, &all)
    }

    fn is_free_among(
        &self,
        computer: ComputerId,
        left: i32,
        top: i32,
        others: &[ComputerId],
    ) -> bool {
        let own: Vec<_> = self.computers[&computer].areas_at(left, top).collect();
        let others = others.iter().filter(|id| **id != computer);
        !others
            .flat_map(|id| self.computers[id].areas())
            .any(|(_, other)| own.iter().any(|(_, own)| own.overlaps(&other)))
    }
}

fn is_near(place: i32) -> bool {
    (-FARTHEST..=FARTHEST).contains(&place)
}

fn slide(at: i32, length: i32, other: i32, other_length: i32) -> i32 {
    let lined_up = [
        other,
        other + other_length - length,
        other + (other_length - length) / 2,
    ];
    let pulled = lined_up.into_iter().find(|to| (to - at).abs() <= PULL);
    let least = LEAST_TOUCH.min(length).min(other_length);
    pulled
        .unwrap_or(at)
        .clamp(other - length + least, other + other_length - least)
}

fn distance(one: (i32, i32), other: (i32, i32)) -> i64 {
    let square = |a: i32, b: i32| (i64::from(a) - i64::from(b)).pow(2);
    square(one.0, other.0) + square(one.1, other.1)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const DESKTOP: ComputerId = ComputerId::from_bytes([1; 32]);
    const LAPTOP: ComputerId = ComputerId::from_bytes([2; 32]);
    const STUDIO: ComputerId = ComputerId::from_bytes([3; 32]);

    fn monitor(number: u32, left: i32, width: i32, height: i32) -> DeskMonitor {
        DeskMonitor {
            monitor: Monitor {
                number,
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
                is_primary: number == 1,
            },
            millimeters: Millimeters {
                left,
                top: 0,
                width,
                height,
            },
        }
    }

    fn desk() -> Layout {
        let mut layout = Layout::default();
        let wide = vec![monitor(1, 0, 700, 390), monitor(2, 700, 700, 390)];
        layout.put_in(DESKTOP, "desktop".parse().unwrap(), wide);
        layout.put_in(
            LAPTOP,
            "laptop".parse().unwrap(),
            vec![monitor(1, 0, 345, 215)],
        );
        layout.put_in(
            STUDIO,
            "studio".parse().unwrap(),
            vec![monitor(1, 0, 530, 300)],
        );
        layout
    }

    fn place(layout: &Layout, id: ComputerId) -> (i32, i32) {
        let shown = layout.settled();
        (shown.computers[&id].left, shown.computers[&id].top)
    }

    fn assert_stands(layout: &Layout) {
        assert!(layout.is_sound(), "{layout:?}");
        let shown = layout.settled();
        let touches = shown.touches();
        let mut reached: Vec<_> = shown.computers.keys().take(1).copied().collect();
        let mut next = 0;
        while let Some(from) = reached.get(next).copied() {
            for touch in touches.iter().filter(|touch| touch.from == from) {
                if !reached.contains(&touch.to) {
                    reached.push(touch.to);
                }
            }
            next += 1;
        }
        assert_eq!(reached.len(), shown.computers.len(), "{shown:?}");
        for (id, placed) in &shown.computers {
            assert!(shown.is_free_at(*id, placed.left, placed.top), "{shown:?}");
        }
    }

    #[test]
    fn a_new_computer_stands_to_the_right_on_the_same_desk() {
        let layout = desk();

        assert_eq!(place(&layout, DESKTOP), (0, 0));
        assert_eq!(place(&layout, LAPTOP), (1400, 175));
        assert_eq!(place(&layout, STUDIO), (1745, 90));
        assert_stands(&layout);
    }

    #[test]
    fn a_computer_lands_where_it_touches_and_lines_up_when_it_is_close() {
        let mut layout = desk();

        layout.move_to(STUDIO, -600, 20).unwrap();
        assert_eq!(place(&layout, STUDIO), (-530, 0));
        layout.move_to(LAPTOP, 500, -400).unwrap();
        assert_eq!(place(&layout, LAPTOP), (500, -215));
        layout.move_to(LAPTOP, 9_000, 9_000).unwrap();
        assert_stands(&layout);
    }

    #[test]
    fn a_computer_never_lands_on_another() {
        let mut layout = desk();

        layout.move_to(STUDIO, 200, 40).unwrap();

        assert_stands(&layout);
    }

    #[test]
    fn computers_that_lost_their_neighbor_come_back_to_the_rest() {
        let mut layout = desk();
        layout.choose_main(DESKTOP).unwrap();

        layout.move_beside(LAPTOP, Side::Left, DESKTOP).unwrap();
        assert_eq!(place(&layout, LAPTOP).0 + 345, place(&layout, DESKTOP).0);
        assert_eq!(place(&layout, STUDIO).0 - 1400, place(&layout, DESKTOP).0);
        assert_stands(&layout);

        layout.take_out(LAPTOP);
        assert_stands(&layout);
    }

    #[test]
    fn moving_beside_puts_a_computer_on_each_side() {
        for (side, expected) in [
            (Side::Left, (-345, 175)),
            (Side::Right, (1400, 175)),
            (Side::Above, (527, -215)),
            (Side::Below, (527, 390)),
        ] {
            let mut layout = desk();
            layout.take_out(STUDIO);
            layout.move_beside(LAPTOP, side, DESKTOP).unwrap();

            let (desktop, laptop) = (place(&layout, DESKTOP), place(&layout, LAPTOP));
            assert_eq!((laptop.0 - desktop.0, laptop.1 - desktop.1), expected);
            let touches = layout.touches();
            let touch = touches.iter().find(|touch| touch.from == DESKTOP).unwrap();
            assert_eq!((touch.side, touch.to), (side, LAPTOP));
        }
    }

    #[test]
    fn a_touch_says_which_part_of_which_edge_leads_where() {
        let layout = desk();
        let touches = layout.touches();
        let right = touches
            .iter()
            .find(|touch| touch.from == DESKTOP && touch.to == LAPTOP)
            .unwrap();

        assert_eq!((right.from_monitor, right.side), (2, Side::Right));
        assert_eq!((right.starts, right.ends), (175, 390));
        assert!(
            touches.iter().any(|touch| {
                (touch.from, touch.side, touch.to) == (LAPTOP, Side::Left, DESKTOP)
            })
        );
    }

    #[test]
    fn a_monitor_that_grows_pushes_the_neighbors_away() {
        let mut layout = desk();

        layout.put_in(
            DESKTOP,
            "desktop".parse().unwrap(),
            vec![monitor(1, 0, 1600, 900)],
        );

        assert_stands(&layout);
        assert_eq!(layout.computers.len(), 3);
    }

    #[test]
    fn the_main_computer_is_never_left_out() {
        let mut layout = desk();
        layout.leave_out(LAPTOP, true).unwrap();
        layout.choose_main(LAPTOP).unwrap();

        assert!(!layout.computers[&LAPTOP].is_left_out);
        assert_eq!(
            layout.leave_out(LAPTOP, true),
            Err(LayoutError::MainLeftOut)
        );
        assert_eq!(
            layout.choose_main(ComputerId::from_bytes([9; 32])),
            Err(LayoutError::Unknown)
        );
    }

    #[test]
    fn a_layout_from_another_computer_has_to_make_sense() {
        let spoiled = |spoil: fn(&mut Layout)| {
            let mut layout = desk();
            spoil(&mut layout);
            layout.is_sound()
        };
        let laptop = |layout: &mut Layout| layout.computers.remove(&LAPTOP).unwrap();

        assert!(spoiled(|_| {}));
        assert!(!spoiled(|layout| {
            layout.computers.get_mut(&LAPTOP).unwrap().monitors[0]
                .millimeters
                .width = i32::MAX;
        }));
        assert!(!spoiled(|layout| {
            layout.computers.get_mut(&LAPTOP).unwrap().left = i32::MIN;
        }));
        assert!(!spoiled(|layout| {
            layout.main = Some(ComputerId::from_bytes([9; 32]));
        }));
        assert!(!spoiled(|layout| {
            layout.main = Some(LAPTOP);
            layout.computers.get_mut(&LAPTOP).unwrap().is_left_out = true;
        }));
        assert!(!spoiled(|layout| {
            layout.computers.get_mut(&DESKTOP).unwrap().monitors[1]
                .monitor
                .number = 1;
        }));
        let mut crowded = desk();
        let one = laptop(&mut crowded);
        for number in 10..40 {
            let id = ComputerId::from_bytes([number; 32]);
            crowded.computers.insert(id, one.clone());
        }
        assert!(!crowded.is_sound());
    }

    #[test]
    fn a_monitor_that_was_off_for_a_while_changes_nothing() {
        let mut layout = desk();
        let before = layout.settled();
        let name = || "desktop".parse().unwrap();
        let both = layout.computers[&DESKTOP].monitors.clone();

        layout.put_in(DESKTOP, name(), both[..1].to_vec());
        assert_stands(&layout);
        layout.put_in(DESKTOP, name(), both);

        assert_eq!(layout.settled(), before);
    }

    #[test]
    fn a_computer_can_move_past_its_neighbor() {
        let mut layout = desk();
        layout.choose_main(DESKTOP).unwrap();

        layout.move_beside(LAPTOP, Side::Right, STUDIO).unwrap();

        let touches = layout.settled().touches();
        let is_right_of = |from, to| {
            touches
                .iter()
                .any(|touch| (touch.from, touch.side, touch.to) == (from, Side::Right, to))
        };
        assert!(is_right_of(DESKTOP, STUDIO));
        assert!(is_right_of(STUDIO, LAPTOP));
        assert_stands(&layout);
    }

    #[test]
    fn a_place_at_the_end_of_the_world_is_no_problem() {
        let mut layout = desk();

        layout.move_to(LAPTOP, i32::MAX, i32::MIN).unwrap();

        assert_stands(&layout);
    }

    #[test]
    fn the_largest_layout_settles_quickly() {
        let mut layout = Layout::default();
        let wide: Vec<_> = (1..=2)
            .map(|n| monitor(n, 500 * (n as i32 - 1), 500, 300))
            .collect();
        for number in 1..=16 {
            let id = ComputerId::from_bytes([number; 32]);
            layout.put_in(id, "one".parse().unwrap(), wide.clone());
        }
        for placed in layout.computers.values_mut() {
            (placed.left, placed.top) = (0, 0);
        }
        assert!(layout.is_sound());

        let started = std::time::Instant::now();
        assert_stands(&layout);
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
    }

    #[test]
    fn many_moves_always_leave_a_sound_layout() {
        let mut layout = desk();
        let ids = [DESKTOP, LAPTOP, STUDIO];
        let mut seed = 7_i64;
        let mut random = |range: i64| {
            seed = (seed * 48_271) % 2_147_483_647;
            (seed % range) as i32
        };
        for _ in 0..2_000 {
            let id = ids[random(3) as usize];
            layout
                .move_to(id, random(4_000) - 2_000, random(3_000) - 1_500)
                .unwrap();
            assert_stands(&layout);
        }
    }
}
