use std::collections::BTreeSet;

use seam_core::{ComputerId, CrossingSettings, Layout};

use crate::{
    gate::Gate,
    geometry::{Edges, beyond_the_edge, micrometers_per_pixel},
    wire::{Button, Stroke, ToMain, ToOther, Toggles},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    PointTo { x: i32, y: i32 },
    Push { right: i32, down: i32 },
    Button { button: Button, is_down: bool },
    Wheel { up: i32, right: i32 },
    Key(Stroke),
    LetGo(Stroke),
    Toggle(Toggles),
    Tell(ToMain),
}

#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    pub at: (i32, i32),
    pub is_held_by_a_program: bool,
    pub now: u64,
}

pub struct OtherSide {
    own: ComputerId,
    is_here: bool,
    visit: u32,
    rest: (f64, f64),
    held: Vec<Stroke>,
    buttons: BTreeSet<Button>,
    gate: Gate,
    was_held_by_a_program: bool,
}

impl OtherSide {
    pub fn new(own: ComputerId) -> Self {
        Self {
            own,
            is_here: false,
            visit: 0,
            rest: (0.0, 0.0),
            held: Vec::new(),
            buttons: BTreeSet::new(),
            gate: Gate::default(),
            was_held_by_a_program: false,
        }
    }

    pub fn follow(&mut self, settings: &CrossingSettings) {
        self.gate.follow(settings);
    }

    pub fn receive(&mut self, message: ToOther, layout: &Layout, pointer: Pointer) -> Vec<Act> {
        match message {
            ToOther::Enter { visit, at, toggles } => {
                let mut acts = self.let_go();
                self.is_here = true;
                self.visit = visit;
                let (x, y) = self.kept_on_a_monitor(layout, (at.x, at.y));
                acts.push(Act::PointTo { x, y });
                acts.push(Act::Toggle(toggles));
                acts
            }
            ToOther::Leave => self.let_go(),
            _ if !self.is_here => Vec::new(),
            ToOther::Move { right, down } => self.moved(right, down, layout, pointer),
            ToOther::Button { button, is_down } => {
                if is_down {
                    self.buttons.insert(button);
                } else {
                    self.buttons.remove(&button);
                }
                vec![Act::Button { button, is_down }]
            }
            ToOther::Wheel { up, right } => vec![Act::Wheel { up, right }],
            ToOther::Key(stroke) => {
                self.held.retain(|held| {
                    (held.key, held.is_extended) != (stroke.key, stroke.is_extended)
                });
                if stroke.is_down {
                    self.held.push(stroke.clone());
                }
                vec![Act::Key(stroke)]
            }
        }
    }

    pub fn let_go(&mut self) -> Vec<Act> {
        self.is_here = false;
        self.rest = (0.0, 0.0);
        let keys = self.held.drain(..).rev().map(|held| {
            Act::LetGo(Stroke {
                is_down: false,
                text: None,
                ..held
            })
        });
        let mut acts: Vec<_> = keys.collect();
        let buttons = std::mem::take(&mut self.buttons);
        acts.extend(buttons.into_iter().map(|button| Act::Button {
            button,
            is_down: false,
        }));
        acts
    }

    fn moved(&mut self, right: i32, down: i32, layout: &Layout, pointer: Pointer) -> Vec<Act> {
        let scale = micrometers_per_pixel(layout, self.own, pointer.at);
        let exact = (
            f64::from(right) / scale + self.rest.0,
            f64::from(down) / scale + self.rest.1,
        );
        let whole = (whole_pixels(exact.0), whole_pixels(exact.1));
        self.rest = (exact.0 - whole.0, exact.1 - whole.1);
        let (right, down) = (whole.0 as i32, whole.1 as i32);
        if (right, down) == (0, 0) {
            return Vec::new();
        }
        let was_held = std::mem::replace(
            &mut self.was_held_by_a_program,
            pointer.is_held_by_a_program,
        );
        if pointer.is_held_by_a_program && was_held {
            return vec![Act::Push { right, down }];
        }
        let to = (
            pointer.at.0.saturating_add(right),
            pointer.at.1.saturating_add(down),
        );
        let is_in = |id| {
            let placed = layout.computers.get(&id);
            placed.is_some_and(|placed| !placed.is_left_out)
        };
        let (x, y) = self.kept_on_a_monitor(layout, to);
        let mut acts = vec![Act::PointTo { x, y }];
        match beyond_the_edge(layout, self.own, to, is_in) {
            Some((next, at)) if self.buttons.is_empty() && !pointer.is_held_by_a_program => {
                if self.gate.opens(pointer.now) {
                    acts.push(Act::Tell(ToMain::Reached {
                        visit: self.visit,
                        to: next,
                        at,
                    }));
                }
            }
            _ => self.gate.leaves_the_edge(),
        }
        acts
    }

    fn kept_on_a_monitor(&self, layout: &Layout, (x, y): (i32, i32)) -> (i32, i32) {
        let monitors = layout.computers.get(&self.own).map(|own| &own.monitors);
        let nearest = monitors.into_iter().flatten().map(|monitor| {
            let edges = Edges::of(monitor);
            (
                x.clamp(edges.left, (edges.right - 1).max(edges.left)),
                y.clamp(edges.top, (edges.bottom - 1).max(edges.top)),
            )
        });
        nearest
            .min_by_key(|(near_x, near_y)| {
                let off = |a: i32, b: i32| (i64::from(a) - i64::from(b)).abs();
                off(*near_x, x) + off(*near_y, y)
            })
            .unwrap_or((x, y))
    }
}

fn whole_pixels(exact: f64) -> f64 {
    let nearest = exact.round();
    let is_only_the_rounding_on_the_way = (exact - nearest).abs() < 0.01;
    if is_only_the_rounding_on_the_way {
        nearest
    } else {
        exact.trunc()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geometry::tests::{DESKTOP, LAPTOP, desk},
        wire::Spot,
    };

    fn at(x: i32, y: i32) -> Pointer {
        Pointer {
            at: (x, y),
            is_held_by_a_program: false,
            now: 1_000,
        }
    }

    fn entered() -> OtherSide {
        let mut laptop = OtherSide::new(LAPTOP);
        let enter = ToOther::Enter {
            visit: 3,
            at: Spot {
                monitor: 1,
                x: 2,
                y: 800,
            },
            toggles: Toggles::default(),
        };
        let acts = laptop.receive(enter, &desk(), at(0, 0));
        assert_eq!(acts[0], Act::PointTo { x: 2, y: 800 });
        laptop
    }

    fn stroke(key: u16, is_down: bool) -> Stroke {
        Stroke {
            key,
            scan: 1,
            is_extended: false,
            is_down,
            keyboard_layout: 0x041D,
            text: None,
        }
    }

    #[test]
    fn small_steps_add_up_and_none_is_lost() {
        let mut laptop = entered();
        let mut x = 1_000;

        for _ in 0..100 {
            let step = ToOther::Move { right: 60, down: 0 };
            for act in laptop.receive(step, &desk(), at(x, 800)) {
                if let Act::PointTo { x: next, .. } = act {
                    x = next;
                }
            }
        }

        assert!((1_043..=1_045).contains(&x), "{x}");
    }

    #[test]
    fn the_pointer_comes_in_on_a_real_monitor_whatever_the_main_computer_says() {
        let mut laptop = OtherSide::new(LAPTOP);
        let enter = ToOther::Enter {
            visit: 1,
            at: Spot {
                monitor: 1,
                x: 7777,
                y: 8888,
            },
            toggles: Toggles::default(),
        };

        let acts = laptop.receive(enter, &desk(), at(0, 0));

        assert_eq!(acts[0], Act::PointTo { x: 2559, y: 1599 });
    }

    #[test]
    fn as_many_pixels_arrive_as_were_sent() {
        let micrometers = |pixels: i32| {
            let scale = micrometers_per_pixel(&desk(), LAPTOP, (500, 800));
            (f64::from(pixels) * scale).round() as i32
        };
        let mut laptop = entered();
        let mut place = 500;
        for pixels in [298, -300, 7, -5, 311, -311] {
            let step = ToOther::Move {
                right: micrometers(pixels),
                down: 0,
            };
            let acts = laptop.receive(step, &desk(), at(place, 800));
            place += pixels;
            assert_eq!(acts[0], Act::PointTo { x: place, y: 800 });
        }
    }

    #[test]
    fn reaching_the_edge_tells_the_main_computer_where_to_go_on() {
        let mut laptop = entered();
        let step = ToOther::Move {
            right: -2_000,
            down: 0,
        };

        let acts = laptop.receive(step, &desk(), at(5, 800));

        assert_eq!(acts[0], Act::PointTo { x: 0, y: 800 });
        let Act::Tell(ToMain::Reached { visit: 3, to, at }) = &acts[1] else {
            panic!("{acts:?}");
        };
        assert_eq!((*to, at.monitor, at.x), (DESKTOP, 2, 5117));
    }

    #[test]
    fn a_drag_and_a_program_that_holds_the_pointer_stay() {
        let mut laptop = entered();
        let step = || ToOther::Move {
            right: -2_000,
            down: 0,
        };
        let press = |is_down| ToOther::Button {
            button: Button::Left,
            is_down,
        };

        laptop.receive(press(true), &desk(), at(5, 800));
        assert_eq!(laptop.receive(step(), &desk(), at(5, 800)).len(), 1);
        laptop.receive(press(false), &desk(), at(5, 800));

        let held = Pointer {
            at: (5, 800),
            is_held_by_a_program: true,
            now: 1_000,
        };
        let push = Act::Push {
            right: -15,
            down: 0,
        };
        laptop.receive(step(), &desk(), held);
        assert_eq!(laptop.receive(step(), &desk(), held), [push]);
    }

    #[test]
    fn the_first_step_after_typing_hid_the_pointer_is_as_long_as_every_other() {
        let step = ToOther::Move {
            right: 2_000,
            down: 0,
        };
        let shown = entered().receive(step.clone(), &desk(), at(500, 800));
        let hidden = Pointer {
            is_held_by_a_program: true,
            ..at(500, 800)
        };

        assert_eq!(entered().receive(step, &desk(), hidden), shown);
    }

    #[test]
    fn everything_is_let_go_when_the_pointer_leaves_or_is_lost() {
        let mut laptop = entered();
        laptop.receive(ToOther::Key(stroke(0xA2, true)), &desk(), at(5, 5));
        laptop.receive(ToOther::Key(stroke(65, true)), &desk(), at(5, 5));
        laptop.receive(ToOther::Key(stroke(65, true)), &desk(), at(5, 5));
        let press = ToOther::Button {
            button: Button::Right,
            is_down: true,
        };
        laptop.receive(press, &desk(), at(5, 5));

        let acts = laptop.receive(ToOther::Leave, &desk(), at(5, 5));

        assert_eq!(
            acts,
            [
                Act::LetGo(stroke(65, false)),
                Act::LetGo(stroke(0xA2, false)),
                Act::Button {
                    button: Button::Right,
                    is_down: false
                }
            ]
        );
        assert!(laptop.let_go().is_empty());
    }

    #[test]
    fn nothing_happens_before_the_pointer_arrived() {
        let mut laptop = OtherSide::new(LAPTOP);

        let press = ToOther::Button {
            button: Button::Left,
            is_down: true,
        };
        assert!(laptop.receive(press, &desk(), at(5, 5)).is_empty());
        assert!(
            laptop
                .receive(ToOther::Key(stroke(65, true)), &desk(), at(5, 5))
                .is_empty()
        );
    }

    #[test]
    fn the_pointer_never_leaves_the_monitors() {
        let mut laptop = entered();
        let step = ToOther::Move {
            right: 9_000_000,
            down: -9_000_000,
        };

        assert_eq!(
            laptop.receive(step, &desk(), at(1_000, 800)),
            [Act::PointTo { x: 2_559, y: 0 }]
        );
    }
}
