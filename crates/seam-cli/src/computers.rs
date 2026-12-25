use seam_ipc::Instance;

use crate::app::RunningApp;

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
        println!("{}: {connection}", computer.name);
    }
    Ok(())
}
