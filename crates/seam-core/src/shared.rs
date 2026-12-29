use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::{ComputerId, CrossingSettings, Layout};

const A_DAY: u64 = 24 * 60 * 60 * 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Version {
    person_changed_it_at: u64,
    by: ComputerId,
    described_again: u64,
    described_by: ComputerId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shared {
    version: Version,
    #[serde(default)]
    pub is_on: bool,
    #[serde(default)]
    pub crossing: CrossingSettings,
    pub layout: Layout,
}

impl Shared {
    pub fn first(by: ComputerId) -> Self {
        Self {
            version: Version {
                person_changed_it_at: 0,
                by,
                described_again: 0,
                described_by: by,
            },
            is_on: false,
            crossing: CrossingSettings::default(),
            layout: Layout::default(),
        }
    }

    pub fn person_changed_it(&mut self, by: ComputerId, milliseconds_since_1970: u64) {
        let after = self.version.person_changed_it_at.saturating_add(1);
        self.version = Version {
            person_changed_it_at: milliseconds_since_1970.max(after),
            by,
            described_again: 0,
            described_by: by,
        };
    }

    pub fn computer_described_itself(&mut self, by: ComputerId) {
        self.version.described_again = self.version.described_again.saturating_add(1);
        self.version.described_by = by;
    }

    pub fn wins_over(&self, other: &Self) -> bool {
        let as_text = |shared: &Self| {
            let chosen = (shared.is_on, &shared.crossing, &shared.layout);
            serde_json::to_string(&chosen).unwrap_or_default()
        };
        match self.version.cmp(&other.version) {
            Ordering::Greater => true,
            Ordering::Less => false,
            Ordering::Equal => as_text(self) > as_text(other),
        }
    }

    pub fn is_from_the_future(&self, milliseconds_since_1970: u64) -> bool {
        self.version.person_changed_it_at > milliseconds_since_1970.saturating_add(A_DAY)
            || self.version.described_again == u64::MAX
    }

    pub fn is_sound(&self) -> bool {
        self.layout.is_sound() && self.crossing.is_sound()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: ComputerId = ComputerId::from_bytes([1; 32]);
    const LAPTOP: ComputerId = ComputerId::from_bytes([2; 32]);

    #[test]
    fn what_the_person_changed_last_wins() {
        let mut desktop = Shared::first(DESKTOP);
        let mut laptop = desktop.clone();
        laptop.person_changed_it(LAPTOP, 1_000);
        desktop.person_changed_it(DESKTOP, 2_000);

        assert!(desktop.wins_over(&laptop));
        assert!(!laptop.wins_over(&desktop));
    }

    #[test]
    fn a_new_computer_that_describes_itself_does_not_undo_what_the_person_chose() {
        let mut chosen = Shared::first(DESKTOP);
        chosen.person_changed_it(DESKTOP, 1_000_000);
        let mut new = Shared::first(LAPTOP);
        for _ in 0..50 {
            new.computer_described_itself(LAPTOP);
        }

        assert!(chosen.wins_over(&new));
    }

    #[test]
    fn a_change_wins_over_what_it_was_based_on_even_when_the_clock_runs_late() {
        let mut ahead = Shared::first(DESKTOP);
        ahead.person_changed_it(DESKTOP, 9_000);
        let mut next = ahead.clone();
        next.person_changed_it(LAPTOP, 10);

        assert!(next.wins_over(&ahead));
    }

    #[test]
    fn two_computers_agree_on_the_winner_of_a_tie() {
        let mut one = Shared::first(DESKTOP);
        one.person_changed_it(DESKTOP, 5);
        let mut other = Shared::first(LAPTOP);
        other.person_changed_it(LAPTOP, 5);

        assert_ne!(one.wins_over(&other), other.wins_over(&one));
        assert!(!one.wins_over(&one.clone()));
    }

    #[test]
    fn a_change_from_the_far_future_is_seen_as_such() {
        let mut shared = Shared::first(DESKTOP);
        shared.person_changed_it(DESKTOP, 5 * A_DAY);

        assert!(shared.is_from_the_future(3 * A_DAY));
        assert!(!shared.is_from_the_future(4 * A_DAY));
        shared.person_changed_it(DESKTOP, u64::MAX);
        shared.person_changed_it(DESKTOP, 1);
        assert!(shared.is_from_the_future(A_DAY));
    }

    #[test]
    fn a_computer_that_describes_itself_never_wins_over_a_later_choice() {
        let mut before = Shared::first(DESKTOP);
        before.person_changed_it(DESKTOP, 9 * A_DAY);
        let mut away = before.clone();
        away.computer_described_itself(LAPTOP);
        away.computer_described_itself(LAPTOP);

        before.person_changed_it(DESKTOP, A_DAY);

        assert!(before.wins_over(&away));
    }
}
