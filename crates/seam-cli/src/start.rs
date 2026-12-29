use std::{env, time::Duration};

use anyhow::{Context, bail};
use clap::Args;
use seam_core::{Instance, data_folder, forget_failure, recorded_failure};
use seam_ipc::{AppRequest, Endpoint, account_of_process, ask, current_account};
use tokio::time::{Instant, sleep};

use crate::detached::{desktop_process, start_as_child_of};

const APP: &str = "seam-app.exe";
const TIME_TO_START: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(50);

#[derive(Args)]
pub struct Options {
    #[arg(
        last = true,
        value_name = "OPTIONS OF SEAM-APP",
        help = "Passed on to seam-app, such as --listen 127.0.0.1:0"
    )]
    passed_on: Vec<String>,
}

pub async fn start(instance: &Instance, options: &Options) -> anyhow::Result<()> {
    if is_running(instance).await? {
        println!("Seam is already running");
        return Ok(());
    }
    let desktop = desktop_process().context(
        "Seam runs on the desktop of the signed-in person, and there is none in this session. Run \
         this in a terminal on that desktop",
    )?;
    let belongs_to_this_account = account_of_process(desktop)
        .is_ok_and(|account| current_account().is_ok_and(|own| own == account));
    if !belongs_to_this_account {
        bail!(
            "the desktop belongs to another account than this terminal. Run this without \
             administrator rights"
        );
    }
    let folder = data_folder(instance)?;
    forget_failure(&folder)?;
    let program = env::current_exe()?.with_file_name(APP);
    if options.passed_on.iter().any(|option| option.contains('"')) {
        bail!("an option of seam-app cannot contain a quote");
    }
    let mut arguments = vec!["--instance".to_owned(), instance.to_string()];
    arguments.extend_from_slice(&options.passed_on);
    start_as_child_of(desktop, &program, &arguments)
        .with_context(|| format!("cannot start {}", program.display()))?;

    let deadline = Instant::now() + TIME_TO_START;
    while !is_running(instance).await? {
        if let Some(reason) = recorded_failure(&folder) {
            bail!("Seam did not start: {reason}");
        }
        if Instant::now() > deadline {
            bail!(
                "Seam did not start within {} seconds",
                TIME_TO_START.as_secs()
            );
        }
        sleep(PAUSE).await;
    }
    println!("Seam is running");
    Ok(())
}

async fn is_running(instance: &Instance) -> anyhow::Result<bool> {
    let app = Endpoint::app(instance, &current_account()?);
    Ok(ask(&app, &AppRequest::Status).await.is_ok())
}
