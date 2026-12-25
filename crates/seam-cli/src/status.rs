use std::fmt;

use seam_ipc::{AskError, Endpoint, Instance, Reply, Request, ask, current_account};
use serde::Serialize;

#[derive(Serialize)]
struct Report {
    instance: String,
    app: Condition,
    service: Condition,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Condition {
    Running {
        version: String,
        pid: u32,
        as_system: bool,
    },
    NotRunning,
    Unknown {
        problem: String,
    },
}

pub async fn show(instance: &Instance, json: bool) -> anyhow::Result<()> {
    let app = Endpoint::app(instance, &current_account()?);
    let service = Endpoint::service(instance);
    let (app, service) = tokio::join!(look_at(&app), look_at(&service));
    let report = Report {
        instance: instance.to_string(),
        app,
        service,
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("App:     {}\nService: {}", report.app, report.service);
    }
    Ok(())
}

async fn look_at(endpoint: &Endpoint) -> Condition {
    match ask(endpoint, &Request::Status).await {
        Ok(answer) => {
            let Reply::Status(status) = answer.reply;
            Condition::Running {
                version: status.version,
                pid: status.pid,
                as_system: answer.from.is_system(),
            }
        }
        Err(AskError::NotRunning) => Condition::NotRunning,
        Err(error) => Condition::Unknown {
            problem: error.to_string(),
        },
    }
}

impl fmt::Display for Condition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Running {
                version,
                pid,
                as_system,
            } => {
                let account = if *as_system { "SYSTEM" } else { "you" };
                write!(f, "running, version {version}, process {pid}, as {account}")
            }
            Self::NotRunning => f.write_str("not running"),
            Self::Unknown { problem } => write!(f, "unknown: {problem}"),
        }
    }
}
