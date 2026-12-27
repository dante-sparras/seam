use std::{collections::HashMap, fs, io, path::Path};

use anyhow::Context;
use clap::Args;
use jiff::{Timestamp, tz::TimeZone};
use seam_core::{AGENT_LOG, Instance, OLDER_AGENT_LOG, data_folder};
use serde::Deserialize;
use serde_json::Value;

#[derive(Args)]
pub struct Wanted {
    #[arg(
        long,
        default_value_t = 20,
        help = "How many of the last actions to show"
    )]
    last: usize,
    #[arg(long, help = "Print each action as a line of JSON")]
    json: bool,
}

#[derive(Deserialize)]
struct Line {
    time: Timestamp,
    agent: String,
    computer: String,
    action: String,
    target: Option<String>,
    result: String,
}

pub fn show(instance: &Instance, wanted: &Wanted) -> anyhow::Result<()> {
    let folder = data_folder(instance)?;
    let written = read(&folder.join(OLDER_AGENT_LOG))? + &read(&folder.join(AGENT_LOG))?;
    let actions = actions_in(&written);
    let last = &actions[actions.len().saturating_sub(wanted.last)..];
    if wanted.json {
        last.iter().for_each(|action| println!("{action}"));
        return Ok(());
    }
    if last.is_empty() {
        println!("No agent has used this computer");
    }
    for action in last {
        let Ok(line) = Line::deserialize(action) else {
            continue;
        };
        let time = line
            .time
            .to_zoned_datetime(TimeZone::system())
            .strftime("%Y-%m-%d %H:%M:%S");
        let target = line
            .target
            .map(|target| format!(", {target}"))
            .unwrap_or_default();
        println!(
            "{time}  {} on {}: {}{target}: {}",
            line.agent, line.computer, line.action, line.result
        );
    }
    Ok(())
}

fn read(file: &Path) -> anyhow::Result<String> {
    match fs::read_to_string(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        read => read.with_context(|| format!("cannot read {}", file.display())),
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
