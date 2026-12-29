use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use seam_core::{
    ComputerId, ComputerName, CrossingError, CrossingSettings, DeskMonitor, Layout, Shared,
    replace_file,
};
use tokio::sync::watch;

const FILE: &str = "shared.json";

pub struct SharedChoices {
    file: PathBuf,
    own_id: ComputerId,
    own_name: ComputerName,
    own_monitors: Mutex<Vec<DeskMonitor>>,
    current: watch::Sender<Shared>,
    shown: Mutex<Arc<Layout>>,
}

impl SharedChoices {
    pub fn load(folder: &Path, own_id: ComputerId, own_name: ComputerName) -> Self {
        let file = folder.join(FILE);
        let saved = fs::read(&file)
            .ok()
            .and_then(|saved| serde_json::from_slice::<Shared>(&saved).ok())
            .filter(Shared::is_sound);
        let saved = saved.unwrap_or_else(|| Shared::first(own_id));
        Self {
            shown: Mutex::new(Arc::new(saved.layout.settled())),
            file,
            own_id,
            own_name,
            own_monitors: Mutex::default(),
            current: watch::Sender::new(saved),
        }
    }

    pub fn shown(&self) -> Arc<Layout> {
        Arc::clone(&self.shown.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn current(&self) -> watch::Receiver<Shared> {
        self.current.subscribe()
    }

    pub fn change<E: ToString>(
        &self,
        change: impl FnOnce(&mut Layout) -> Result<(), E>,
    ) -> Result<Layout, String> {
        self.change_shared(|shared| change(&mut shared.layout))?;
        Ok(self.shown().as_ref().clone())
    }

    pub fn change_crossing(
        &self,
        change: impl FnOnce(&mut CrossingSettings) -> Result<(), CrossingError>,
    ) -> Result<(), String> {
        self.change_shared(|shared| change(&mut shared.crossing))
    }

    pub fn turn(&self, is_on: bool) -> Result<(), String> {
        self.change_shared(|shared| {
            shared.is_on = is_on;
            Ok::<_, String>(())
        })
    }

    fn change_shared<E: ToString>(
        &self,
        change: impl FnOnce(&mut Shared) -> Result<(), E>,
    ) -> Result<(), String> {
        let _one_change_at_a_time = self.own_monitors();
        let mut shared = self.current.borrow().clone();
        let before = shared.clone();
        change(&mut shared).map_err(|error| error.to_string())?;
        if shared != before {
            shared.person_changed_it(self.own_id, now());
            self.save(&shared).map_err(|error| error.to_string())?;
            self.show(&shared);
            self.current.send_replace(shared);
        }
        Ok(())
    }

    pub fn has_monitors(&self, monitors: Vec<DeskMonitor>) {
        let mut own_monitors = self.own_monitors();
        if monitors.is_empty() || *own_monitors == monitors {
            return;
        }
        own_monitors.clone_from(&monitors);
        let shared = self.current.borrow().clone();
        self.keep(self.describing_this_computer(shared, &monitors));
    }

    pub fn agree_with(&self, theirs: Shared) -> Shared {
        let own_monitors = self.own_monitors();
        let ours = self.current.borrow().clone();
        if theirs.is_sound() && !theirs.is_from_the_future(now()) && theirs.wins_over(&ours) {
            let theirs = self.describing_this_computer(theirs, &own_monitors);
            if theirs.is_sound() {
                self.keep(theirs);
            }
        }
        self.current.borrow().clone()
    }

    fn describing_this_computer(&self, mut shared: Shared, monitors: &[DeskMonitor]) -> Shared {
        if monitors.is_empty() {
            return shared;
        }
        let before = shared.layout.clone();
        shared
            .layout
            .put_in(self.own_id, self.own_name.clone(), monitors.to_vec());
        if shared.layout != before {
            shared.computer_described_itself(self.own_id);
        }
        shared
    }

    fn keep(&self, shared: Shared) {
        let _ = self.save(&shared);
        self.show(&shared);
        self.current.send_if_modified(|current| {
            let is_new = *current != shared;
            *current = shared;
            is_new
        });
    }

    fn show(&self, shared: &Shared) {
        *self.shown.lock().unwrap_or_else(PoisonError::into_inner) =
            Arc::new(shared.layout.settled());
    }

    fn save(&self, shared: &Shared) -> io::Result<()> {
        replace_file(&self.file, &serde_json::to_vec_pretty(shared)?)
    }

    fn own_monitors(&self) -> MutexGuard<'_, Vec<DeskMonitor>> {
        self.own_monitors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn now() -> u64 {
    let since_1970 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since_1970.as_millis()).unwrap_or_default()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use seam_core::{LayoutError, Millimeters, Monitor, Side};

    use super::*;

    const DESKTOP: ComputerId = ComputerId::from_bytes([1; 32]);
    const LAPTOP: ComputerId = ComputerId::from_bytes([2; 32]);

    fn monitors(width: i32) -> Vec<DeskMonitor> {
        vec![DeskMonitor {
            monitor: Monitor {
                number: 1,
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
                is_primary: true,
            },
            millimeters: Millimeters {
                left: 0,
                top: 0,
                width,
                height: 300,
            },
        }]
    }

    fn computer(folder: &Path, id: ComputerId, name: &str) -> SharedChoices {
        let choices = SharedChoices::load(folder, id, name.parse().unwrap());
        choices.has_monitors(monitors(500));
        choices
    }

    fn talk(one: &SharedChoices, other: &SharedChoices) {
        for _ in 0..4 {
            let answer = other.agree_with(one.current().borrow().clone());
            one.agree_with(answer);
        }
    }

    #[test]
    fn computers_that_meet_have_the_same_layout_with_both_in_it() {
        let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let desktop = computer(folders[0].path(), DESKTOP, "desktop");
        let laptop = computer(folders[1].path(), LAPTOP, "laptop");

        talk(&desktop, &laptop);

        assert_eq!(desktop.shown(), laptop.shown());
        assert_eq!(desktop.shown().computers.len(), 2);
        assert!(desktop.shown().is_sound());
    }

    #[test]
    fn a_new_computer_keeps_what_the_person_chose_and_the_last_change_wins() {
        let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let desktop = computer(folders[0].path(), DESKTOP, "desktop");
        desktop
            .change(|layout| layout.choose_main(DESKTOP))
            .unwrap();
        let laptop = computer(folders[1].path(), LAPTOP, "laptop");
        talk(&laptop, &desktop);
        assert_eq!(laptop.shown().main, Some(DESKTOP));

        desktop
            .change(|layout| layout.move_beside(LAPTOP, Side::Left, DESKTOP))
            .unwrap();
        laptop
            .change(|layout| layout.move_beside(LAPTOP, Side::Above, DESKTOP))
            .unwrap();
        talk(&desktop, &laptop);

        assert_eq!(desktop.shown(), laptop.shown());
        let above = desktop.shown().touches();
        assert!(
            above
                .iter()
                .any(|touch| touch.from == DESKTOP && touch.side == Side::Above)
        );
    }

    #[test]
    fn a_monitor_that_changed_while_away_is_told_again() {
        let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let desktop = computer(folders[0].path(), DESKTOP, "desktop");
        let laptop = computer(folders[1].path(), LAPTOP, "laptop");
        talk(&desktop, &laptop);

        laptop.has_monitors(monitors(800));
        desktop
            .change(|layout| layout.choose_main(DESKTOP))
            .unwrap();
        talk(&desktop, &laptop);

        assert_eq!(desktop.shown(), laptop.shown());
        assert_eq!(desktop.shown().main, Some(DESKTOP));
        let known = &desktop.shown().computers[&LAPTOP];
        assert_eq!(known.monitors[0].millimeters.width, 800);
    }

    #[test]
    fn it_is_the_same_after_a_restart_and_a_broken_file_starts_afresh() {
        let folder = tempfile::tempdir().unwrap();
        let desktop = computer(folder.path(), DESKTOP, "desktop");
        desktop
            .change(|layout| layout.choose_main(DESKTOP))
            .unwrap();

        let again = computer(folder.path(), DESKTOP, "desktop");
        assert_eq!(again.shown(), desktop.shown());

        fs::write(folder.path().join(FILE), "{").unwrap();
        let afresh = computer(folder.path(), DESKTOP, "desktop");
        assert_eq!(afresh.shown().main, None);
        assert_eq!(afresh.shown().computers.len(), 1);
    }

    #[test]
    fn a_layout_that_makes_no_sense_is_not_taken_over() {
        let folder = tempfile::tempdir().unwrap();
        let desktop = computer(folder.path(), DESKTOP, "desktop");
        let mut nonsense = desktop.current().borrow().clone();
        nonsense.layout.main = Some(LAPTOP);
        nonsense.person_changed_it(LAPTOP, now());

        assert_eq!(desktop.agree_with(nonsense).layout.main, None);
        let mut future = desktop.current().borrow().clone();
        future.layout.main = Some(DESKTOP);
        future.person_changed_it(LAPTOP, u64::MAX / 4);
        assert_eq!(desktop.agree_with(future).layout.main, None);
        assert_eq!(
            desktop.change(|layout| layout.choose_main(LAPTOP)),
            Err(LayoutError::Unknown.to_string())
        );
    }
}
