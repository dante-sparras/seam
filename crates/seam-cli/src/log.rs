use anyhow::Context;
use clap::Args;
use jiff::{Timestamp, tz::TimeZone};
use seam_core::{Instance, LoggedAction, data_folder, last_actions_in};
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

pub fn show(instance: &Instance, wanted: &Wanted) -> anyhow::Result<()> {
    let folder = data_folder(instance)?;
    let last = last_actions_in(&folder, wanted.last)
        .with_context(|| format!("cannot read the log in {}", folder.display()))?;
    if wanted.json {
        last.iter().for_each(|action| println!("{action}"));
        return Ok(());
    }
    if last.is_empty() {
        println!("No agent has used this computer");
    }
    for action in last {
        let Ok(line) = LoggedAction::deserialize(action) else {
            continue;
        };
        let Ok(time) = line.time.parse::<Timestamp>() else {
            continue;
        };
        let time = time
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
