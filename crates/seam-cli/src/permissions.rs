use std::process::ExitCode;

use anyhow::{Context, bail};
use clap::Args;
use seam_core::{
    Change, ComputerId, ComputerName, Instance, Permission, PermissionStore, Permissions,
    UnknownPermission,
};
use seam_ipc::Computer;
use serde::Serialize;

use crate::{
    app::RunningApp,
    elevation,
    obstacle::{deed, explain},
};

#[derive(Serialize)]
pub struct Answer {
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

    let changed = app.computer(&id.to_string()).await.with_context(|| {
        format!(
            "{name} was unpaired in the meantime. To take away what it may do, run: \
             seam unpair {id} --instance {instance}"
        )
    })?;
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

pub fn take_all_away(instance: &Instance, computer: ComputerId) -> anyhow::Result<()> {
    let store = PermissionStore::of(instance);
    let given = store.permissions_of(computer);
    if given.is_empty() {
        return Ok(());
    }
    let all: Vec<_> = given.into_iter().map(Permission::name).collect();
    let all = all.join(" ");
    let arguments = format!("deny --instance {instance} --computer {computer} {all}");
    elevation::run_installed_service_program(instance, &arguments)?;
    if !store.permissions_of(computer).is_empty() {
        bail!("its permissions did not change");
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
    let answer = ask(&app, computer, permission).await?;
    if json {
        println!("{}", serde_json::to_string_pretty(&answer)?);
    } else if let Some(problem) = &answer.problem {
        eprintln!("{problem}");
    } else {
        println!(
            "{} lets this computer {}",
            answer.computer,
            deed(permission)
        );
    }
    Ok(if answer.allowed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

pub async fn ask(
    app: &RunningApp,
    computer: &str,
    permission: Permission,
) -> anyhow::Result<Answer> {
    let Computer { id, name, .. } = app.computer(computer).await?;
    let problem = app
        .check(id, permission)
        .await?
        .err()
        .map(|obstacle| explain(&name, &obstacle));
    Ok(Answer {
        computer: name,
        permission,
        allowed: problem.is_none(),
        problem,
    })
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
