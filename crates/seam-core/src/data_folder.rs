use std::{io, path::PathBuf};

use crate::Instance;

pub const AGENT_LOG: &str = "agents.log";
pub const OLDER_AGENT_LOG: &str = "agents.old.log";

pub fn data_folder(instance: &Instance) -> io::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| io::Error::other("LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(local).join("Seam").join(instance.to_string()))
}
