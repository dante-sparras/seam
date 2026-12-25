use std::fmt;

use seam_ipc::{AskError, Endpoint, Instance, Reply, Request, ask, current_account};
use serde::Serialize;

#[derive(Serialize)]
struct Report {
    instance: String,
    app: Program,
    service: Program,
}

#[derive(Default, Serialize)]
struct Program {
    running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    as_system: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<String>,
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

async fn look_at(endpoint: &Endpoint) -> Program {
    match ask(endpoint, &Request::Status).await {
        Ok(answer) => {
            let Reply::Status(status) = answer.reply;
            Program {
                running: true,
                version: Some(status.version),
                pid: Some(status.pid),
                as_system: Some(answer.from.is_system()),
                problem: None,
            }
        }
        Err(AskError::NotRunning) => Program::default(),
        Err(error) => Program {
            problem: Some(error.to_string()),
            ..Program::default()
        },
    }
}

impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.problem, &self.version, self.pid) {
            (Some(problem), _, _) => write!(f, "not usable: {problem}"),
            (None, Some(version), Some(pid)) => {
                let account = if self.as_system == Some(true) {
                    "SYSTEM"
                } else {
                    "you"
                };
                write!(f, "running, version {version}, process {pid}, as {account}")
            }
            _ => f.write_str("not running"),
        }
    }
}
