use std::env;

use anyhow::{Context, bail};
use seam_core::{Instance, WINDOW_PROGRAM};

use crate::detached::{desktop_process, start_as_child_of};

pub fn open(instance: &Instance) -> anyhow::Result<()> {
    let desktop = desktop_process().context(
        "the window needs the desktop of the signed-in person, and there is none in this session",
    )?;
    let program = env::current_exe()?.with_file_name(WINDOW_PROGRAM);
    if !program.exists() {
        bail!("{} is missing", program.display());
    }
    let arguments = ["--instance".to_owned(), instance.to_string()];
    start_as_child_of(desktop, &program, &arguments)
        .with_context(|| format!("cannot start {}", program.display()))
}
