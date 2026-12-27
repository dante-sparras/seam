use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use seam_core::Presence;

use crate::raw_input::{Source, last_input_in_this_session, listen, now};

const TIME_TO_HEAR_OF_INPUT: u64 = 300;
const SAME_INPUT: u64 = 100;

pub struct PersonWatch(Arc<Heard>);

struct Heard {
    from_the_person: AtomicU64,
    from_anyone: AtomicU64,
}

impl PersonWatch {
    pub fn start() -> io::Result<Self> {
        let before = last_input_in_this_session();
        let heard = Arc::new(Heard {
            from_the_person: AtomicU64::new(before),
            from_anyone: AtomicU64::new(before),
        });
        let listener = Arc::clone(&heard);
        listen(move |source| {
            let now = now();
            listener.from_anyone.fetch_max(now, Ordering::Relaxed);
            if source == Source::Person {
                listener.from_the_person.fetch_max(now, Ordering::Relaxed);
            }
        })?;
        Ok(Self(heard))
    }

    pub fn presence(&self) -> Presence {
        let now = now();
        let last = last_input_of_the_person(
            self.0.from_the_person.load(Ordering::Relaxed),
            self.0.from_anyone.load(Ordering::Relaxed),
            last_input_in_this_session(),
            now,
        );
        Presence::idle_for(Duration::from_millis(now.saturating_sub(last)))
    }
}

fn last_input_of_the_person(person: u64, anyone: u64, session: u64, now: u64) -> u64 {
    let would_have_been_heard = session + TIME_TO_HEAR_OF_INPUT < now;
    let was_heard = session <= anyone + SAME_INPUT;
    if would_have_been_heard && !was_heard {
        return person.max(session);
    }
    person
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_that_only_windows_saw_counts_as_the_person() {
        assert_eq!(last_input_of_the_person(1_000, 1_000, 9_000, 10_000), 9_000);
    }

    #[test]
    fn input_of_an_agent_does_not_count() {
        assert_eq!(last_input_of_the_person(1_000, 9_000, 9_000, 10_000), 1_000);
    }

    #[test]
    fn input_that_is_still_on_its_way_is_not_blamed_on_the_person() {
        assert_eq!(last_input_of_the_person(1_000, 1_000, 9_900, 10_000), 1_000);
    }
}
