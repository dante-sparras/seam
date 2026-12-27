use std::{fs, io};

use anyhow::Context;
use clap::Args;
use jiff::{Timestamp, tz::TimeZone};
use seam_core::{AGENT_LOG, Instance, data_folder};
use serde::Deserialize;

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
    let file = data_folder(instance)?.join(AGENT_LOG);
    let written = match fs::read_to_string(&file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        read => read.with_context(|| format!("cannot read {}", file.display()))?,
    };
    let lines: Vec<_> = written.lines().collect();
    let last = &lines[lines.len().saturating_sub(wanted.last)..];
    if wanted.json {
        last.iter().for_each(|line| println!("{line}"));
        return Ok(());
    }
    if last.is_empty() {
        println!("No agent has used this computer");
    }
    for line in last {
        let Ok(line) = serde_json::from_str::<Line>(line) else {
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
