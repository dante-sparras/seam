use anyhow::{anyhow, bail};
use clap::{Args, Subcommand, ValueEnum};
use seam_core::{ComputerId, Destination, Instance, KeyCombination, Layout, Side};
use seam_ipc::{CrossingChange, Sharing};

use crate::{app::RunningApp, layout::computer};

#[derive(Args)]
pub struct Wanted {
    #[command(subcommand)]
    change: Option<Change>,
    #[arg(long, global = true, help = "Print JSON")]
    json: bool,
}

#[derive(Subcommand)]
enum Change {
    #[command(about = "Wait at the edge for this many milliseconds before crossing. 0 for none")]
    Delay { milliseconds: u16 },
    #[command(about = "Cross only when the pointer touches the edge twice")]
    DoubleTap {
        #[arg(value_enum)]
        turn: Turn,
    },
    #[command(
        about = "The key that keeps the pointer on its computer, such as scrolllock or pause"
    )]
    LockKey {
        #[arg(help = "A key or a combination, or none")]
        keys: String,
    },
    #[command(about = "Set or remove a hotkey that crosses to a computer or in a direction")]
    Hotkey {
        #[arg(help = "Such as ctrl+alt+right")]
        keys: KeyCombination,
        #[arg(help = "left, right, up, down, a computer's name, or none to remove the hotkey")]
        to: String,
    },
    #[command(about = "Let the clipboard come along when the pointer crosses")]
    Clipboard {
        #[arg(value_enum)]
        turn: Turn,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Turn {
    On,
    Off,
}

pub async fn show_or_change(instance: &Instance, wanted: Wanted) -> anyhow::Result<()> {
    let app = RunningApp::of(instance)?;
    let layout = app.layout().await?;
    let sharing = match wanted.change {
        None => app.sharing().await?,
        Some(change) => {
            let change = described(&layout, change)?;
            app.change_crossing(change)
                .await?
                .map_err(|problem| anyhow!(problem))?
        }
    };
    if wanted.json {
        println!("{}", serde_json::to_string_pretty(&sharing.crossing)?);
    } else {
        print!("{}", in_words(&sharing, &layout));
    }
    Ok(())
}

fn described(layout: &Layout, change: Change) -> anyhow::Result<CrossingChange> {
    Ok(match change {
        Change::Delay { milliseconds } => CrossingChange::Delay { milliseconds },
        Change::DoubleTap { turn } => CrossingChange::DoubleTap(turn == Turn::On),
        Change::Clipboard { turn } => CrossingChange::Clipboard(turn == Turn::On),
        Change::LockKey { keys } if keys == "none" => CrossingChange::LockKey(None),
        Change::LockKey { keys } => CrossingChange::LockKey(Some(keys.parse()?)),
        Change::Hotkey { keys, to } => CrossingChange::Hotkey {
            keys,
            to: destination(layout, &to)?,
        },
    })
}

fn destination(layout: &Layout, to: &str) -> anyhow::Result<Option<Destination>> {
    let toward = |side| Ok(Some(Destination::Toward(side)));
    match to.to_lowercase().as_str() {
        "none" => Ok(None),
        "left" => toward(Side::Left),
        "right" => toward(Side::Right),
        "up" => toward(Side::Above),
        "down" => toward(Side::Below),
        _ => match computer(layout, to) {
            Ok(computer) => Ok(Some(Destination::Computer(computer))),
            Err(_) => bail!("say left, right, up, down, none, or the name of a computer, not {to}"),
        },
    }
}

fn in_words(sharing: &Sharing, layout: &Layout) -> String {
    let crossing = &sharing.crossing;
    let name = |id: &ComputerId| {
        let placed = layout.computers.get(id);
        placed.map_or_else(|| id.start().to_string(), |placed| placed.name.to_string())
    };
    let on = |is_on| if is_on { "on" } else { "off" };
    let mut words = format!(
        "Delay:       {} milliseconds\nDouble tap:  {}\nClipboard:   {}\nLock key:    {}{}\n",
        crossing.delay_milliseconds,
        on(crossing.needs_double_tap),
        on(crossing.shares_clipboard),
        crossing
            .lock_key
            .as_ref()
            .map_or_else(|| "none".to_owned(), ToString::to_string),
        if sharing.is_locked {
            ", and the pointer stays where it is now"
        } else {
            ""
        },
    );
    if crossing.hotkeys.is_empty() {
        words += "Hotkeys:     none\n";
    }
    for hotkey in &crossing.hotkeys {
        let to = match &hotkey.to {
            Destination::Computer(id) => name(id),
            Destination::Toward(Side::Left) => "left".to_owned(),
            Destination::Toward(Side::Right) => "right".to_owned(),
            Destination::Toward(Side::Above) => "up".to_owned(),
            Destination::Toward(Side::Below) => "down".to_owned(),
        };
        words += &format!("Hotkey:      {} crosses to {to}\n", hotkey.keys);
    }
    words
}
