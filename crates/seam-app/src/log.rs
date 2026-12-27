use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use jiff::Timestamp;
use seam_core::{
    AGENT_LOG, Act, Agent, Effect, Field, Look, OLDER_AGENT_LOG, Obstacle, Position, RealAct, Spot,
};
use seam_net::{RemoteAnswer, RemoteReply};
use serde::Serialize;

pub const STARTED: &str = "started";
pub const GIVEN_UP: &str = "given up";
const LARGEST: u64 = 5 * 1024 * 1024;

pub struct ActionLog {
    file: PathBuf,
    writing: Mutex<()>,
    next_id: AtomicU64,
}

#[derive(Clone)]
pub struct Action {
    pub name: &'static str,
    pub target: Option<String>,
    pub controls: bool,
}

#[derive(Serialize)]
struct Line<'a> {
    id: u64,
    time: Timestamp,
    agent: String,
    computer: String,
    computer_id: String,
    action: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<&'a str>,
    result: &'static str,
}

impl ActionLog {
    pub fn in_folder(folder: &std::path::Path) -> Self {
        Self {
            file: folder.join(AGENT_LOG),
            writing: Mutex::new(()),
            next_id: AtomicU64::new(microseconds_since_1970()),
        }
    }

    pub fn new_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    fn open(&self) -> io::Result<fs::File> {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)
    }

    pub fn record(
        &self,
        id: u64,
        agent: &Agent,
        action: &Action,
        result: &'static str,
    ) -> io::Result<()> {
        let line = Line {
            id,
            time: Timestamp::now(),
            agent: agent.name.to_string(),
            computer: agent.computer_name.to_string(),
            computer_id: agent.computer.to_string(),
            action: action.name,
            target: action.target.as_deref(),
            result,
        };
        let mut line = serde_json::to_vec(&line)?;
        line.push(b'\n');

        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        if fs::metadata(&self.file).is_ok_and(|file| file.len() > LARGEST) {
            let _ = fs::rename(&self.file, self.file.with_file_name(OLDER_AGENT_LOG));
        }
        self.open()?.write_all(&line)
    }
}

fn microseconds_since_1970() -> u64 {
    u64::try_from(Timestamp::now().as_microsecond()).unwrap_or_default()
}

pub fn in_a_word(result: &Result<RemoteAnswer, Obstacle>) -> &'static str {
    match result {
        Ok(RemoteAnswer {
            reply: RemoteReply::Done(Effect::NotConfirmed),
            ..
        }) => "sent",
        Ok(_) => "done",
        Err(Obstacle::PersonActive) => "person active",
        Err(Obstacle::PersonTookOver) => "person took over",
        Err(Obstacle::StoppedByThePerson) => "stopped by the person",
        Err(_) => "failed",
    }
}

impl Action {
    pub fn screenshot(monitor: Option<u32>) -> Self {
        Self {
            name: "screenshot",
            target: Some(format!("monitor {}", monitor.unwrap_or(1))),
            controls: false,
        }
    }
}

impl From<&Look> for Action {
    fn from(look: &Look) -> Self {
        let (name, target) = match look {
            Look::Windows => ("list windows", None),
            Look::Elements { window, .. } => ("read elements", Some(format!("window {window}"))),
        };
        Self {
            name,
            target,
            controls: false,
        }
    }
}

impl From<&Act> for Action {
    fn from(act: &Act) -> Self {
        let in_field = |field: &Field| match field {
            Field::Element(element) => format!("element {element}"),
            Field::Window(window) => format!("window {window}"),
        };
        let (name, target) = match act {
            Act::Click { on, .. } => (
                "click",
                match on {
                    Spot::Element(element) => format!("element {element}"),
                    Spot::Position(position) => place(position),
                },
            ),
            Act::Type { into, .. } => ("type", in_field(into)),
            Act::Press { into, .. } => ("press a key", in_field(into)),
            Act::Scroll { within, .. } => ("scroll", in_field(within)),
        };
        Self {
            name,
            target: Some(target),
            controls: true,
        }
    }
}

impl From<&RealAct> for Action {
    fn from(act: &RealAct) -> Self {
        let (name, target) = match act {
            RealAct::Click { at, .. } => ("really click", Some(place(at))),
            RealAct::Type { .. } => ("really type", None),
            RealAct::Press { .. } => ("really press keys", None),
            RealAct::Scroll { at, .. } => ("really scroll", Some(place(at))),
        };
        Self {
            name,
            target,
            controls: true,
        }
    }
}

fn place(Position { monitor, x, y, .. }: &Position) -> String {
    format!("monitor {monitor} at {x},{y}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use seam_core::ComputerId;

    use super::*;

    const SECRET: &str = "hunter2";

    fn agent() -> Agent {
        Agent {
            name: "Claude".parse().unwrap(),
            computer: ComputerId::from_bytes([7; 32]),
            computer_name: "desktop".parse().unwrap(),
        }
    }

    #[test]
    fn what_an_agent_typed_pressed_or_looked_for_is_never_written_down() {
        let folder = tempfile::tempdir().unwrap();
        let log = ActionLog::in_folder(folder.path());
        let actions: [Action; 5] = [
            (&Act::Type {
                into: Field::Window(1),
                text: SECRET.to_owned(),
            })
                .into(),
            (&Act::Press {
                into: Field::Window(1),
                key: SECRET.to_owned(),
            })
                .into(),
            (&RealAct::Type {
                text: SECRET.to_owned(),
            })
                .into(),
            (&RealAct::Press {
                keys: "ctrl+alt+7".parse().unwrap(),
            })
                .into(),
            (&Look::Elements {
                window: 1,
                find: Some(SECRET.to_owned()),
            })
                .into(),
        ];
        let failure = Err(Obstacle::failed(format!("cannot type {SECRET}")));

        for action in &actions {
            log.record(
                log.new_id(),
                &agent(),
                action,
                in_a_word(&Ok(RemoteReply::Done(Effect::Confirmed).into())),
            )
            .unwrap();
            log.record(log.new_id(), &agent(), action, in_a_word(&failure))
                .unwrap();
        }

        let written = fs::read_to_string(folder.path().join(AGENT_LOG)).unwrap();
        assert_eq!(written.lines().count(), 10);
        assert!(!written.contains(SECRET), "{written}");
        assert!(!written.contains("ctrl"), "{written}");
    }

    #[test]
    fn a_line_says_who_did_what_from_where_and_when() {
        let folder = tempfile::tempdir().unwrap();
        let log = ActionLog::in_folder(folder.path());
        let before = Timestamp::now();

        log.record(
            log.new_id(),
            &agent(),
            &Action::screenshot(None),
            in_a_word(&Err(Obstacle::StoppedByThePerson)),
        )
        .unwrap();

        let written = fs::read_to_string(folder.path().join(AGENT_LOG)).unwrap();
        let line: serde_json::Value = serde_json::from_str(&written).unwrap();
        assert_eq!(line["agent"], "Claude");
        assert_eq!(line["computer"], "desktop");
        assert_eq!(line["action"], "screenshot");
        assert_eq!(line["result"], "stopped by the person");
        let time: Timestamp = line["time"].as_str().unwrap().parse().unwrap();
        assert!(time >= before && time <= Timestamp::now());
    }
}
