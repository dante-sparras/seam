use anyhow::{anyhow, bail};
use clap::{Args, ValueEnum};
use seam_core::{Instance, PermissionStore};

use crate::{app::RunningApp, elevation};

#[derive(Args)]
pub struct Wanted {
    #[arg(value_enum, help = "Without it, show whether sharing is on")]
    turn: Option<Turn>,
    #[arg(
        long,
        requires = "turn",
        help = "Only change whether the mouse here crosses while a program that runs as administrator is in front. Asks for an administrator"
    )]
    administrator_programs: bool,
    #[arg(long, help = "Print JSON")]
    json: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Turn {
    On,
    Off,
}

pub async fn show_or_turn(instance: &Instance, wanted: &Wanted) -> anyhow::Result<()> {
    if let (Some(turn), true) = (wanted.turn, wanted.administrator_programs) {
        return change_capture(instance, turn);
    }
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
        let is_main = sharing.main == Some(app.this_computer().await?.1);
        println!(
            "Here it does not work in programs that run as administrator. {}",
            if is_main {
                "To change that, run: seam sharing on --administrator-programs"
            } else {
                "That needs Seam's service"
            }
        );
    }
    if let Some(problem) = sharing.problem {
        println!("It does not work now: {problem}");
    }
    Ok(())
}

fn change_capture(instance: &Instance, turn: Turn) -> anyhow::Result<()> {
    let is_wanted = turn == Turn::On;
    let word = if is_wanted { "on" } else { "off" };
    println!("Asking for an administrator's approval");
    elevation::run_installed_service_program(
        instance,
        &format!("capture --instance {instance} {word}"),
    )?;
    if PermissionStore::of(instance).may_capture() != is_wanted {
        bail!("nothing changed");
    }
    println!(
        "The mouse here {} while a program that runs as administrator is in front",
        if is_wanted { "crosses" } else { "stays" }
    );
    Ok(())
}
