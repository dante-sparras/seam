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
    let store = PermissionStore::of(instance);
    let unpaired_before = |id: &ComputerId| !store.permissions_of(*id).is_empty();
    let app = RunningApp::of(instance)?;
    let (id, name) = match app.computer(&subject.computer).await {
        Ok(computer) => {
            if let Err(problem) = app.unpair(computer.id).await? {
                bail!(
                    "{} is cut off now, but will be paired again when the app restarts, because \
                     that could not be saved: {problem}",
                    computer.name
                );
            }
            (computer.id, computer.name.to_string())
        }
        Err(error) => match subject.computer.parse().ok().filter(unpaired_before) {
            Some(id) => (id, id.start().to_string()),
            None => return Err(error),
        },
    };
    let may = store.permissions_of(id);
    if !may.is_empty() {
        if !subject.json {
            println!(
                "{name} is cut off. Asking for an administrator's approval to take away its permissions"
            );
        }
        take_all_away(instance, id).with_context(|| {
            format!(
                "{name} is not paired any more, but if you pair it again it may still {}. To take \
                 that away, run: seam unpair {id}",
                in_words(&may)
            )
        })?;
    }
    if subject.json {
        println!("{}", serde_json::to_string_pretty(&Unpaired { id, name })?);
    } else {
        println!("{name} is not paired with this computer any more");
    }
    Ok(())
}
