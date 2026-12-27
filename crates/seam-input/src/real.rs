use std::{io, time::Duration};

use seam_core::RealAct;
use thiserror::Error;
use tokio::{
    sync::Mutex,
    time::{Instant, sleep, timeout_at},
};

use crate::plan::{PlanError, Unit, units_of};

const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(50);
const PAUSE_BETWEEN_UNITS: Duration = Duration::from_millis(5);

pub trait Hands: Send + Sync {
    fn may_reach(&self, unit: &Unit) -> Result<(), String>;
    fn focused_window(&self) -> usize;
    fn person_holds_something(&self) -> bool;
    fn send(&self, unit: &Unit) -> io::Result<()>;
}

pub trait Person: Send + Sync {
    fn idle(&self) -> Duration;
    fn last_input(&self) -> u64;
}

pub struct Rules<'a> {
    pub idle_time: Duration,
    pub wait: Duration,
    pub is_still_allowed: &'a (dyn Fn() -> bool + Send + Sync),
}

#[derive(Debug, Error)]
pub enum Trouble {
    #[error("the person is active")]
    PersonActive,
    #[error("the person took over")]
    PersonTookOver,
    #[error("another agent uses the mouse and keyboard")]
    AnotherAgent,
    #[error("it is not allowed any more")]
    NotAllowed,
    #[error("the focus moved to another window")]
    FocusMoved,
    #[error("{0}")]
    OutOfReach(String),
    #[error("{0}, and part of it had already happened. Look before you go on")]
    HalfDone(Box<Trouble>),
    #[error(transparent)]
    Plan(#[from] PlanError),
    #[error("Windows did not take the input: {0}")]
    Windows(#[from] io::Error),
}

pub struct RealInput<H, P> {
    hands: H,
    person: P,
    turn: Mutex<()>,
}

impl<H: Hands, P: Person> RealInput<H, P> {
    pub fn new(hands: H, person: P) -> Self {
        Self {
            hands,
            person,
            turn: Mutex::new(()),
        }
    }

    pub async fn perform(&self, act: RealAct, rules: Rules<'_>) -> Result<(), Trouble> {
        let units = units_of(act)?;
        let deadline = Instant::now() + rules.wait;
        loop {
            self.wait_until_idle(rules.idle_time, deadline).await?;
            let _turn = timeout_at(deadline, self.turn.lock())
                .await
                .map_err(|_| Trouble::AnotherAgent)?;
            let before = self.person.last_input();
            if !self.is_person_active(rules.idle_time) {
                return self.send_all(&units, before, rules.is_still_allowed).await;
            }
        }
    }

    async fn wait_until_idle(&self, idle_time: Duration, deadline: Instant) -> Result<(), Trouble> {
        while self.is_person_active(idle_time) {
            if Instant::now() >= deadline {
                return Err(Trouble::PersonActive);
            }
            sleep(PAUSE_BETWEEN_LOOKS).await;
        }
        Ok(())
    }

    async fn send_all(
        &self,
        units: &[Unit],
        before: u64,
        is_still_allowed: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<(), Trouble> {
        let focus = self.hands.focused_window();
        for (index, unit) in units.iter().enumerate() {
            if index > 0 {
                sleep(PAUSE_BETWEEN_UNITS).await;
            }
            self.send_one(unit, before, focus, is_still_allowed)
                .map_err(|trouble| match trouble {
                    trouble if index == 0 => trouble,
                    Trouble::PersonTookOver => Trouble::PersonTookOver,
                    trouble => Trouble::HalfDone(Box::new(trouble)),
                })?;
        }
        Ok(())
    }

    fn send_one(
        &self,
        unit: &Unit,
        before: u64,
        focus: usize,
        is_still_allowed: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<(), Trouble> {
        if self.person.last_input() != before {
            return Err(Trouble::PersonTookOver);
        }
        if !is_still_allowed() {
            return Err(Trouble::NotAllowed);
        }
        if matches!(unit, Unit::Write(_)) && self.hands.focused_window() != focus {
            return Err(Trouble::FocusMoved);
        }
        self.hands.may_reach(unit).map_err(Trouble::OutOfReach)?;
        self.hands.send(unit)?;
        Ok(())
    }

    fn is_person_active(&self, idle_time: Duration) -> bool {
        self.person.idle() < idle_time || self.hands.person_holds_something()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc, Mutex as StdMutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    };

    use super::*;

    const IDLE_TIME: Duration = Duration::from_secs(3);
    const LONG_TEXT: &str = "a text that takes many units to type, so that something can happen";

    #[derive(Clone)]
    struct Room {
        sent: Arc<StdMutex<Vec<Unit>>>,
        clock: Instant,
        last_input: Arc<AtomicU64>,
        touches_after: Arc<AtomicUsize>,
        is_holding: Arc<AtomicBool>,
        is_allowed: Arc<AtomicBool>,
        focus: Arc<AtomicUsize>,
        focus_moves_after: Arc<AtomicUsize>,
        touches_while_looking: Arc<AtomicBool>,
    }

    impl Room {
        fn with_person_idle_for(idle: Duration) -> Self {
            let clock = Instant::now();
            Self {
                sent: Arc::default(),
                clock,
                last_input: Arc::new(AtomicU64::new(LONG_AGO - as_ticks(idle))),
                touches_after: Arc::new(AtomicUsize::new(usize::MAX)),
                is_holding: Arc::default(),
                is_allowed: Arc::new(AtomicBool::new(true)),
                focus: Arc::default(),
                focus_moves_after: Arc::new(AtomicUsize::new(usize::MAX)),
                touches_while_looking: Arc::default(),
            }
        }

        fn now(&self) -> u64 {
            LONG_AGO + as_ticks(self.clock.elapsed())
        }

        fn touch(&self) {
            self.last_input.store(self.now().max(1), Ordering::Relaxed);
        }

        fn typed(&self) -> String {
            let sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
            sent.iter()
                .map(|unit| match unit {
                    Unit::Write(text) => text.as_str(),
                    _ => "?",
                })
                .collect()
        }

        async fn type_text(&self, wait: Duration) -> Result<(), Trouble> {
            let real = RealInput::new(self.clone(), self.clone());
            self.type_with(&real, wait).await
        }

        async fn type_with(
            &self,
            real: &RealInput<Self, Self>,
            wait: Duration,
        ) -> Result<(), Trouble> {
            let text = LONG_TEXT.to_owned();
            let is_still_allowed = || self.is_allowed.load(Ordering::Relaxed);
            let rules = Rules {
                idle_time: IDLE_TIME,
                wait,
                is_still_allowed: &is_still_allowed,
            };
            real.perform(RealAct::Type { text }, rules).await
        }
    }

    const LONG_AGO: u64 = 1_000_000;

    fn as_ticks(time: Duration) -> u64 {
        u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
    }

    impl Hands for Room {
        fn may_reach(&self, _: &Unit) -> Result<(), String> {
            Ok(())
        }

        fn focused_window(&self) -> usize {
            self.focus.load(Ordering::Relaxed)
        }

        fn person_holds_something(&self) -> bool {
            if self.touches_while_looking.swap(false, Ordering::Relaxed) {
                self.touch();
            }
            self.is_holding.load(Ordering::Relaxed)
        }

        fn send(&self, unit: &Unit) -> io::Result<()> {
            let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
            sent.push(unit.clone());
            if sent.len() == self.touches_after.load(Ordering::Relaxed) {
                self.touch();
            }
            if sent.len() == self.focus_moves_after.load(Ordering::Relaxed) {
                self.focus.store(1, Ordering::Relaxed);
            }
            Ok(())
        }
    }

    impl Person for Room {
        fn idle(&self) -> Duration {
            let last = self.last_input.load(Ordering::Relaxed);
            Duration::from_millis(self.now().saturating_sub(last))
        }

        fn last_input(&self) -> u64 {
            self.last_input.load(Ordering::Relaxed)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_idle_person_is_not_waited_for() {
        let room = Room::with_person_idle_for(IDLE_TIME);

        room.type_text(Duration::ZERO).await.ok();

        assert_eq!(room.typed(), LONG_TEXT);
    }

    #[tokio::test(start_paused = true)]
    async fn an_active_person_makes_it_fail_at_once_without_waiting() {
        let room = Room::with_person_idle_for(Duration::ZERO);

        let result = room.type_text(Duration::ZERO).await;

        assert!(matches!(result, Err(Trouble::PersonActive)), "{result:?}");
        assert_eq!(room.typed(), "");
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_ends_when_the_person_has_been_idle_long_enough() {
        let room = Room::with_person_idle_for(Duration::from_secs(1));

        let result = room.type_text(Duration::from_secs(10)).await;

        assert!(result.is_ok(), "{result:?}");
        assert!(room.clock.elapsed() >= Duration::from_secs(2));
        assert_eq!(room.typed(), LONG_TEXT);
    }

    #[tokio::test(start_paused = true)]
    async fn a_person_who_holds_a_button_still_is_active() {
        let room = Room::with_person_idle_for(IDLE_TIME * 10);
        room.is_holding.store(true, Ordering::Relaxed);

        let result = room.type_text(Duration::from_secs(1)).await;

        assert!(matches!(result, Err(Trouble::PersonActive)), "{result:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_person_stops_an_agent_in_the_middle() {
        let room = Room::with_person_idle_for(IDLE_TIME);
        room.touches_after.store(3, Ordering::Relaxed);

        let result = room.type_text(Duration::ZERO).await;

        assert!(matches!(result, Err(Trouble::PersonTookOver)), "{result:?}");
        assert_eq!(room.typed(), LONG_TEXT[..24]);
        sleep(Duration::from_secs(60)).await;
        assert_eq!(room.typed(), LONG_TEXT[..24]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_agent_that_gives_up_leaves_nothing_behind() {
        let room = Room::with_person_idle_for(Duration::ZERO);

        let gave_up = tokio::time::timeout(
            Duration::from_secs(1),
            room.type_text(Duration::from_secs(30)),
        )
        .await;
        sleep(Duration::from_secs(60)).await;

        assert!(gave_up.is_err());
        assert_eq!(room.typed(), "");
    }

    #[tokio::test(start_paused = true)]
    async fn a_permission_taken_back_while_waiting_counts() {
        let room = Room::with_person_idle_for(Duration::ZERO);
        let taken_back = async {
            sleep(Duration::from_secs(1)).await;
            room.is_allowed.store(false, Ordering::Relaxed);
        };

        let (result, ()) = tokio::join!(room.type_text(Duration::from_secs(30)), taken_back);

        assert!(matches!(result, Err(Trouble::NotAllowed)), "{result:?}");
        assert_eq!(room.typed(), "");
    }

    #[tokio::test(start_paused = true)]
    async fn a_key_pressed_during_the_last_look_is_noticed() {
        let room = Room::with_person_idle_for(IDLE_TIME);
        room.touches_while_looking.store(true, Ordering::Relaxed);

        let result = room.type_text(Duration::ZERO).await;

        assert!(result.is_err());
        assert_eq!(room.typed(), "");
    }

    #[tokio::test(start_paused = true)]
    async fn typing_stops_when_the_focus_moves() {
        let room = Room::with_person_idle_for(IDLE_TIME);
        room.focus_moves_after.store(2, Ordering::Relaxed);

        let trouble = room
            .type_text(Duration::ZERO)
            .await
            .map_err(|it| it.to_string());

        assert_eq!(
            trouble,
            Err(
                "the focus moved to another window, and part of it had already happened. \
                 Look before you go on"
                    .to_owned()
            )
        );
        assert_eq!(room.typed(), LONG_TEXT[..16]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_agent_that_waits_for_the_person_does_not_hide_that_they_are_active() {
        let room = Room::with_person_idle_for(Duration::ZERO);
        let real = RealInput::new(room.clone(), room.clone());

        let (_, impatient) = tokio::join!(
            room.type_with(&real, Duration::from_secs(1)),
            room.type_with(&real, Duration::ZERO),
        );

        assert!(
            matches!(impatient, Err(Trouble::PersonActive)),
            "{impatient:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn two_agents_take_turns() {
        let room = Room::with_person_idle_for(IDLE_TIME);
        let real = RealInput::new(room.clone(), room.clone());

        let (first, second, impatient) = tokio::join!(
            room.type_with(&real, Duration::ZERO),
            room.type_with(&real, Duration::from_secs(10)),
            room.type_with(&real, Duration::ZERO),
        );

        assert!(first.is_ok() && second.is_ok(), "{first:?} {second:?}");
        assert!(
            matches!(impatient, Err(Trouble::AnotherAgent)),
            "{impatient:?}"
        );
        assert_eq!(room.typed(), LONG_TEXT.repeat(2));
    }
}
