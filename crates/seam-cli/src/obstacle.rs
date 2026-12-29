use seam_core::{ComputerName, Obstacle, Permission};

pub fn explain(computer: &ComputerName, obstacle: &Obstacle) -> String {
    match obstacle {
        Obstacle::NotConnected => format!("{computer} is not connected"),
        Obstacle::NoAnswer => format!("{computer} did not answer"),
        Obstacle::PersonActive => format!(
            "user is active on {computer}. Try again later, or wait up to 60 seconds for them to be idle, with --wait or the argument wait"
        ),
        Obstacle::StoppedByThePerson => format!(
            "the person on {computer} has stopped all agents. Only they can let agents back"
        ),
        Obstacle::PersonTookOver => format!(
            "the person on {computer} took over, so only part of it may have happened. Look before you go on"
        ),
        Obstacle::Failed { reason } => format!("{computer} could not do it: {reason}"),
        Obstacle::Refused {
            permission,
            known_as,
        } => format!(
            "{computer} does not let this computer {}. To allow it, run this on {computer}: \
             seam allow \"{known_as}\" {permission}",
            deed(*permission)
        ),
    }
}

pub fn deed(permission: Permission) -> &'static str {
    match permission {
        Permission::See => "see it",
        Permission::Control => "control it",
        Permission::SecureDesktop => "use its login screen and approval prompts",
        Permission::Share => "share its mouse, keyboard and clipboard with it",
    }
}
