use anyhow::anyhow;
use clap::{Args, ValueEnum};
use seam_core::Instance;

use crate::app::RunningApp;

#[derive(Args)]
pub struct Wanted {
    #[arg(value_enum, help = "Without it, show whether sharing is on")]
    turn: Option<Turn>,
    #[arg(long, help = "Print JSON")]
    json: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Turn {
    On,
    Off,
}

pub async fn show_or_turn(instance: &Instance, wanted: &Wanted) -> anyhow::Result<()> {
    let app = RunningApp::of(instance)?;
    let sharing = match wanted.turn {
        None => app.sharing().await?,
        Some(turn) => app
            .turn_sharing(turn == Turn::On)
            .await?
            .map_err(|problem| anyhow!(problem))?,
    };
    if wanted.json {
        println!("{}", serde_json::to_string_pretty(&sharing)?);
        return Ok(());
    }
    println!(
        "Sharing the mouse and keyboard is {}",
        if sharing.is_on { "on" } else { "off" }
    );
    if sharing.is_on && sharing.main.is_none() {
        println!("No main computer is chosen. To choose one, run: seam layout main <computer>");
    }
    if sharing.is_on && !sharing.reaches_administrator_programs {
        println!(
            "Here it does not work in programs that run as administrator. That needs Seam's service"
        );
    }
    if let Some(problem) = sharing.problem {
        println!("It does not work now: {problem}");
    }
    Ok(())
}
