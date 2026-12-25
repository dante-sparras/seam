use seam_core::Instance;

use crate::{app::RunningApp, permissions};

pub async fn show(instance: &Instance, json: bool) -> anyhow::Result<()> {
    let computers = RunningApp::of(instance)?.computers().await?;
    if json {
        println!("{}", serde_json::to_string_pretty(&computers)?);
        return Ok(());
    }
    if computers.is_empty() {
        println!("No computers are paired. To pair one, run: seam pair");
    }
    for computer in computers {
        let connection = if computer.connected {
            "connected"
        } else {
            "not connected"
        };
        println!(
            "{}: {connection}, may {}",
            computer.name,
            permissions::in_words(&computer.may)
        );
    }
    Ok(())
}
