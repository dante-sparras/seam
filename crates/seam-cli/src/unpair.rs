use anyhow::{Context, bail};
use clap::Args;
use seam_core::{ComputerId, Instance, PermissionStore};
use serde::Serialize;

use crate::{
    app::RunningApp,
    permissions::{in_words, take_all_away},
};

#[derive(Args)]
pub struct Subject {
    #[arg(help = "The paired computer's name, or its id from `seam computers --json`")]
    computer: String,
    #[arg(long, help = "Print JSON")]
    json: bool,
}

#[derive(Serialize)]
struct Unpaired {
    id: ComputerId,
    name: String,
}

pub async fn unpair(instance: &Instance, subject: &Subject) -> anyhow::Result<()> {
    let app = RunningApp::of(instance)?;
    let paired = app.computers().await?;
    let (id, name) = match subject.computer.parse::<ComputerId>() {
        Ok(id) => {
            let known = paired.into_iter().find(|computer| computer.id == id);
            (id, known.map(|computer| computer.name.to_string()))
        }
        Err(_) => {
            let computer = app.computer(&subject.computer).await?;
            (computer.id, Some(computer.name.to_string()))
        }
    };
    let name = name.unwrap_or_else(|| format!("the computer {}", id.start()));
    let again = format!("seam unpair {id} --instance {instance}");

    let unpaired = app.unpair(id).await?;
    let may = PermissionStore::of(instance).permissions_of(id);
    if unpaired == Ok(false) && may.is_empty() {
        bail!("no paired computer has the id {id}. To list them, run: seam computers --json");
    }
    if !may.is_empty() {
        eprintln!(
            "{name} is cut off. An administrator now has to approve taking its permissions away. \
             If that is interrupted, run: {again}"
        );
        take_all_away(instance, id).with_context(|| {
            format!(
                "{name} is cut off, but if you pair it again it may still {}. To take that away, \
                 run: {again}",
                in_words(&may)
            )
        })?;
    }
    if let Err(problem) = unpaired {
        bail!(
            "{name} is cut off, but this could not be saved, so it will be paired again when the \
             app restarts: {problem}. To try again, run: {again}"
        );
    }
    if subject.json {
        println!("{}", serde_json::to_string_pretty(&Unpaired { id, name })?);
    } else {
        println!("{name} is not paired with this computer any more");
    }
    Ok(())
}
