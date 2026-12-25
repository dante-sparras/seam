use std::{
    io::{self, Write},
    process::ExitCode,
    time::Duration,
};

use seam_ipc::{AppRequest, Instance, Pairing};
use tokio::{sync::oneshot, time::sleep};

use crate::app::RunningApp;

const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(100);

pub async fn pair(
    instance: &Instance,
    computer: Option<String>,
    json: bool,
) -> anyhow::Result<ExitCode> {
    let app = RunningApp::of(instance)?;
    let start = match computer {
        Some(computer) => AppRequest::PairWith { computer },
        None => AppRequest::WaitToPair,
    };
    let mut state = app.pairing(&start).await?;
    loop {
        show(&state, json)?;
        let next = match &state {
            Pairing::Paired { .. } => return Ok(ExitCode::SUCCESS),
            Pairing::Failed { .. } | Pairing::Idle => return Ok(ExitCode::FAILURE),
            Pairing::Compare { code, .. } => {
                tokio::select! {
                    codes_match = ask_the_person() => {
                        let answer = AppRequest::AnswerPairing { code: code.clone(), codes_match };
                        app.pairing(&answer).await?;
                        changed_from(&app, &state).await?
                    }
                    changed = changed_from(&app, &state) => changed?,
                }
            }
            Pairing::Waiting { .. } | Pairing::Connecting => changed_from(&app, &state).await?,
        };
        state = next;
    }
}

async fn changed_from(app: &RunningApp, state: &Pairing) -> anyhow::Result<Pairing> {
    loop {
        let now = app.pairing(&AppRequest::Pairing).await?;
        if now != *state {
            return Ok(now);
        }
        sleep(PAUSE_BETWEEN_LOOKS).await;
    }
}

async fn ask_the_person() -> bool {
    let (answer, answered) = oneshot::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let read = io::stdin().read_line(&mut line);
        let said_yes = ["y", "yes"].contains(&line.trim().to_lowercase().as_str());
        let _ = answer.send(read.is_ok() && said_yes);
    });
    answered.await.unwrap_or(false)
}

fn show(state: &Pairing, json: bool) -> anyhow::Result<()> {
    if json {
        println!("{}", serde_json::to_string(state)?);
        return Ok(());
    }
    match state {
        Pairing::Idle => eprintln!("Not paired: the app stopped pairing"),
        Pairing::Waiting { as_name } => {
            println!("Waiting for another computer. On that computer, run: seam pair {as_name}");
        }
        Pairing::Connecting => println!("Connecting"),
        Pairing::Compare { computer, code } => {
            println!("\n    {code}\n");
            print!("Does {computer} show the same code? [y/N] ");
            io::stdout().flush()?;
        }
        Pairing::Paired { computer } => println!("Paired with {computer}"),
        Pairing::Failed { reason } => eprintln!("\nNot paired: {reason}"),
    }
    Ok(())
}
