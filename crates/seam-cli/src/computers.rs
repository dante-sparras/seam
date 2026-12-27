use std::{fmt, time::Duration};

use seam_core::{ComputerId, ComputerName, Instance, Obstacle, Permissions, Presence};
use seam_ipc::{Computer, Whereabouts};
use serde::Serialize;

use crate::{app::RunningApp, obstacle::explain, permissions};

#[derive(Serialize)]
struct Listed {
    this_computer: ThisComputer,
    paired: Vec<Paired>,
}

#[derive(Serialize)]
struct ThisComputer {
    id: ComputerId,
    name: ComputerName,
    has_shared_pointer: bool,
    person: Person,
}

#[derive(Serialize)]
struct Paired {
    id: ComputerId,
    name: ComputerName,
    connected: bool,
    may: Permissions,
    has_shared_pointer: Option<bool>,
    person: Person,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Person {
    Active { idle_seconds: u64 },
    Idle { idle_seconds: u64 },
    Unknown { problem: String },
}

pub async fn show(instance: &Instance, json: bool) -> anyhow::Result<()> {
    let app = RunningApp::of(instance)?;
    let (name, id) = app.this_computer().await?;
    let computers = app.computers().await?;
    let Whereabouts { here, elsewhere } = app.whereabouts().await?;
    let presence_on = |id: ComputerId| {
        elsewhere
            .iter()
            .find(|(other, _)| *other == id)
            .map_or(Err(Obstacle::NoAnswer), |(_, presence)| presence.clone())
    };
    let known = elsewhere
        .iter()
        .filter_map(|(_, presence)| presence.as_ref().ok());
    let is_home_here = known.copied().all(|there| here <= there);
    let home = elsewhere
        .iter()
        .filter_map(|(id, presence)| Some((presence.as_ref().ok()?, *id)))
        .min()
        .filter(|_| !is_home_here)
        .map(|(_, id)| id);

    let describe = |computer: Computer| {
        let presence = presence_on(computer.id);
        Paired {
            has_shared_pointer: presence.is_ok().then_some(home == Some(computer.id)),
            person: match presence {
                Ok(presence) => Person::from(presence),
                Err(obstacle) => Person::Unknown {
                    problem: explain(&computer.name, &obstacle),
                },
            },
            id: computer.id,
            name: computer.name,
            connected: computer.connected,
            may: computer.may,
        }
    };
    let listed = Listed {
        this_computer: ThisComputer {
            id,
            name,
            has_shared_pointer: is_home_here,
            person: here.into(),
        },
        paired: computers.into_iter().map(describe).collect(),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&listed)?);
    } else {
        print(&listed);
    }
    Ok(())
}

fn print(
    Listed {
        this_computer,
        paired,
    }: &Listed,
) {
    let pointer = |has_it: bool| if has_it { ", has the pointer" } else { "" };
    println!(
        "{}, this computer: {}{}",
        this_computer.name,
        this_computer.person,
        pointer(this_computer.has_shared_pointer)
    );
    if paired.is_empty() {
        println!("No computers are paired. To pair one, run: seam pair");
    }
    for computer in paired {
        let connection = if computer.connected {
            "connected"
        } else {
            "not connected"
        };
        println!(
            "{}: {connection}, may {}, {}{}",
            computer.name,
            permissions::in_words(&computer.may),
            computer.person,
            pointer(computer.has_shared_pointer == Some(true))
        );
    }
}

impl From<Presence> for Person {
    fn from(presence: Presence) -> Self {
        let idle_seconds = presence.idle().as_secs();
        if presence.is_active() {
            Self::Active { idle_seconds }
        } else {
            Self::Idle { idle_seconds }
        }
    }
}

impl fmt::Display for Person {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Active { .. } => f.write_str("person active"),
            Self::Idle { idle_seconds } => {
                write!(
                    f,
                    "person idle for {}",
                    in_words(Duration::from_secs(*idle_seconds))
                )
            }
            Self::Unknown { .. } => f.write_str("person unknown"),
        }
    }
}

fn in_words(time: Duration) -> String {
    let seconds = time.as_secs();
    let (count, unit) = match seconds {
        0..60 => (seconds, "second"),
        60..3600 => (seconds / 60, "minute"),
        _ => (seconds / 3600, "hour"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_told_in_its_largest_unit() {
        let told = |seconds| in_words(Duration::from_secs(seconds));

        assert_eq!(told(59), "59 seconds");
        assert_eq!(told(60), "1 minute");
        assert_eq!(told(7_300), "2 hours");
    }
}
