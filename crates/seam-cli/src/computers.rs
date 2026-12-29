use std::{fmt, time::Duration};

use seam_core::{ComputerId, ComputerName, Instance, Obstacle, Permissions, Presence};
use seam_ipc::{Computer, Whereabouts};
use serde::Serialize;

use crate::{app::RunningApp, obstacle::explain, permissions};

const SAME_MOMENT: Duration = Duration::from_secs(1);

#[derive(Serialize)]
pub struct Listed {
    this_computer: ThisComputer,
    paired: Vec<Paired>,
}

#[derive(Serialize)]
struct ThisComputer {
    id: ComputerId,
    name: ComputerName,
    has_shared_pointer: Option<bool>,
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
    let listed = list(&RunningApp::of(instance)?).await?;
    if json {
        println!("{}", serde_json::to_string_pretty(&listed)?);
    } else {
        print(&listed);
    }
    Ok(())
}

pub async fn list(app: &RunningApp) -> anyhow::Result<Listed> {
    let (name, id) = app.this_computer().await?;
    let computers = app.computers().await?;
    let Whereabouts {
        here,
        elsewhere,
        shared_pointer_is_on,
    } = app.whereabouts().await?;
    let presence_on = |id: ComputerId| {
        elsewhere
            .iter()
            .find(|(other, _)| *other == id)
            .map_or(Err(Obstacle::NoAnswer), |(_, presence)| presence.clone())
    };
    let pointer = shared_pointer_is_on.or_else(|| computer_used_last(id, here, &elsewhere));

    let describe = |computer: Computer| {
        let presence = presence_on(computer.id);
        Paired {
            has_shared_pointer: pointer.map(|pointer| pointer == computer.id),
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
    Ok(Listed {
        this_computer: ThisComputer {
            id,
            name,
            has_shared_pointer: pointer.map(|pointer| pointer == id),
            person: here.into(),
        },
        paired: computers.into_iter().map(describe).collect(),
    })
}

fn computer_used_last(
    this_computer: ComputerId,
    here: Presence,
    elsewhere: &[(ComputerId, Result<Presence, Obstacle>)],
) -> Option<ComputerId> {
    let known = elsewhere
        .iter()
        .filter_map(|(id, presence)| Some((*presence.as_ref().ok()?, *id)));
    let (last, used_last) = match known.min() {
        Some((there, id)) if there.idle() + SAME_MOMENT < here.idle() => (there, id),
        _ => (here, this_computer),
    };
    let are_all_known = elsewhere.iter().all(|(_, presence)| presence.is_ok());
    (last.is_active() || are_all_known).then_some(used_last)
}

fn print(
    Listed {
        this_computer,
        paired,
    }: &Listed,
) {
    let pointer = |has_it: Option<bool>| {
        if has_it == Some(true) {
            ", has the shared pointer"
        } else {
            ""
        }
    };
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
            pointer(computer.has_shared_pointer)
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
    use seam_core::USUAL_IDLE_TIME;

    use super::*;

    const HERE: ComputerId = ComputerId::from_bytes([1; 32]);
    const LAPTOP: ComputerId = ComputerId::from_bytes([2; 32]);
    const TABLET: ComputerId = ComputerId::from_bytes([3; 32]);

    fn idle(seconds: u64) -> Presence {
        Presence::new(Duration::from_secs(seconds), USUAL_IDLE_TIME)
    }

    #[test]
    fn without_sharing_the_pointer_counts_as_where_the_person_was_last() {
        let elsewhere = [(LAPTOP, Ok(idle(60))), (TABLET, Ok(idle(600)))];

        assert_eq!(
            computer_used_last(HERE, idle(3_600), &elsewhere),
            Some(LAPTOP)
        );
        assert_eq!(computer_used_last(HERE, idle(5), &elsewhere), Some(HERE));
    }

    #[test]
    fn input_that_reaches_two_computers_at_once_counts_here() {
        let elsewhere = [(LAPTOP, Ok(idle(0)))];

        assert_eq!(computer_used_last(HERE, idle(1), &elsewhere), Some(HERE));
    }

    #[test]
    fn with_an_unknown_computer_only_an_active_person_settles_it() {
        let elsewhere = [(LAPTOP, Ok(idle(60))), (TABLET, Err(Obstacle::NoAnswer))];
        assert_eq!(computer_used_last(HERE, idle(3_600), &elsewhere), None);
        assert_eq!(computer_used_last(HERE, idle(0), &elsewhere), Some(HERE));

        let elsewhere = [(LAPTOP, Ok(idle(0))), (TABLET, Err(Obstacle::NoAnswer))];
        assert_eq!(
            computer_used_last(HERE, idle(3_600), &elsewhere),
            Some(LAPTOP)
        );
    }

    #[test]
    fn a_time_is_told_in_its_largest_unit() {
        let told = |seconds| in_words(Duration::from_secs(seconds));

        assert_eq!(told(59), "59 seconds");
        assert_eq!(told(60), "1 minute");
        assert_eq!(told(7_300), "2 hours");
    }
}
