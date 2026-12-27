use std::{io, time::Duration};

use seam_core::RealAct;
use thiserror::Error;
use tokio::{
    sync::Mutex,
    time::{Instant, sleep, timeout_at},
};

use crate::plan::{PlanError, Unit, units_of};

const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(50);
const PAUSE_BETWEEN_UNITS: Duration = Duration::from_millis(15);

pub trait Hands: Send + Sync {
    fn may_reach(&self, unit: &Unit) -> Result<(), String>;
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
    #[error("{0}")]
    OutOfReach(String),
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
        let _turn = timeout_at(deadline, self.turn.lock())
            .await
            .map_err(|_| Trouble::AnotherAgent)?;
        while self.is_person_active(rules.idle_time) {
            if Instant::now() >= deadline {
                return Err(Trouble::PersonActive);
            }
            sleep(PAUSE_BETWEEN_LOOKS).await;
        }

        let before = self.person.last_input();
        for (index, unit) in units.iter().enumerate() {
            if index > 0 {
                sleep(PAUSE_BETWEEN_UNITS).await;
            }
            if self.person.last_input() != before {
                return Err(Trouble::PersonTookOver);
            }
            if !(rules.is_still_allowed)() {
                return Err(Trouble::NotAllowed);
            }
            self.hands.may_reach(unit).map_err(Trouble::OutOfReach)?;
            self.hands.send(unit)?;
        }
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

        fn person_holds_something(&self) -> bool {
            self.is_holding.load(Ordering::Relaxed)
        }

        fn send(&self, unit: &Unit) -> io::Result<()> {
            let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
            sent.push(unit.clone());
            if sent.len() == self.touches_after.load(Ordering::Relaxed) {
                self.touch();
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
