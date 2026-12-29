use anyhow::{Context, bail};
use seam_core::{Change, ComputerId, ComputerName, Instance, Permission, PermissionStore};

use windows_registry::LOCAL_MACHINE;

use crate::question::person_says_yes;

const CAPTURE_QUESTION: &str = "Let the mouse and keyboard of this computer cross to your other computers also while a \
     program that runs as administrator is in front?\n\nSeam's service then takes over the mouse \
     and keyboard here for Seam. Any program of yours could ask it for the same, and see what you \
     type in such programs. Say yes only if you trust the programs you run.";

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

pub fn let_capture(instance: &Instance) -> anyhow::Result<()> {
    let store = PermissionStore::of(instance);
    store
        .change_capture(Change::Deny)
        .context("cannot change permissions. Run this as an administrator")?;
    if !person_says_yes(CAPTURE_QUESTION) {
        bail!("the person said no");
    }
    Ok(store.change_capture(Change::Allow)?)
}

pub fn stop_capture(instance: &Instance) -> anyhow::Result<()> {
    PermissionStore::of(instance)
        .change_capture(Change::Deny)
        .context("cannot change permissions. Run this as an administrator")
}

fn question(computer: ComputerId, name: &ComputerName, permissions: &[Permission]) -> String {
    let deeds: String = permissions
        .iter()
        .map(|permission| format!("\n    •  {}", deed(*permission)))
        .collect();
    let gives_the_keyboard = [Permission::Control, Permission::Share]
        .iter()
        .any(|permission| permissions.contains(permission));
    let warning = if gives_the_keyboard && approves_silently() {
        "\n\nWarning: Windows on this computer gives programs administrator rights without asking. \
         Whoever controls it can therefore change anything on it, also these permissions."
    } else {
        ""
    };
    let is_only_for_the_person = permissions == [Permission::Share];
    let agents = if is_only_for_the_person {
        ""
    } else {
        ", and the agents on it,"
    };
    format!(
        "Let the computer called {name}{agents} do this to this computer?\n{deeds}\n\n\
         Its key starts with {}. To be sure it is the right computer, run \"seam status\" on it \
         and compare.{warning}",
        computer.start()
    )
}

fn deed(permission: Permission) -> &'static str {
    match permission {
        Permission::See => "See the screen",
        Permission::Control => "Use the mouse and keyboard",
        Permission::SecureDesktop => "Use the login screen and administrator prompts",
        Permission::Share => {
            "Let its mouse and keyboard cross to this one, and share the clipboard"
        }
    }
}

fn approves_silently() -> bool {
    const POLICY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
    let policy = LOCAL_MACHINE.open(POLICY);
    let is_zero = |name: &str| {
        let value = policy
            .as_ref()
            .ok()
            .and_then(|policy| policy.get_u32(name).ok());
        value == Some(0)
    };
    is_zero("ConsentPromptBehaviorAdmin") || is_zero("EnableLUA")
}
