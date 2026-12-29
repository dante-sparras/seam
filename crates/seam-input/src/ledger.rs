use std::{collections::VecDeque, time::Duration};

pub type Tick = u64;

const TIME_TO_BE_HEARD: Tick = 300;
const SAME_INPUT: Tick = 100;
const MEMORY: Tick = 5_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Person,
    Agent,
}

#[derive(Debug)]
pub struct Ledger {
    last_of_the_person: Tick,
    heard: VecDeque<Tick>,
    counted: VecDeque<Tick>,
    agents_acting: usize,
    last_act_ended: Option<Tick>,
    is_at_another_computer: bool,
}

impl Ledger {
    pub fn starting_at(last_input: Tick) -> Self {
        Self {
            last_of_the_person: last_input,
            heard: VecDeque::from([last_input]),
            counted: VecDeque::new(),
            agents_acting: 0,
            last_act_ended: None,
            is_at_another_computer: false,
        }
    }

    pub fn hear(&mut self, source: Source, now: Tick) {
        if source == Source::Person && !self.is_at_another_computer {
            self.last_of_the_person = self.last_of_the_person.max(now);
        }
        if self.heard.back().is_none_or(|last| now >= last + 10) {
            self.heard.push_back(now);
        }
        self.forget_before(now.saturating_sub(MEMORY));
    }

    pub fn windows_counted(&mut self, input: Tick, now: Tick) {
        if self.counted.back().is_none_or(|last| input > *last) && !self.is_acting(input) {
            self.counted.push_back(input);
        }
        while let Some(input) = self.counted.front().copied() {
            if now < input + TIME_TO_BE_HEARD {
                break;
            }
            self.counted.pop_front();
            if !self.was_heard(input) && !self.is_at_another_computer {
                self.last_of_the_person = self.last_of_the_person.max(input);
            }
        }
    }

    pub fn is_at_another_computer(&mut self, is_away: bool) {
        self.is_at_another_computer = is_away;
    }

    pub fn act_starts(&mut self) {
        self.agents_acting += 1;
    }

    pub fn act_ends(&mut self, now: Tick) {
        self.agents_acting = self.agents_acting.saturating_sub(1);
        self.last_act_ended = Some(now);
    }

    pub fn last_of_the_person(&self) -> Tick {
        self.last_of_the_person
    }

    pub fn idle(&self, now: Tick) -> Duration {
        Duration::from_millis(now.saturating_sub(self.last_of_the_person))
    }

    fn is_acting(&self, input: Tick) -> bool {
        let just_ended = self
            .last_act_ended
            .is_some_and(|ended| input <= ended + TIME_TO_BE_HEARD);
        self.agents_acting > 0 || just_ended
    }

    fn was_heard(&self, input: Tick) -> bool {
        let same = input.saturating_sub(SAME_INPUT)..=input + SAME_INPUT;
        self.heard.iter().any(|heard| same.contains(heard))
    }

    fn forget_before(&mut self, tick: Tick) {
        while self.heard.front().is_some_and(|heard| *heard < tick) {
            self.heard.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Tick = 100_000;

    fn idle_since_long_ago() -> Ledger {
        Ledger::starting_at(START - 90_000)
    }

    fn idle_seconds(ledger: &Ledger, now: Tick) -> u64 {
        ledger.idle(now).as_secs()
    }

    #[test]
    fn a_touch_that_never_stops_keeps_the_person_active() {
        let mut ledger = idle_since_long_ago();

        for now in (START..START + 10_000).step_by(100) {
            ledger.windows_counted(now, now);
        }

        assert_eq!(idle_seconds(&ledger, START + 10_000), 0);
    }

    #[test]
    fn an_agent_after_the_person_does_not_erase_the_person() {
        let mut ledger = idle_since_long_ago();

        ledger.windows_counted(START, START);
        ledger.hear(Source::Agent, START + 500);
        ledger.windows_counted(START + 500, START + 600);
        ledger.windows_counted(START + 500, START + 2_000);

        assert_eq!(ledger.idle(START + 2_000), Duration::from_millis(2_000));
    }

    #[test]
    fn marked_input_of_an_agent_does_not_count() {
        let mut ledger = idle_since_long_ago();

        for now in (START..START + 5_000).step_by(50) {
            ledger.hear(Source::Agent, now + 5);
            ledger.windows_counted(now, now + 5);
        }

        assert_eq!(idle_seconds(&ledger, START + 5_000), 95);
    }

    #[test]
    fn unmarked_input_while_an_agent_acts_does_not_count() {
        let mut ledger = idle_since_long_ago();

        ledger.act_starts();
        ledger.windows_counted(START, START + 10);
        ledger.act_ends(START + 20);
        ledger.windows_counted(START + 100, START + 110);
        ledger.windows_counted(START + 100, START + 1_000);

        assert_eq!(idle_seconds(&ledger, START + 1_000), 91);
    }

    #[test]
    fn the_person_still_counts_while_an_agent_acts() {
        let mut ledger = idle_since_long_ago();

        ledger.act_starts();
        ledger.hear(Source::Person, START);

        assert_eq!(idle_seconds(&ledger, START), 0);
    }

    #[test]
    fn what_the_person_does_on_another_computer_does_not_count_here() {
        let mut ledger = idle_since_long_ago();

        ledger.is_at_another_computer(true);
        for now in (START..START + 5_000).step_by(50) {
            ledger.hear(Source::Person, now);
            ledger.windows_counted(now, now);
        }
        assert_eq!(idle_seconds(&ledger, START + 5_000), 95);

        ledger.is_at_another_computer(false);
        ledger.hear(Source::Person, START + 6_000);
        assert_eq!(idle_seconds(&ledger, START + 6_000), 0);
    }
}
