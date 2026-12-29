use anyhow::{anyhow, bail};
use clap::{Args, Subcommand, ValueEnum};
use seam_core::{ComputerId, Instance, Layout, Side};
use seam_ipc::LayoutChange;

use crate::app::RunningApp;

#[derive(Args)]
pub struct Wanted {
    #[command(subcommand)]
    change: Option<Change>,
    #[arg(long, global = true, help = "Print JSON")]
    json: bool,
}

#[derive(Subcommand)]
enum Change {
    #[command(
        about = "Choose the computer whose mouse and keyboard are shared",
        name = "main"
    )]
    Main { computer: String },
    #[command(
        about = "Move a computer to a side of another one, or to a place in centimeters",
        long_about = "Move a computer to a side of another one, or to a place in centimeters. It \
                      lands at the nearest place where it touches another computer."
    )]
    Move {
        computer: String,
        #[arg(value_enum, requires = "other", required_unless_present = "at")]
        side: Option<SideName>,
        #[arg(help = "The computer that it moves beside")]
        other: Option<String>,
        #[arg(
            long,
            value_name = "X,Y",
            value_parser = place,
            allow_hyphen_values = true,
            conflicts_with_all = ["side", "other"],
            help = "Where its top left corner goes, in centimeters. --json shows places in millimeters"
        )]
        at: Option<(i32, i32)>,
    },
    #[command(about = "Never let the shared pointer cross to a computer. Agents still can use it")]
    LeaveOut { computer: String },
    #[command(about = "Let the shared pointer cross to a computer again")]
    Include { computer: String },
    #[command(
        about = "Take a computer out of the layout that is not used any more. One that runs comes back"
    )]
    Remove { computer: String },
}

#[derive(Clone, Copy, ValueEnum)]
enum SideName {
    LeftOf,
    RightOf,
    Above,
    Below,
}

impl From<SideName> for Side {
    fn from(name: SideName) -> Self {
        match name {
            SideName::LeftOf => Self::Left,
            SideName::RightOf => Self::Right,
            SideName::Above => Self::Above,
            SideName::Below => Self::Below,
        }
    }
}

pub async fn show_or_change(instance: &Instance, wanted: Wanted) -> anyhow::Result<()> {
    let app = RunningApp::of(instance)?;
    let layout = app.layout().await?;
    let layout = match wanted.change {
        None => layout,
        Some(change) => {
            let change = described(&layout, change)?;
            app.change_layout(change)
                .await?
                .map_err(|problem| anyhow!(problem))?
        }
    };
    if wanted.json {
        println!("{}", serde_json::to_string_pretty(&layout)?);
    } else {
        print!("{}", in_words(&layout));
    }
    Ok(())
}

fn described(layout: &Layout, change: Change) -> anyhow::Result<LayoutChange> {
    let id = |named: &str| computer(layout, named);
    Ok(match change {
        Change::Main { computer } => LayoutChange::ChooseMain {
            computer: id(&computer)?,
        },
        Change::LeaveOut { computer } => LayoutChange::LeaveOut {
            computer: id(&computer)?,
            is_left_out: true,
        },
        Change::Include { computer } => LayoutChange::LeaveOut {
            computer: id(&computer)?,
            is_left_out: false,
        },
        Change::Remove { computer } => LayoutChange::TakeOut {
            computer: id(&computer)?,
        },
        Change::Move {
            computer,
            side: Some(side),
            other: Some(other),
            ..
        } => LayoutChange::MoveBeside {
            computer: id(&computer)?,
            side: side.into(),
            other: id(&other)?,
        },
        Change::Move {
            computer,
            at: Some((left, top)),
            ..
        } => LayoutChange::MoveTo {
            computer: id(&computer)?,
            left,
            top,
        },
        Change::Move { .. } => bail!("say where, such as: right-of desktop"),
    })
}

pub fn computer(layout: &Layout, named: &str) -> anyhow::Result<ComputerId> {
    let id = named.parse::<ComputerId>().ok();
    let mut meant = layout
        .computers
        .iter()
        .filter(|(own, placed)| placed.name.matches_ignoring_case(named) || id == Some(**own));
    match (meant.next(), meant.next()) {
        (Some((id, _)), None) => Ok(*id),
        (None, _) => {
            bail!("no computer in the layout is named {named}. To see it, run: seam layout")
        }
        _ => bail!(
            "more than one computer is named {named}. Use the id that `seam layout --json` shows"
        ),
    }
}

fn in_words(layout: &Layout) -> String {
    let name = |id: &ComputerId| layout.computers[id].name.as_str();
    let touches = layout.touches();
    let mut words = String::new();
    for (id, placed) in &layout.computers {
        let role = if layout.main == Some(*id) {
            ", main computer"
        } else if placed.is_left_out {
            ", left out"
        } else {
            ""
        };
        let monitors: Vec<_> = placed
            .monitors
            .iter()
            .map(|each| {
                let area = each.millimeters;
                format!(
                    "{}x{} cm",
                    in_centimeters(area.width),
                    in_centimeters(area.height)
                )
            })
            .collect();
        words += &format!("{}{role}: {}\n", placed.name, monitors.join(" and "));
        for touch in touches.iter().filter(|touch| touch.from == *id) {
            let side = match touch.side {
                Side::Left => "to the left",
                Side::Right => "to the right",
                Side::Above => "above",
                Side::Below => "below",
            };
            words += &format!(
                "  {} is {side}, along {} cm\n",
                name(&touch.to),
                in_centimeters(touch.ends - touch.starts)
            );
        }
    }
    if layout.main.is_none() {
        words += "No main computer is chosen. To choose one, run: seam layout main <computer>\n";
    }
    words
}

fn in_centimeters(millimeters: i32) -> i32 {
    (millimeters + 5) / 10
}

fn place(text: &str) -> Result<(i32, i32), String> {
    let wrong = || "a place is written as X,Y in centimeters, such as -35,12".to_owned();
    let (x, y) = text.split_once(',').ok_or_else(wrong)?;
    let number = |text: &str| {
        let centimeters: i32 = text.trim().parse().map_err(|_| wrong())?;
        centimeters.checked_mul(10).ok_or_else(wrong)
    };
    Ok((number(x)?, number(y)?))
}
