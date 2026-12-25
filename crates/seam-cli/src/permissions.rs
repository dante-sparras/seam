use std::process::ExitCode;

use anyhow::bail;
use seam_core::{ComputerName, Instance, Permission, Permissions};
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

pub async fn allow(
    instance: &Instance,
    computer: &str,
    permissions: &[Permission],
    json: bool,
) -> anyhow::Result<()> {
    change(instance, computer, "--allow", permissions, json).await
}

pub async fn deny(
    instance: &Instance,
    computer: &str,
    permissions: &[Permission],
    json: bool,
) -> anyhow::Result<()> {
    change(instance, computer, "--deny", permissions, json).await
}

async fn change(
    instance: &Instance,
    computer: &str,
    option: &str,
    permissions: &[Permission],
    json: bool,
) -> anyhow::Result<()> {
    let app = RunningApp::of(instance)?;
    let computer = app.computer(computer).await?;
    let mut arguments = format!(
        "permissions --instance {instance} --computer {}",
        computer.id
    );
    for permission in permissions {
        arguments.push_str(&format!(" {option} {permission}"));
    }
    if !json {
        println!("Asking for an administrator's approval");
    }
    elevation::run_service_program(instance, &arguments)?;

    let changed = app.computer(&computer.id.to_string()).await?;
    let wanted = option == "--allow";
    if permissions
        .iter()
        .any(|permission| changed.may.contains(permission) != wanted)
    {
        bail!("the permissions of {} did not change", changed.name);
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&changed)?);
    } else {
        println!("{} may now {}", changed.name, in_words(&changed.may));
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
        Check::Refused { this_computer } => Some(refusal(&name, permission, &this_computer)),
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

fn refusal(
    computer: &ComputerName,
    permission: Permission,
    this_computer: &ComputerName,
) -> String {
    format!(
        "{computer} does not let this computer {}. To allow it, run this on {computer}: \
         seam allow \"{this_computer}\" {permission}",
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
