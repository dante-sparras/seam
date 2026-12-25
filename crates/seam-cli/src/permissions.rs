use std::process::ExitCode;

use anyhow::bail;
use clap::Args;
use seam_core::{Change, ComputerName, Instance, Permission, Permissions, UnknownPermission};
use seam_ipc::{Check, Computer};
use serde::Serialize;

use crate::{app::RunningApp, elevation};

#[derive(Serialize)]
struct Answer {
    computer: ComputerName,
    permission: Permission,
    allowed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<String>,
}

#[derive(Args)]
pub struct Subject {
    #[arg(help = "The paired computer's name")]
    computer: String,
    #[arg(required = true, help = UnknownPermission.to_string())]
    permissions: Vec<Permission>,
    #[arg(long, help = "Print JSON")]
    json: bool,
}

pub async fn change(instance: &Instance, change: Change, subject: &Subject) -> anyhow::Result<()> {
    let app = RunningApp::of(instance)?;
    let Computer { id, name, .. } = app.computer(&subject.computer).await?;
    let names: Vec<_> = subject.permissions.iter().map(|each| each.name()).collect();
    let common = format!("--instance {instance} --computer {id}");
    let arguments = match change {
        Change::Allow => format!("allow {common} --name \"{name}\" {}", names.join(" ")),
        Change::Deny => format!("deny {common} {}", names.join(" ")),
    };
    if !subject.json {
        println!("Asking for an administrator's approval");
    }
    elevation::run_installed_service_program(instance, &arguments)?;

    let changed = app.computer(&id.to_string()).await?;
    let is_as_wanted = |permission| changed.may.contains(permission) == (change == Change::Allow);
    if !subject.permissions.iter().all(is_as_wanted) {
        bail!("the permissions of {name} did not change");
    }
    if subject.json {
        println!("{}", serde_json::to_string_pretty(&changed)?);
    } else {
        println!("{name} may now {}", in_words(&changed.may));
    }
    Ok(())
}

pub async fn check(
    instance: &Instance,
    computer: &str,
    permission: Permission,
    json: bool,
) -> anyhow::Result<ExitCode> {
    let app = RunningApp::of(instance)?;
    let Computer { id, name, .. } = app.computer(computer).await?;
    let problem = match app.check(id, permission).await? {
        Check::Allowed => None,
        Check::Refused { known_as } => Some(refusal(&name, permission, &known_as)),
        Check::NotConnected => Some(format!("{name} is not connected")),
        Check::NoAnswer => Some(format!("{name} did not answer")),
    };
    let allowed = problem.is_none();
    if json {
        let answer = Answer {
            computer: name,
            permission,
            allowed,
            problem,
        };
        println!("{}", serde_json::to_string_pretty(&answer)?);
    } else if let Some(problem) = problem {
        eprintln!("{problem}");
    } else {
        println!("{name} lets this computer {}", deed(permission));
    }
    Ok(if allowed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn refusal(computer: &ComputerName, permission: Permission, known_as: &ComputerName) -> String {
    format!(
        "{computer} does not let this computer {}. To allow it, run this on {computer}: \
         seam allow \"{known_as}\" {permission}",
        deed(permission)
    )
}

fn deed(permission: Permission) -> &'static str {
    match permission {
        Permission::See => "see it",
        Permission::Control => "control it",
        Permission::SecureDesktop => "use its login screen and approval prompts",
    }
}

pub fn in_words(permissions: &Permissions) -> String {
    if permissions.is_empty() {
        return "do nothing to this computer".to_owned();
    }
    let names: Vec<_> = permissions
        .iter()
        .map(|permission| permission.name())
        .collect();
    names.join(", ")
}
