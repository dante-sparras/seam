use std::fmt;

use seam_core::{ComputerId, ComputerName, Instance};
use seam_ipc::{
    Answer, AppReply, AppRequest, AskError, Endpoint, ServiceReply, ServiceRequest, Status, ask,
    current_account,
};
use serde::Serialize;

#[derive(Serialize)]
struct Report {
    instance: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    this_computer: Option<ThisComputer>,
    app: Condition,
    service: Condition,
}

#[derive(Serialize)]
struct ThisComputer {
    name: ComputerName,
    id: ComputerId,
    #[serde(skip_serializing_if = "Option::is_none")]
    config_problem: Option<String>,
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
    let (app, service, this_computer) = tokio::join!(
        ask(&app, &AppRequest::Status),
        ask(&service, &ServiceRequest::Status),
        ask(&app, &AppRequest::ThisComputer)
    );
    let this_computer = match this_computer.map(|answer| answer.reply) {
        Ok(AppReply::ThisComputer {
            name,
            id,
            config_problem,
        }) => Some(ThisComputer {
            name,
            id,
            config_problem,
        }),
        _ => None,
    };
    let app = condition(app, |reply| match reply {
        AppReply::Status(status) => Some(status),
        _ => None,
    });
    let service = condition(service, |ServiceReply::Status(status)| Some(status));
    let report = Report {
        instance: instance.to_string(),
        this_computer,
        app,
        service,
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("App:     {}\nService: {}", report.app, report.service);
        if let Some(ThisComputer {
            name,
            id,
            config_problem,
        }) = report.this_computer
        {
            println!("Name:    {name}\nKey:     {}", id.start());
            if let Some(problem) = config_problem {
                println!("Config:  {problem}");
            }
        }
    }
    Ok(())
}

fn condition<R>(
    answer: Result<Answer<R>, AskError>,
    status_in: impl FnOnce(R) -> Option<Status>,
) -> Condition {
    let unknown = |problem: String| Condition::Unknown { problem };
    match answer {
        Ok(Answer { reply, from, .. }) => match status_in(reply) {
            Some(status) => Condition::Running {
                version: status.version,
                pid: status.pid,
                as_system: from.is_system(),
            },
            None => unknown("it answered another question".to_owned()),
        },
        Err(AskError::NotRunning) => Condition::NotRunning,
        Err(error) => unknown(error.to_string()),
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
