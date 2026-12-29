use std::{collections::HashMap, fs, io, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{AGENT_LOG, OLDER_AGENT_LOG};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedAction {
    pub time: String,
    pub agent: String,
    pub computer: String,
    pub action: String,
    pub target: Option<String>,
    pub result: String,
}

pub fn last_actions_in(folder: &Path, most: usize) -> io::Result<Vec<Value>> {
    let written = read(&folder.join(OLDER_AGENT_LOG))? + &read(&folder.join(AGENT_LOG))?;
    let mut actions = actions_in(&written);
    Ok(actions.split_off(actions.len().saturating_sub(most)))
}

fn read(file: &Path) -> io::Result<String> {
    match fs::read_to_string(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        read => read,
    }
}

fn actions_in(written: &str) -> Vec<Value> {
    let mut actions: Vec<Value> = Vec::new();
    let mut places = HashMap::new();
    for line in written.lines() {
        let Ok(mut line) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let place = line["id"]
            .as_u64()
            .map(|id| *places.entry(id).or_insert(actions.len()));
        match place.and_then(|place| actions.get_mut(place)) {
            Some(started) => started["result"] = line["result"].take(),
            None => actions.push(line),
        }
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_and_the_end_of_an_action_are_one_action() {
        let written = concat!(
            "{\"id\":1,\"action\":\"click\",\"result\":\"started\"}\n",
            "{\"id\":2,\"action\":\"type\",\"result\":\"started\"}\n",
            "{\"id\":1,\"action\":\"click\",\"result\":\"done\"}\n",
            "{\"id\":3,\"act",
        );

        let actions: Vec<_> = actions_in(written)
            .iter()
            .map(|action| format!("{} {}", action["action"], action["result"]))
            .collect();

        assert_eq!(actions, ["\"click\" \"done\"", "\"type\" \"started\""]);
    }
}
