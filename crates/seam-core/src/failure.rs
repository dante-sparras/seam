use std::{fs, io, path::Path};

const FILE: &str = "last-failure.txt";

pub fn record_failure(folder: &Path, reason: &str) {
    let _ = fs::create_dir_all(folder);
    let _ = fs::write(folder.join(FILE), reason);
}

pub fn recorded_failure(folder: &Path) -> Option<String> {
    fs::read_to_string(folder.join(FILE)).ok()
}

pub fn forget_failure(folder: &Path) -> io::Result<()> {
    match fs::remove_file(folder.join(FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
