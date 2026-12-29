use std::collections::BTreeSet;

use seam_core::{ComputerId, CrossingSettings, Destination, KeyCombination, Layout};

use crate::{
    gate::Gate,
    geometry::{beyond_the_edge, micrometers_per_pixel, middle_of_the_first_monitor},
    wire::{Button, Spot, Stroke, ToOther, Toggles},
};

pub const KEY_THAT_DOES_NOTHING: u16 = 0xE8;
const MODIFIERS: [u16; 8] = [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Send(ComputerId, ToOther),
    PointTo { x: i32, y: i32 },
    ReleaseHere(Stroke),
    PressHere(Stroke),
    HidePointer,
    ShowPointer,
    Locked(bool),
    KeepMenusClosed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    LetPass,
    Swallow,
}

#[derive(Clone, Copy, Debug)]
pub struct Moved {
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub is_held_by_a_program: bool,
    pub toggles: Toggles,
    pub now: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    pub key: u16,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

pub struct MainSide {
    own: ComputerId,
    layout: Layout,
    ready: BTreeSet<ComputerId>,
    is_locked: bool,
    away_on: Option<ComputerId>,
    held: Vec<Stroke>,
    buttons: BTreeSet<Button>,
    toggles: Toggles,
    visit: u32,
    gate: Gate,
    lock_key: Option<Keys>,
    hotkeys: Vec<(Keys, Destination)>,
    answered: Option<(u16, Verdict)>,
    is_altgr_down: bool,
}

impl MainSide {
    pub fn new(own: ComputerId) -> Self {
        Self {
            own,
            layout: Layout::default(),
            ready: BTreeSet::new(),
            is_locked: false,
            away_on: None,
            held: Vec::new(),
            buttons: BTreeSet::new(),
            toggles: Toggles::default(),
            visit: 0,
            gate: Gate::default(),
            lock_key: None,
            hotkeys: Vec::new(),
            answered: None,
            is_altgr_down: false,
        }
    }

    pub fn pointer_is_on(&self) -> ComputerId {
        self.away_on.unwrap_or(self.own)
    }

    pub fn holds_anything(&self) -> bool {
        !self.held.is_empty() || !self.buttons.is_empty()
    }

    pub fn holds(&self, stroke: &Stroke) -> bool {
        self.held
            .iter()
            .any(|held| (held.key, held.is_extended) == (stroke.key, stroke.is_extended))
    }

    pub fn forget_what_is_up(&mut self, is_down: impl Fn(u16) -> bool) {
        if !self.is_away() {
            self.held.retain(|held| is_down(held.key));
            self.buttons.retain(|button| is_down(button.key()));
        }
    }

    pub fn lose_the_desktop(&mut self) -> Vec<Effect> {
        self.held.clear();
        self.buttons.clear();
        self.answered = None;
        self.is_altgr_down = false;
        let middle = middle_of_the_first_monitor(&self.layout, self.own);
        self.come_home(middle.unwrap_or_default())
    }

    pub fn is_away(&self) -> bool {
        self.away_on.is_some()
    }

    pub fn arrange(&mut self, layout: Layout) -> Vec<Effect> {
        self.layout = layout;
        self.come_home_unless_welcome()
    }

    pub fn follow(
        &mut self,
        settings: &CrossingSettings,
        keys_of: impl Fn(&KeyCombination) -> Option<Keys>,
    ) -> Vec<Effect> {
        self.gate.follow(settings);
        self.lock_key = settings.lock_key.as_ref().and_then(&keys_of);
        self.hotkeys = settings
            .hotkeys
            .iter()
            .filter_map(|hotkey| Some((keys_of(&hotkey.keys)?, hotkey.to)))
            .collect();
        let is_locked_for_good = self.is_locked && self.lock_key.is_none();
        if is_locked_for_good {
            self.is_locked = false;
            return vec![Effect::Locked(false)];
        }
        Vec::new()
    }

    pub fn altgr(&mut self, is_down: bool) {
        self.is_altgr_down = is_down;
    }

    pub fn knows_toggles(&mut self, toggles: Toggles) {
        self.toggles = toggles;
    }

    pub fn is_a_hotkey(&self, key: u16) -> bool {
        let pressed = self.pressed_with(key);
        self.hotkeys.iter().any(|(keys, _)| *keys == pressed)
    }

    pub fn is_ready(&mut self, computer: ComputerId) {
        self.ready.insert(computer);
    }

    pub fn is_gone(&mut self, computer: ComputerId) -> Vec<Effect> {
        self.ready.remove(&computer);
        self.come_home_unless_welcome()
    }

    pub fn everyone_is_gone(&mut self) -> Vec<Effect> {
        self.ready.clear();
        self.come_home_unless_welcome()
    }

    pub fn has_nothing_to_do_at(&mut self, place: (i32, i32)) -> bool {
        let next = || beyond_the_edge(&self.layout, self.own, place, |id| self.is_welcome(id));
        let has_nothing = !self.is_away() && next().is_none();
        if has_nothing {
            self.gate.leaves_the_edge();
        }
        has_nothing
    }

    pub fn moved(&mut self, moved: Moved) -> (Verdict, Vec<Effect>) {
        self.toggles = moved.toggles;
        if let Some(away_on) = self.away_on {
            let scale = micrometers_per_pixel(&self.layout, self.own, moved.from);
            let distance = |to: i32, from: i32| (f64::from(to - from) * scale).round() as i32;
            let step = ToOther::Move {
                right: distance(moved.to.0, moved.from.0),
                down: distance(moved.to.1, moved.from.1),
            };
            return (Verdict::Swallow, vec![Effect::Send(away_on, step)]);
        }
        let must_stay = self.is_locked || moved.is_held_by_a_program || !self.buttons.is_empty();
        if must_stay {
            return (Verdict::LetPass, Vec::new());
        }
        match beyond_the_edge(&self.layout, self.own, moved.to, |id| self.is_welcome(id)) {
            Some((to, at)) if self.gate.opens(moved.now) => (Verdict::Swallow, self.cross(to, at)),
            Some(_) => (Verdict::LetPass, Vec::new()),
            None => {
                self.gate.leaves_the_edge();
                (Verdict::LetPass, Vec::new())
            }
        }
    }

    pub fn button(&mut self, button: Button, is_down: bool) -> (Verdict, Vec<Effect>) {
        let was_down = if is_down {
            self.buttons.insert(button);
            true
        } else {
            self.buttons.remove(&button)
        };
        match self.away_on {
            Some(away_on) if was_down => (
                Verdict::Swallow,
                vec![Effect::Send(away_on, ToOther::Button { button, is_down })],
            ),
            Some(_) => (Verdict::Swallow, Vec::new()),
            None => (Verdict::LetPass, Vec::new()),
        }
    }

    pub fn wheel(&mut self, up: i32, right: i32) -> (Verdict, Vec<Effect>) {
        self.away_on
            .map_or((Verdict::LetPass, Vec::new()), |away_on| {
                let turn = ToOther::Wheel { up, right };
                (Verdict::Swallow, vec![Effect::Send(away_on, turn)])
            })
    }

    pub fn key(&mut self, stroke: Stroke) -> (Verdict, Vec<Effect>) {
        let is_same =
            |held: &Stroke| (held.key, held.is_extended) == (stroke.key, stroke.is_extended);
        let was_held = self.held.iter().any(is_same);
        if let Some((_, verdict)) = self.answered.filter(|(key, _)| *key == stroke.key) {
            if !stroke.is_down {
                self.answered = None;
            }
            return (verdict, Vec::new());
        }
        self.held.retain(|held| !is_same(held));
        let is_pressed = stroke.is_down && !was_held && !self.is_altgr_down;
        if let Some(pressed) = is_pressed.then(|| self.pressed_with(stroke.key)) {
            if self.lock_key == Some(pressed) {
                self.is_locked = !self.is_locked;
                let verdict = if self.is_away() {
                    Verdict::Swallow
                } else {
                    Verdict::LetPass
                };
                self.answered = Some((stroke.key, verdict));
                return (verdict, vec![Effect::Locked(self.is_locked)]);
            }
            let hotkey = self.hotkeys.iter().find(|(keys, _)| *keys == pressed);
            if let Some(to) = hotkey.map(|(_, to)| *to) {
                self.answered = Some((stroke.key, Verdict::Swallow));
                let mut effects = self.jump(to);
                effects.extend(self.keep_menus_closed(&stroke));
                return (Verdict::Swallow, effects);
            }
        }
        if stroke.is_down {
            self.held.push(stroke.clone());
        }
        match self.away_on {
            Some(away_on) if stroke.is_down || was_held => (
                Verdict::Swallow,
                vec![Effect::Send(away_on, ToOther::Key(stroke))],
            ),
            Some(_) => (Verdict::Swallow, Vec::new()),
            None => (Verdict::LetPass, Vec::new()),
        }
    }

    pub fn reached(
        &mut self,
        from: ComputerId,
        visit: u32,
        to: ComputerId,
        at: Spot,
    ) -> Vec<Effect> {
        let must_stay = self.is_locked || !self.buttons.is_empty();
        if self.away_on != Some(from) || self.visit != visit || must_stay {
            return Vec::new();
        }
        if to == self.own {
            return self.come_home((at.x, at.y));
        }
        if self.is_welcome(to) {
            return self.cross(to, at);
        }
        Vec::new()
    }

    fn keep_menus_closed(&self, stroke: &Stroke) -> Vec<Effect> {
        let Some(away_on) = self.away_on else {
            return vec![Effect::KeepMenusClosed];
        };
        let nothing = |is_down| {
            Effect::Send(
                away_on,
                ToOther::Key(Stroke {
                    key: KEY_THAT_DOES_NOTHING,
                    scan: 0,
                    is_extended: false,
                    is_down,
                    keyboard_layout: stroke.keyboard_layout,
                    text: None,
                }),
            )
        };
        vec![nothing(true), nothing(false)]
    }

    fn pressed_with(&self, key: u16) -> Keys {
        let is_held = |either: [u16; 2]| self.held.iter().any(|held| either.contains(&held.key));
        Keys {
            key,
            ctrl: is_held([0xA2, 0xA3]),
            alt: is_held([0xA4, 0xA5]),
            shift: is_held([0xA0, 0xA1]),
            win: is_held([0x5B, 0x5C]),
        }
    }

    fn jump(&mut self, to: Destination) -> Vec<Effect> {
        let from = self.pointer_is_on();
        let to = match to {
            Destination::Computer(computer) => Some(computer),
            Destination::Toward(side) => self
                .layout
                .touches()
                .iter()
                .find(|touch| touch.from == from && touch.side == side)
                .map(|touch| touch.to),
        };
        let Some(to) = to.filter(|to| *to != from && self.buttons.is_empty()) else {
            return Vec::new();
        };
        let Some((x, y)) = middle_of_the_first_monitor(&self.layout, to) else {
            return Vec::new();
        };
        if to == self.own {
            return self.come_home((x, y));
        }
        if !self.is_welcome(to) {
            return Vec::new();
        }
        self.cross(to, Spot { monitor: 1, x, y })
    }

    fn cross(&mut self, to: ComputerId, at: Spot) -> Vec<Effect> {
        let mut effects = Vec::new();
        let before = self.away_on.replace(to);
        self.visit = self.visit.wrapping_add(1);
        match before {
            Some(before) => {
                effects.extend([Effect::Send(before, ToOther::Leave), Effect::HidePointer])
            }
            None => {
                let releases = self
                    .held
                    .iter()
                    .rev()
                    .map(|held| Effect::ReleaseHere(up(held)));
                effects.extend(releases);
                effects.push(Effect::HidePointer);
                let middle = middle_of_the_first_monitor(&self.layout, self.own);
                effects.extend(middle.map(|(x, y)| Effect::PointTo { x, y }));
            }
        }
        effects.push(Effect::Send(
            to,
            ToOther::Enter {
                visit: self.visit,
                at,
                toggles: self.toggles,
            },
        ));
        self.held.retain(|held| MODIFIERS.contains(&held.key));
        let held = self.held.iter().cloned();
        effects.extend(held.map(|held| Effect::Send(to, ToOther::Key(held))));
        effects
    }

    fn come_home(&mut self, (x, y): (i32, i32)) -> Vec<Effect> {
        let Some(away_on) = self.away_on.take() else {
            return Vec::new();
        };
        let mut effects = vec![
            Effect::Send(away_on, ToOther::Leave),
            Effect::ShowPointer,
            Effect::PointTo { x, y },
        ];
        self.held.retain(|held| MODIFIERS.contains(&held.key));
        effects.extend(self.held.iter().cloned().map(Effect::PressHere));
        self.buttons.clear();
        effects
    }

    fn come_home_unless_welcome(&mut self) -> Vec<Effect> {
        match self.away_on {
            Some(away_on) if !self.is_welcome(away_on) => {
                let middle = middle_of_the_first_monitor(&self.layout, self.own);
                self.come_home(middle.unwrap_or_default())
            }
            _ => Vec::new(),
        }
    }

    fn is_welcome(&self, computer: ComputerId) -> bool {
        let is_left_out = self
            .layout
            .computers
            .get(&computer)
            .is_none_or(|placed| placed.is_left_out);
        self.ready.contains(&computer) && !is_left_out && self.layout.main == Some(self.own)
    }
}

fn up(stroke: &Stroke) -> Stroke {
    Stroke {
        is_down: false,
        text: None,
        ..stroke.clone()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::geometry::tests::{DESKTOP, LAPTOP, STUDIO, desk, monitor};

    const CTRL: u16 = 0xA2;

    fn sharing() -> MainSide {
        let mut main = MainSide::new(DESKTOP);
        main.arrange(desk());
        main.is_ready(LAPTOP);
        main
    }

    fn to(x: i32, y: i32) -> Moved {
        Moved {
            from: (x - 5, y),
            to: (x, y),
            is_held_by_a_program: false,
            toggles: Toggles::default(),
            now: 1_000,
        }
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

    fn sent(effects: &[Effect]) -> Vec<&ToOther> {
        let sent = effects.iter().filter_map(|effect| match effect {
            Effect::Send(_, message) => Some(message),
            _ => None,
        });
        sent.collect()
    }

    fn cross(main: &mut MainSide) -> Vec<Effect> {
        let (verdict, effects) = main.moved(to(5119, 1200));
        assert_eq!(verdict, Verdict::Swallow);
        effects
    }

    #[test]
    fn at_the_edge_the_pointer_goes_to_the_other_computer() {
        let mut main = sharing();
        assert_eq!(main.moved(to(3000, 700)), (Verdict::LetPass, Vec::new()));

        let effects = cross(&mut main);

        assert_eq!(main.pointer_is_on(), LAPTOP);
        assert!(effects.contains(&Effect::HidePointer));
        assert!(effects.contains(&Effect::PointTo { x: 1280, y: 720 }));
        assert!(matches!(sent(&effects)[..], [ToOther::Enter { .. }]));
    }

    #[test]
    fn everything_the_person_does_goes_there_while_the_pointer_is_away() {
        let mut main = sharing();
        cross(&mut main);

        let (verdict, effects) = main.moved(Moved {
            from: (1280, 720),
            to: (1290, 716),
            ..to(0, 0)
        });
        assert_eq!(verdict, Verdict::Swallow);
        assert_eq!(
            sent(&effects),
            [&ToOther::Move {
                right: 2734,
                down: -1094
            }]
        );
        assert_eq!(main.wheel(120, 0).0, Verdict::Swallow);
        assert_eq!(main.button(Button::Left, true).0, Verdict::Swallow);
        assert_eq!(main.key(stroke(65, true)).0, Verdict::Swallow);
    }

    #[test]
    fn nothing_crosses_that_should_stay() {
        let mut dragging = sharing();
        dragging.button(Button::Left, true);
        assert_eq!(dragging.moved(to(5119, 1200)).0, Verdict::LetPass);
        dragging.button(Button::Left, false);
        assert_eq!(dragging.moved(to(5119, 1200)).0, Verdict::Swallow);

        let mut playing = sharing();
        let held = Moved {
            is_held_by_a_program: true,
            ..to(5119, 1200)
        };
        assert_eq!(playing.moved(held).0, Verdict::LetPass);

        let mut alone = MainSide::new(DESKTOP);
        alone.arrange(desk());
        assert_eq!(alone.moved(to(5119, 1200)).0, Verdict::LetPass);

        let mut left_out = desk();
        left_out.leave_out(LAPTOP, true).unwrap();
        let mut apart = sharing();
        apart.arrange(left_out);
        assert_eq!(apart.moved(to(5119, 1200)).0, Verdict::LetPass);

        let mut other_main = desk();
        other_main.choose_main(LAPTOP).unwrap();
        let mut not_main = sharing();
        not_main.arrange(other_main);
        assert_eq!(not_main.moved(to(5119, 1200)).0, Verdict::LetPass);
    }

    #[test]
    fn keys_that_are_held_while_crossing_are_never_left_down() {
        let mut main = sharing();
        main.key(stroke(CTRL, true));
        main.key(stroke(65, true));

        let effects = cross(&mut main);
        let released: Vec<_> = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::ReleaseHere(stroke) => Some(stroke.key),
                _ => None,
            })
            .collect();
        assert_eq!(released, [65, CTRL]);
        assert!(sent(&effects).contains(&&ToOther::Key(stroke(CTRL, true))));
        assert!(!sent(&effects).contains(&&ToOther::Key(stroke(65, true))));

        assert!(main.key(stroke(65, false)).1.is_empty());

        let home = Spot {
            monitor: 2,
            x: 5117,
            y: 1200,
        };
        let effects = main.reached(LAPTOP, 1, DESKTOP, home);
        assert!(effects.contains(&Effect::PressHere(stroke(CTRL, true))));
        assert!(sent(&effects).contains(&&ToOther::Leave));
        assert_eq!(main.key(stroke(CTRL, false)).0, Verdict::LetPass);
    }

    #[test]
    fn it_comes_home_where_it_left_the_other_computer() {
        let mut main = sharing();
        cross(&mut main);
        let home = Spot {
            monitor: 2,
            x: 5117,
            y: 1000,
        };

        assert!(main.reached(STUDIO, 1, DESKTOP, home).is_empty());
        let effects = main.reached(LAPTOP, 1, DESKTOP, home);

        assert_eq!(main.pointer_is_on(), DESKTOP);
        assert!(effects.contains(&Effect::ShowPointer));
        assert!(effects.contains(&Effect::PointTo { x: 5117, y: 1000 }));
        assert_eq!(main.key(stroke(65, true)).0, Verdict::LetPass);
    }

    #[test]
    fn it_comes_to_the_middle_when_the_other_computer_is_lost() {
        let mut main = sharing();
        cross(&mut main);
        main.button(Button::Left, true);

        let effects = main.is_gone(LAPTOP);

        assert_eq!(main.pointer_is_on(), DESKTOP);
        assert!(effects.contains(&Effect::PointTo { x: 1280, y: 720 }));
        assert_eq!(main.moved(to(5119, 1200)).0, Verdict::LetPass);
        assert!(main.is_gone(LAPTOP).is_empty());
    }

    #[test]
    fn it_goes_on_to_a_third_computer_without_coming_home() {
        let mut layout = desk();
        layout.put_in(
            STUDIO,
            "studio".parse().unwrap(),
            vec![monitor(1, 0, (1920, 1080), (0, 530, 300))],
        );
        let mut main = sharing();
        main.arrange(layout);
        main.is_ready(STUDIO);
        cross(&mut main);
        let there = Spot {
            monitor: 1,
            x: 2,
            y: 500,
        };

        let effects = main.reached(LAPTOP, 1, STUDIO, there);

        assert_eq!(main.pointer_is_on(), STUDIO);
        assert_eq!(effects[0], Effect::Send(LAPTOP, ToOther::Leave));
        assert_eq!(effects[1], Effect::HidePointer);
        assert!(matches!(
            effects[2],
            Effect::Send(STUDIO, ToOther::Enter { .. })
        ));
    }

    #[test]
    fn a_drag_on_the_other_computer_stays_there() {
        let mut main = sharing();
        cross(&mut main);
        main.button(Button::Left, true);
        let home = Spot {
            monitor: 2,
            x: 5117,
            y: 1000,
        };

        assert!(main.reached(LAPTOP, 1, DESKTOP, home).is_empty());
        main.button(Button::Left, false);
        assert!(!main.reached(LAPTOP, 1, DESKTOP, home).is_empty());
    }

    #[test]
    fn an_answer_from_an_earlier_visit_does_not_pull_the_pointer_back() {
        let mut main = sharing();
        cross(&mut main);
        let home = Spot {
            monitor: 2,
            x: 5117,
            y: 1000,
        };
        main.reached(LAPTOP, 1, DESKTOP, home);
        cross(&mut main);

        assert!(main.reached(LAPTOP, 1, DESKTOP, home).is_empty());
        assert!(!main.reached(LAPTOP, 2, DESKTOP, home).is_empty());
    }

    #[test]
    fn a_key_whose_release_was_never_seen_does_not_go_along() {
        let mut main = sharing();
        main.key(stroke(0x5B, true));
        main.button(Button::Left, true);

        main.forget_what_is_up(|_| false);
        let effects = cross(&mut main);

        assert!(matches!(sent(&effects)[..], [ToOther::Enter { .. }]));
    }

    #[test]
    fn a_locked_screen_brings_the_pointer_home_and_forgets_all_keys() {
        let mut main = sharing();
        cross(&mut main);
        main.key(stroke(0x5B, true));

        let effects = main.lose_the_desktop();

        assert_eq!(main.pointer_is_on(), DESKTOP);
        let presses = |effect: &&Effect| matches!(effect, Effect::PressHere(_));
        assert_eq!(effects.iter().filter(presses).count(), 0);
        assert!(!main.holds_anything());
    }

    fn keys(written: &str) -> KeyCombination {
        written.parse().unwrap()
    }

    fn simple(keys: &KeyCombination) -> Option<Keys> {
        let has = |modifier| keys.modifiers.contains(&modifier);
        Some(Keys {
            key: match keys.key {
                seam_core::Key::ScrollLock => 0x91,
                _ => 65,
            },
            ctrl: has(seam_core::Modifier::Ctrl),
            alt: has(seam_core::Modifier::Alt),
            shift: has(seam_core::Modifier::Shift),
            win: has(seam_core::Modifier::Win),
        })
    }

    #[test]
    fn the_lock_key_keeps_the_pointer_where_it_is_on_both_sides() {
        let mut main = sharing();
        main.follow(&CrossingSettings::default(), simple);
        let press = |main: &mut MainSide| {
            let pressed = main.key(stroke(0x91, true));
            main.key(stroke(0x91, false));
            pressed
        };

        assert_eq!(press(&mut main).1, [Effect::Locked(true)]);
        assert_eq!(main.moved(to(5119, 1200)).0, Verdict::LetPass);
        assert_eq!(press(&mut main).1, [Effect::Locked(false)]);
        cross(&mut main);

        let (verdict, effects) = press(&mut main);
        assert_eq!(
            (verdict, &effects[..]),
            (Verdict::Swallow, &[Effect::Locked(true)][..])
        );
        let home = Spot {
            monitor: 2,
            x: 5117,
            y: 1000,
        };
        assert!(main.reached(LAPTOP, 1, DESKTOP, home).is_empty());
        press(&mut main);
        assert!(!main.reached(LAPTOP, 1, DESKTOP, home).is_empty());
    }

    #[test]
    fn a_hotkey_jumps_to_a_computer_and_back_without_typing_anything() {
        let mut main = sharing();
        let mut settings = CrossingSettings::default();
        let right = Destination::Toward(seam_core::Side::Right);
        settings.set_hotkey(keys("ctrl+a"), Some(right)).unwrap();
        let home = Destination::Computer(DESKTOP);
        settings.set_hotkey(keys("alt+a"), Some(home)).unwrap();
        main.follow(&settings, simple);

        assert_eq!(main.key(stroke(65, true)).0, Verdict::LetPass);
        main.key(stroke(65, false));
        main.key(stroke(CTRL, true));
        let (verdict, effects) = main.key(stroke(65, true));
        assert_eq!(verdict, Verdict::Swallow);
        assert_eq!(main.pointer_is_on(), LAPTOP);
        assert!(!sent(&effects).contains(&&ToOther::Key(stroke(65, true))));
        assert_eq!(main.key(stroke(65, false)), (Verdict::Swallow, Vec::new()));
        assert_eq!(main.key(stroke(65, true)).0, Verdict::Swallow);
        assert_eq!(main.pointer_is_on(), LAPTOP);
        main.key(stroke(65, false));
        main.key(stroke(CTRL, false));

        main.key(stroke(0xA4, true));
        main.key(stroke(65, true));
        assert_eq!(main.pointer_is_on(), DESKTOP);
        assert_eq!(main.key(stroke(65, false)).0, Verdict::Swallow);
    }

    #[test]
    fn with_a_delay_the_pointer_waits_at_the_edge() {
        let mut main = sharing();
        let mut settings = CrossingSettings::default();
        settings.wait(300).unwrap();
        main.follow(&settings, simple);
        let at = |now| Moved {
            now,
            ..to(5119, 1200)
        };

        assert_eq!(main.moved(at(1_000)).0, Verdict::LetPass);
        assert_eq!(main.moved(at(1_200)).0, Verdict::LetPass);
        assert_eq!(main.moved(at(1_300)).0, Verdict::Swallow);
    }

    #[test]
    fn holding_a_key_acts_once() {
        let mut main = sharing();
        main.is_ready(STUDIO);
        let mut settings = CrossingSettings::default();
        let right = Destination::Toward(seam_core::Side::Right);
        settings.set_hotkey(keys("ctrl+a"), Some(right)).unwrap();
        main.follow(&settings, simple);

        assert_eq!(main.key(stroke(0x91, true)).1, [Effect::Locked(true)]);
        assert!(main.key(stroke(0x91, true)).1.is_empty());
        main.key(stroke(0x91, false));
        assert_eq!(main.key(stroke(0x91, true)).1, [Effect::Locked(false)]);
        main.key(stroke(0x91, false));

        main.key(stroke(CTRL, true));
        main.key(stroke(65, true));
        for _ in 0..3 {
            assert_eq!(main.key(stroke(65, true)), (Verdict::Swallow, Vec::new()));
        }
        assert_eq!(main.pointer_is_on(), LAPTOP);
    }

    #[test]
    fn altgr_types_and_never_crosses() {
        let mut main = sharing();
        let mut settings = CrossingSettings::default();
        let right = Destination::Toward(seam_core::Side::Right);
        settings.set_hotkey(keys("alt+a"), Some(right)).unwrap();
        main.follow(&settings, simple);

        main.altgr(true);
        main.key(stroke(0xA5, true));
        assert_eq!(main.key(stroke(65, true)).0, Verdict::LetPass);
        main.key(stroke(65, false));
        main.altgr(false);
        main.key(stroke(0xA5, false));
        main.key(stroke(0xA5, true));
        assert_eq!(main.key(stroke(65, true)).0, Verdict::Swallow);
        assert_eq!(main.pointer_is_on(), LAPTOP);
    }

    #[test]
    fn taking_the_lock_key_away_unlocks_and_says_so() {
        let mut main = sharing();
        main.follow(&CrossingSettings::default(), simple);
        main.key(stroke(0x91, true));
        let none = CrossingSettings {
            lock_key: None,
            ..Default::default()
        };

        assert_eq!(main.follow(&none, simple), [Effect::Locked(false)]);
    }

    #[test]
    fn a_release_that_was_lost_with_the_desktop_is_forgotten() {
        let mut main = sharing();
        main.follow(&CrossingSettings::default(), simple);
        main.key(stroke(0x91, true));
        main.lose_the_desktop();

        assert_eq!(main.key(stroke(0x91, true)).1, [Effect::Locked(false)]);
    }

    #[test]
    fn a_modifier_that_a_hotkey_left_down_opens_no_menu() {
        let mut main = sharing();
        let mut settings = CrossingSettings::default();
        let to = |id| Some(Destination::Computer(id));
        settings.set_hotkey(keys("alt+a"), to(LAPTOP)).unwrap();
        main.follow(&settings, simple);
        main.key(stroke(0xA4, true));

        let (_, effects) = main.key(stroke(65, true));
        let last = sent(&effects).last().copied().cloned();
        let does_nothing = |message: Option<ToOther>| matches!(message, Some(ToOther::Key(stroke)) if stroke.key == KEY_THAT_DOES_NOTHING);
        assert!(does_nothing(last));
        main.key(stroke(65, false));

        let (_, effects) = main.key(stroke(65, true));
        assert!(does_nothing(sent(&effects).last().copied().cloned()));
    }
}
