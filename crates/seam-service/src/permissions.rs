use anyhow::{Context, bail};
use seam_core::{Change, ComputerId, ComputerName, Instance, Permission, PermissionStore};

use crate::question::person_says_yes;

pub fn allow(
    instance: &Instance,
    computer: ComputerId,
    name: &ComputerName,
    permissions: &[Permission],
) -> anyhow::Result<()> {
    let changeable = PermissionStore::of(instance)
        .open_to_change(computer)
        .context("cannot change permissions. Run this as an administrator")?;
    if !person_says_yes(&question(computer, name, permissions)) {
        bail!("the person said no");
    }
    for permission in permissions {
        changeable.change(Change::Allow, *permission)?;
    }
    Ok(())
}

pub fn deny(
    instance: &Instance,
    computer: ComputerId,
    permissions: &[Permission],
) -> anyhow::Result<()> {
    let changeable = PermissionStore::of(instance)
        .open_to_change(computer)
        .context("cannot change permissions. Run this as an administrator")?;
    for permission in permissions {
        changeable.change(Change::Deny, *permission)?;
    }
    Ok(())
}

fn question(computer: ComputerId, name: &ComputerName, permissions: &[Permission]) -> String {
    let deeds: String = permissions
        .iter()
        .map(|permission| format!("\n    •  {}", deed(*permission)))
        .collect();
    format!(
        "Let the computer called {name}, and the agents on it, do this to this computer?\n{deeds}\n\n\
         Its key starts with {}. To be sure it is the right computer, run \"seam status\" on it \
         and compare.",
        computer.start()
    )
}

fn deed(permission: Permission) -> &'static str {
    match permission {
        Permission::See => "See the screen",
        Permission::Control => "Use the mouse and keyboard",
        Permission::SecureDesktop => "Use the login screen and administrator prompts",
    }
}
