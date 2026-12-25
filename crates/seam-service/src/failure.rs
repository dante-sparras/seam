use std::{fs, io, path::Path};

const FILE: &str = "last-failure.txt";

pub fn record(error: &anyhow::Error) {
    if let Ok(program) = std::env::current_exe() {
        let _ = fs::write(program.with_file_name(FILE), format!("{error:#}"));
    }
}

pub fn recorded_in(folder: &Path) -> String {
    fs::read_to_string(folder.join(FILE)).unwrap_or_else(|_| "it gave no reason".to_owned())
}

pub fn forget_in(folder: &Path) -> io::Result<()> {
    fs::remove_file(folder.join(FILE))
}
