use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use seam_core::{Agent, KeyCombination, Obstacle};
use seam_net::Answering;
use seam_sign::Sign;
use tokio::{sync::watch, time::sleep};

use crate::log::{Action, ActionLog, GIVEN_UP, in_a_word};

const MARKER: &str = "agents-are-stopped";
const TIME_TO_LINGER: Duration = Duration::from_secs(3);
const TIME_TO_READ: Duration = Duration::from_secs(5);

pub struct Oversight {
    stopped: watch::Sender<bool>,
    marker: PathBuf,
    log: ActionLog,
    sign: Sign,
    at_work: Mutex<Vec<Agent>>,
    hotkey: Mutex<Hotkey>,
}

#[derive(Clone, Default)]
pub struct Hotkey {
    pub written: String,
    pub problem: Option<String>,
}

struct AtWork {
    oversight: Arc<Oversight>,
    agent: Agent,
}

struct Entry {
    oversight: Arc<Oversight>,
    agent: Agent,
    action: Action,
    result: &'static str,
}

impl Drop for Entry {
    fn drop(&mut self) {
        let _ = self
            .oversight
            .log
            .record(&self.agent, &self.action, self.result);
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
        });
        let _ = itself.send(Arc::downgrade(&oversight));
        Ok(oversight)
    }

    pub fn oversee(self: &Arc<Self>, agent: Agent, action: Action, work: Answering) -> Answering {
        let oversight = Arc::clone(self);
        Box::pin(async move {
            oversight.log.check().map_err(|error| {
                Obstacle::failed(format!(
                    "nothing was done, because its log cannot be written: {error}"
                ))
            })?;
            let mut stopped = oversight.stopped.subscribe();
            let mut entry = Entry {
                oversight: Arc::clone(&oversight),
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

    pub fn use_hotkey(&self, keys: &KeyCombination) {
        let written = keys.to_string();
        let current = self.hotkey();
        if current.written == written && current.problem.is_none() {
            return;
        }
        let problem = self.sign.use_hotkey(keys).err();
        *self.hotkey.lock().unwrap_or_else(PoisonError::into_inner) = Hotkey { written, problem };
    }

    fn hotkey_pressed(self: &Arc<Self>) {
        let are_stopped = !self.are_stopped();
        self.stopped.send_replace(are_stopped);
        let _ = if are_stopped {
            fs::write(&self.marker, "")
        } else {
            fs::remove_file(&self.marker)
        };
        let hotkey = self.hotkey().written;
        self.sign.show(&if are_stopped {
            format!("Agents are stopped. {hotkey} lets them back")
        } else {
            "Agents may use this computer again".to_owned()
        });
        let oversight = Arc::clone(self);
        tokio::spawn(async move {
            sleep(TIME_TO_READ).await;
            oversight.refresh();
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
        if self.are_stopped() {
            return self.sign.hide();
        }
        let mut names: Vec<_> = self.at_work().iter().map(Agent::to_string).collect();
        names.sort_unstable();
        names.dedup();
        match names.as_slice() {
            [] => self.sign.hide(),
            names => self.sign.show(&sentence(names, &self.hotkey())),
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

fn sentence(names: &[String], hotkey: &Hotkey) -> String {
    let who = match names {
        [one] => format!("{one} is using this computer"),
        [first, second] => format!("{first} and {second} are using this computer"),
        [first, rest @ ..] => format!("{first} and {} others are using this computer", rest.len()),
        [] => String::new(),
    };
    match hotkey.problem {
        None => format!("{who}. {} stops", hotkey.written),
        Some(_) => who,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::future::pending;

    use seam_core::{AGENT_LOG, ComputerId};
    use seam_net::RemoteReply;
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

        assert_eq!(results(folder.path()), [GIVEN_UP]);
    }

    #[tokio::test]
    async fn agents_stay_stopped_after_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join(MARKER), "").unwrap();
        let oversight = Oversight::start(folder.path()).unwrap();

        let work = async { Ok(RemoteReply::Allowed.into()) };
        let answer = oversight
            .oversee(agent(), Action::screenshot(None), Box::pin(work))
            .await;

        assert!(matches!(answer, Err(Obstacle::StoppedByThePerson)));
        assert_eq!(results(folder.path()), ["stopped by the person"]);
    }
}
