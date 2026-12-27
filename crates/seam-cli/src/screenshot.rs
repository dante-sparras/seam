use std::{io::Cursor, path::PathBuf};

use anyhow::{Context, anyhow, bail};
use clap::Args;
use seam_core::{AgentName, ComputerName, Instance, Monitor, Screenshot, replace_file};
use seam_ipc::Computer;
use serde::Serialize;

use crate::{app::RunningApp, control::Request, obstacle::explain};

const MOST_PIXELS: u64 = 100_000_000;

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
    let computer = app.computer(&wanted.request.on).await?;
    let (screenshot, png) = take(&app, &computer, wanted.request.agent, wanted.monitor).await?;
    let name = computer.name;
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

pub async fn take(
    app: &RunningApp,
    computer: &Computer,
    agent: AgentName,
    monitor: Option<u32>,
) -> anyhow::Result<(Screenshot, Vec<u8>)> {
    let name = &computer.name;
    let (screenshot, png) = app
        .screenshot(computer.id, agent, monitor)
        .await?
        .map_err(|obstacle| anyhow!(explain(name, &obstacle)))?;
    if !shows(&png, screenshot.monitor) {
        bail!("{name} sent something other than a picture of that monitor");
    }
    Ok((screenshot, png))
}

fn shows(png: &[u8], monitor: Monitor) -> bool {
    png::Decoder::new(Cursor::new(png))
        .read_info()
        .is_ok_and(|reader| {
            let is_plausible = u64::from(monitor.width) * u64::from(monitor.height) <= MOST_PIXELS;
            is_plausible
                && (reader.info().width, reader.info().height) == (monitor.width, monitor.height)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY_CHUNK_OF_PIXELS: [u8; 12] =
        [0, 0, 0, 0, b'I', b'D', b'A', b'T', 0x35, 0xAF, 0x06, 0x1E];

    fn claims(width: u32, height: u32) -> bool {
        let mut png = Vec::new();
        let is_written = png::Encoder::new(&mut png, width, height)
            .write_header()
            .is_ok();
        let end = png.len() - EMPTY_CHUNK_OF_PIXELS.len();
        png.splice(end..end, EMPTY_CHUNK_OF_PIXELS);
        let monitor = Monitor {
            number: 1,
            left: 0,
            top: 0,
            width,
            height,
            is_primary: true,
        };
        is_written && shows(&png, monitor)
    }

    #[test]
    fn a_picture_too_large_for_any_monitor_is_refused_before_it_is_read() {
        assert!(claims(7680, 4320));
        assert!(!claims(500_000_000, 1));
    }
}
