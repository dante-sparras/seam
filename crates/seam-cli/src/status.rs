use std::fmt;

use seam_core::{Instance, data_folder, recorded_failure};
use seam_ipc::{
    Answer, AppReply, AppRequest, AskError, Endpoint, ServiceReply, ServiceRequest, Status,
    ThisComputer, ask, current_account,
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
#[serde(tag = "state", rename_all = "snake_case")]
enum Condition {
    Running {
        version: String,
        pid: u32,
        as_system: bool,
    },
    NotRunning {
        #[serde(skip_serializing_if = "Option::is_none")]
        last_failure: Option<String>,
    },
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
        Ok(AppReply::ThisComputer(this_computer)) => Some(this_computer),
        _ => None,
    };
    let mut app = condition(app, |reply| match reply {
        AppReply::Status(status) => Some(status),
        _ => None,
    });
    if let Condition::NotRunning { last_failure } = &mut app {
        *last_failure = recorded_failure(&data_folder(instance)?);
    }
    let service = condition(service, |reply| match reply {
        ServiceReply::Status(status) => Some(status),
        ServiceReply::Hands(_) => None,
    });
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
        if let Some(this_computer) = report.this_computer {
            print_this_computer(&this_computer);
        }
    }
    Ok(())
}

fn print_this_computer(this_computer: &ThisComputer) {
    println!("Name:    {}", this_computer.name);
    println!("Key:     {}", this_computer.id.start());
    let hotkey = this_computer.stop_hotkey.as_deref();
    match (this_computer.agents_are_stopped, hotkey) {
        (true, Some(hotkey)) => println!("Agents:  stopped. {hotkey} lets them back"),
        (true, None) => println!("Agents:  stopped, and no hotkey lets them back"),
        (false, Some(hotkey)) => println!("Agents:  may work. {hotkey} stops them"),
        (false, None) => println!("Agents:  may work, and no hotkey stops them"),
    }
    if let Some(problem) = &this_computer.stop_hotkey_problem {
        println!("Hotkey:  {problem}");
    }
    if this_computer.starts_at_sign_in {
        println!("Start:   at sign-in");
    } else {
        println!("Start:   by hand, with: seam start");
    }
    if let Some(problem) = &this_computer.config_problem {
        println!("Config:  {problem}");
    }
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
        Err(AskError::NotRunning) => Condition::NotRunning { last_failure: None },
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
            Self::NotRunning { last_failure: None } => f.write_str("not running"),
            Self::NotRunning {
                last_failure: Some(reason),
            } => write!(f, "not running. The last start failed: {reason}"),
            Self::Unknown { problem } => write!(f, "unknown: {problem}"),
        }
    }
}
