use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use seam_core::{Agent, ComputerId, ComputerName, KeyCombination, Obstacle};
use seam_input::are_the_same_keys;
use seam_net::Answering;
use seam_sign::Sign;
use tokio::{sync::watch, time::sleep};

use crate::config::USUAL_STOP_HOTKEY;
use crate::log::{Action, ActionLog, GIVEN_UP, STARTED, in_a_word};

const MARKER: &str = "agents-are-stopped";
const TIME_TO_LINGER: Duration = Duration::from_secs(3);
const TIME_TO_READ: Duration = Duration::from_secs(5);
const LONGEST_NAME_ON_THE_SIGN: usize = 24;

pub struct Oversight {
    stopped: watch::Sender<bool>,
    marker: PathBuf,
    log: ActionLog,
    sign: Sign,
    at_work: Mutex<Vec<Agent>>,
    hotkey: Mutex<Hotkey>,
    presses: AtomicU64,
    told_to_wait: Mutex<HashSet<ComputerId>>,
}

#[derive(Clone, Default)]
pub struct Hotkey {
    pub working: Option<KeyCombination>,
    pub problem: Option<String>,
}

struct AtWork {
    oversight: Arc<Oversight>,
    agent: Agent,
}

struct Entry {
    oversight: Arc<Oversight>,
    id: u64,
    agent: Agent,
    action: Action,
    result: &'static str,
}

impl Drop for Entry {
    fn drop(&mut self) {
        let _ = self
            .oversight
            .log
            .record(self.id, &self.agent, &self.action, self.result);
    }
}

impl Oversight {
    pub fn start(folder: &Path) -> io::Result<Arc<Self>> {
        fs::create_dir_all(folder)?;
        let marker = folder.join(MARKER);
        let runtime = tokio::runtime::Handle::current();
        let (itself, handed_over) = std::sync::mpsc::sync_channel::<Weak<Self>>(1);
        let oversight = Mutex::new(None::<Weak<Self>>);
        let sign = Sign::start(move || {
            let mut oversight = oversight.lock().unwrap_or_else(PoisonError::into_inner);
            if oversight.is_none() {
                *oversight = handed_over.recv().ok();
            }
            if let Some(oversight) = oversight.as_ref().and_then(Weak::upgrade) {
                let _in_runtime = runtime.enter();
                oversight.hotkey_pressed();
            }
        })?;
        let oversight = Arc::new(Self {
            stopped: watch::Sender::new(marker.exists()),
            marker,
            log: ActionLog::in_folder(folder),
            sign,
            at_work: Mutex::default(),
            hotkey: Mutex::default(),
            presses: AtomicU64::default(),
            told_to_wait: Mutex::default(),
        });
        let _ = itself.send(Arc::downgrade(&oversight));
        Ok(oversight)
    }

    pub fn oversee(self: &Arc<Self>, agent: Agent, action: Action, work: Answering) -> Answering {
        let oversight = Arc::clone(self);
        Box::pin(async move {
            let id = oversight.log.new_id();
            if oversight.are_stopped() {
                oversight.log_first_refusal(id, &agent, &action);
                return Err(Obstacle::StoppedByThePerson);
            }
            oversight
                .log
                .record(id, &agent, &action, STARTED)
                .map_err(|error| {
                    Obstacle::failed(format!(
                        "nothing was done, because its log cannot be written: {error}"
                    ))
                })?;
            let mut stopped = oversight.stopped.subscribe();
            let mut entry = Entry {
                oversight: Arc::clone(&oversight),
                id,
                agent: agent.clone(),
                action: action.clone(),
                result: GIVEN_UP,
            };
            let result = {
                let _at_work = action
                    .controls
                    .then(|| oversight.puts_to_work(agent.clone()));
                tokio::select! {
                    biased;
                    _ = stopped.wait_for(|stopped| *stopped) => Err(Obstacle::StoppedByThePerson),
                    result = work => result,
                }
            };
            entry.result = in_a_word(&result);
            result
        })
    }

    pub fn are_stopped(&self) -> bool {
        *self.stopped.borrow()
    }

    pub fn hotkey(&self) -> Hotkey {
        self.hotkey
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn use_hotkey(&self, keys: &KeyCombination) -> Result<(), String> {
        let current = self.hotkey().working;
        if current.as_ref() == Some(keys) {
            self.remember_hotkey(current, None);
            return Ok(());
        }
        match self.sign.use_hotkey(keys) {
            Ok(()) => {
                self.remember_hotkey(Some(keys.clone()), None);
                Ok(())
            }
            Err(problem) => {
                let problem = format!("{keys} cannot be used, because {problem}");
                self.remember_hotkey(current, Some(problem.clone()));
                Err(problem)
            }
        }
    }

    pub fn use_hotkey_or_the_usual(&self, keys: &KeyCombination) {
        let refused = self.use_hotkey(keys).err();
        if refused.is_none() || self.hotkey().working.is_some() {
            return;
        }
        if let Ok(usual) = USUAL_STOP_HOTKEY.parse() {
            let _ = self.use_hotkey(&usual);
        }
        self.remember_hotkey(self.hotkey().working, refused);
    }

    fn remember_hotkey(&self, working: Option<KeyCombination>, problem: Option<String>) {
        *self.hotkey.lock().unwrap_or_else(PoisonError::into_inner) = Hotkey { working, problem };
    }

    pub fn is_stop_hotkey(&self, keys: &KeyCombination) -> bool {
        self.hotkey()
            .working
            .is_some_and(|hotkey| are_the_same_keys(&hotkey, keys))
    }

    fn told_to_wait(&self) -> MutexGuard<'_, HashSet<ComputerId>> {
        self.told_to_wait
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn log_first_refusal(&self, id: u64, agent: &Agent, action: &Action) {
        if self.told_to_wait().insert(agent.computer) {
            let result = in_a_word(&Err(Obstacle::StoppedByThePerson));
            let _ = self.log.record(id, agent, action, result);
        }
    }

    fn hotkey_pressed(self: &Arc<Self>) {
        self.change(|are_stopped| !are_stopped, None);
    }

    pub fn stop_agents(self: &Arc<Self>) {
        self.change(|_| true, None);
    }

    pub fn stop_agents_for(self: &Arc<Self>, computer: &ComputerName) {
        if !self.are_stopped() {
            self.change(|_| true, Some(computer));
        }
    }

    pub fn say(self: &Arc<Self>, what: &str) {
        let press = self.presses.fetch_add(1, Ordering::Relaxed) + 1;
        self.sign.show(what);
        self.tidy_up_after(press);
    }

    pub fn agents_at_work(&self) -> Vec<Agent> {
        let mut agents: Vec<Agent> = Vec::new();
        for agent in self.at_work().iter() {
            if !agents.contains(agent) {
                agents.push(agent.clone());
            }
        }
        agents
    }

    pub fn let_agents_back(self: &Arc<Self>) {
        self.change(|_| false, None);
    }

    pub fn stops(&self) -> watch::Receiver<bool> {
        self.stopped.subscribe()
    }

    fn change(self: &Arc<Self>, next: impl Fn(bool) -> bool, wanted_by: Option<&ComputerName>) {
        let press = self.presses.fetch_add(1, Ordering::Relaxed) + 1;
        let hotkey = self.hotkey().working.map(|keys| keys.to_string());
        let hotkey = hotkey.as_deref().unwrap_or("the hotkey");
        {
            let _nobody_else_changes_the_sign = self.at_work();
            let are_stopped = next(self.are_stopped());
            self.stopped.send_replace(are_stopped);
            self.told_to_wait().clear();
            let remembered = if are_stopped {
                fs::write(&self.marker, "")
            } else {
                fs::remove_file(&self.marker)
            };
            self.sign.show(&match (are_stopped, remembered) {
                (true, Ok(())) => match wanted_by {
                    Some(computer) => {
                        format!("\"{computer}\" stopped the agents here. {hotkey} lets them back")
                    }
                    None => format!("Agents are stopped. {hotkey} lets them back"),
                },
                (true, Err(_)) => {
                    format!("Agents are stopped until Seam restarts. {hotkey} lets them back")
                }
                (false, _) => "Agents may use this computer again".to_owned(),
            });
        }
        self.tidy_up_after(press);
    }

    fn tidy_up_after(self: &Arc<Self>, press: u64) {
        let oversight = Arc::clone(self);
        tokio::spawn(async move {
            sleep(TIME_TO_READ).await;
            if oversight.presses.load(Ordering::Relaxed) != press {
                return;
            }
            if oversight.are_stopped() {
                oversight.sign.hide();
            } else {
                oversight.refresh();
            }
        });
    }

    fn puts_to_work(self: &Arc<Self>, agent: Agent) -> AtWork {
        self.at_work().push(agent.clone());
        self.refresh();
        AtWork {
            oversight: Arc::clone(self),
            agent,
        }
    }

    fn at_work(&self) -> MutexGuard<'_, Vec<Agent>> {
        self.at_work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn refresh(&self) {
        let at_work = self.at_work();
        if self.are_stopped() {
            return;
        }
        let mut names: Vec<_> = at_work.iter().map(quoted).collect();
        names.sort_unstable();
        names.dedup();
        match names.as_slice() {
            [] => self.sign.hide(),
            names => self
                .sign
                .show(&sentence(names, self.hotkey().working.as_ref())),
        }
    }
}

impl Drop for AtWork {
    fn drop(&mut self) {
        let (oversight, agent) = (Arc::clone(&self.oversight), self.agent.clone());
        tokio::spawn(async move {
            sleep(TIME_TO_LINGER).await;
            {
                let mut at_work = oversight.at_work();
                if let Some(index) = at_work.iter().position(|other| *other == agent) {
                    at_work.swap_remove(index);
                }
            }
            oversight.refresh();
        });
    }
}

fn quoted(agent: &Agent) -> String {
    let short = |name: String| {
        if name.chars().count() <= LONGEST_NAME_ON_THE_SIGN {
            return name;
        }
        let start: String = name.chars().take(LONGEST_NAME_ON_THE_SIGN).collect();
        format!("{start}…")
    };
    let (name, computer) = (agent.name.to_string(), agent.computer_name.to_string());
    format!("\"{}\" on \"{}\"", short(name), short(computer))
}

fn sentence(names: &[String], hotkey: Option<&KeyCombination>) -> String {
    let who = match names {
        [one] => format!("{one} is using this computer"),
        [first, second] => format!("{first} and {second} are using this computer"),
        [first, rest @ ..] => format!("{first} and {} others are using this computer", rest.len()),
        [] => String::new(),
    };
    match hotkey {
        Some(hotkey) => format!("{hotkey} stops agents. {who}"),
        None => who,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::future::pending;

    use seam_core::{AGENT_LOG, ComputerId};
    use tokio::time::timeout;

    use super::*;

    fn agent() -> Agent {
        Agent {
            name: "Claude".parse().unwrap(),
            computer: ComputerId::from_bytes([7; 32]),
            computer_name: "desktop".parse().unwrap(),
        }
    }

    fn results(folder: &Path) -> Vec<String> {
        let log = fs::read_to_string(folder.join(AGENT_LOG)).unwrap();
        log.lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .map(|line| line["result"].as_str().unwrap().to_owned())
            .collect()
    }

    #[tokio::test]
    async fn work_that_nobody_waits_for_any_more_is_still_logged() {
        let folder = tempfile::tempdir().unwrap();
        let oversight = Oversight::start(folder.path()).unwrap();

        let work = oversight.oversee(agent(), Action::screenshot(None), Box::pin(pending()));
        assert!(timeout(Duration::from_millis(50), work).await.is_err());

        assert_eq!(results(folder.path()), [STARTED, GIVEN_UP]);
    }

    #[tokio::test]
    async fn stopped_agents_reach_neither_the_computer_nor_the_sign_nor_fill_the_log() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join(MARKER), "").unwrap();
        let oversight = Oversight::start(folder.path()).unwrap();
        let click = Action {
            controls: true,
            ..Action::screenshot(None)
        };

        for _ in 0..3 {
            let work = async { panic!("a stopped agent got to work") };
            let answer = oversight.oversee(agent(), click.clone(), Box::pin(work));
            assert!(matches!(answer.await, Err(Obstacle::StoppedByThePerson)));
        }

        assert!(oversight.at_work().is_empty());
        assert_eq!(results(folder.path()), ["stopped by the person"]);
    }

    #[tokio::test]
    async fn nothing_happens_when_its_start_cannot_be_logged() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join(AGENT_LOG)).unwrap();
        let oversight = Oversight::start(folder.path()).unwrap();

        let work = async { panic!("an agent worked without a log") };
        let answer = oversight.oversee(agent(), Action::screenshot(None), Box::pin(work));

        assert!(answer.await.is_err());
    }

    #[test]
    fn a_long_name_does_not_push_the_hotkey_off_the_sign() {
        let agent = Agent {
            name: "Agents are stopped. Nobody is using this computer"
                .parse()
                .unwrap(),
            ..agent()
        };
        let hotkey = "ctrl+alt+shift+escape".parse().unwrap();

        assert_eq!(
            sentence(&[quoted(&agent)], Some(&hotkey)),
            "ctrl+alt+shift+escape stops agents. \"Agents are stopped. Nobo…\" on \"desktop\" is using this computer"
        );
    }
}
