use seam_core::{ComputerName, Obstacle, Permission};

pub fn explain(computer: &ComputerName, obstacle: &Obstacle) -> String {
    match obstacle {
        Obstacle::NotConnected => format!("{computer} is not connected"),
        Obstacle::NoAnswer => format!("{computer} did not answer"),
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
    }
}
