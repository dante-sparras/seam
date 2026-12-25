#![allow(unsafe_code)]

use std::{io, path::PathBuf};

use crate::Instance;
use windows::Win32::{
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
};

pub const SERVICE_PROGRAM: &str = "seam-service.exe";

fn program_files() -> io::Result<PathBuf> {
    let path = unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }?;
    let text = unsafe { path.to_string() };
    unsafe { CoTaskMemFree(Some(path.as_ptr().cast())) };
    Ok(PathBuf::from(text.map_err(io::Error::other)?))
}

pub fn folder_only_administrators_can_change(instance: &Instance) -> io::Result<PathBuf> {
    Ok(program_files()?.join("Seam").join(instance.to_string()))
}
