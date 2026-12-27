use std::{io::Cursor, path::PathBuf};

use anyhow::{Context, bail};
use clap::Args;
use seam_core::{ComputerName, Instance, Monitor, Screenshot, replace_file};
use seam_ipc::Computer;
use serde::Serialize;

use crate::{app::RunningApp, control::Request, obstacle::explain};

#[derive(Args)]
pub struct Wanted {
    #[command(flatten)]
    request: Request,
    #[arg(
        long,
        value_name = "FILE",
        help = "Where to save the picture, as a PNG. Without it, a file in this folder named after \
                the computer and the monitor"
    )]
    to: Option<PathBuf>,
    #[arg(long, help = "The number of the monitor. Without it, the primary one")]
    monitor: Option<u32>,
}

#[derive(Serialize)]
struct Saved {
    computer: ComputerName,
    file: PathBuf,
    #[serde(flatten)]
    screenshot: Screenshot,
}

pub async fn save(instance: &Instance, wanted: Wanted) -> anyhow::Result<()> {
    let app = RunningApp::of(instance)?;
    let Computer { id, name, .. } = app.computer(&wanted.request.on).await?;
    let (screenshot, png) = match app
        .screenshot(id, wanted.request.agent, wanted.monitor)
        .await?
    {
        Ok(taken) => taken,
        Err(obstacle) => bail!(explain(&name, &obstacle)),
    };
    if !shows(&png, screenshot.monitor) {
        bail!("{name} sent something other than a picture of that monitor, so nothing was saved");
    }
    let file = match &wanted.to {
        Some(file) => file.clone(),
        None => format!("{name}-monitor-{}.png", screenshot.monitor.number).into(),
    };
    let file = std::path::absolute(file)?;
    replace_file(&file, &png).with_context(|| format!("cannot save {}", file.display()))?;

    if wanted.request.json {
        let saved = Saved {
            computer: name,
            file,
            screenshot,
        };
        println!("{}", serde_json::to_string_pretty(&saved)?);
    } else {
        let Screenshot { monitor, monitors } = screenshot;
        println!(
            "Saved monitor {} of {} on {name}, {}x{} pixels, to {}",
            monitor.number,
            monitors.len(),
            monitor.width,
            monitor.height,
            file.display()
        );
    }
    Ok(())
}

fn shows(png: &[u8], monitor: Monitor) -> bool {
    png::Decoder::new(Cursor::new(png))
        .read_info()
        .is_ok_and(|reader| {
            (reader.info().width, reader.info().height) == (monitor.width, monitor.height)
        })
}
