use seam_core::CrossingSettings;

const TIME_FOR_THE_SECOND_TAP: u64 = 500;

#[derive(Clone, Copy, Debug, Default)]
pub struct Gate {
    delay: u64,
    needs_double_tap: bool,
    at_the_edge_since: Option<u64>,
    last_tap: Option<u64>,
}

impl Gate {
    pub fn follow(&mut self, settings: &CrossingSettings) {
        self.delay = settings.delay_milliseconds.into();
        self.needs_double_tap = settings.needs_double_tap;
    }

    pub fn leaves_the_edge(&mut self) {
        self.at_the_edge_since = None;
    }

    pub fn opens(&mut self, now: u64) -> bool {
        let since = self.at_the_edge_since;
        if since.is_none() {
            let is_second_tap = self
                .last_tap
                .is_some_and(|last| now.saturating_sub(last) <= TIME_FOR_THE_SECOND_TAP);
            self.at_the_edge_since = Some(now);
            self.last_tap = Some(now);
            if self.needs_double_tap && !is_second_tap {
                self.at_the_edge_since = Some(u64::MAX);
                return false;
            }
        }
        let since = self.at_the_edge_since.unwrap_or(now);
        let has_waited = since != u64::MAX && now.saturating_sub(since) >= self.delay;
        if has_waited {
            self.at_the_edge_since = None;
            self.last_tap = None;
        }
        has_waited
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gate(delay_milliseconds: u16, needs_double_tap: bool) -> Gate {
        let mut gate = Gate::default();
        gate.follow(&CrossingSettings {
            delay_milliseconds,
            needs_double_tap,
            ..Default::default()
        });
        gate
    }

    #[test]
    fn it_opens_at_once_when_nothing_is_set() {
        assert!(gate(0, false).opens(5));
    }

    #[test]
    fn with_a_delay_the_pointer_has_to_stay_at_the_edge() {
        let mut gate = gate(200, false);

        assert!(!gate.opens(1_000));
        assert!(!gate.opens(1_150));
        gate.leaves_the_edge();
        assert!(!gate.opens(1_250));
        assert!(gate.opens(1_450));
    }

    #[test]
    fn with_a_double_tap_the_pointer_has_to_come_back_soon() {
        let mut gate = gate(0, true);

        assert!(!gate.opens(1_000));
        assert!(!gate.opens(1_100));
        gate.leaves_the_edge();
        assert!(gate.opens(1_300));

        gate.leaves_the_edge();
        assert!(!gate.opens(5_000));
        gate.leaves_the_edge();
        assert!(!gate.opens(5_900));
    }
}
