#![allow(unsafe_code)]

use std::{io, path::PathBuf};

use crate::Instance;
use windows::{
    Win32::{
        Foundation::CloseHandle,
        System::{
            Com::CoTaskMemFree,
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
        UI::Shell::{FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    },
    core::PWSTR,
};

pub const SERVICE_PROGRAM: &str = "seam-service.exe";
pub const APP_PROGRAM: &str = "seam-app.exe";
pub const WINDOW_PROGRAM: &str = "seam-window.exe";

fn program_files() -> io::Result<PathBuf> {
    let path = unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }?;
    let text = unsafe { path.to_string() };
    unsafe { CoTaskMemFree(Some(path.as_ptr().cast())) };
    Ok(PathBuf::from(text.map_err(io::Error::other)?))
}

pub fn folder_only_administrators_can_change(instance: &Instance) -> io::Result<PathBuf> {
    Ok(program_files()?.join("Seam").join(instance.to_string()))
}

pub fn is_a_program_of_seam_for_the_person(process: u32) -> bool {
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) })
    else {
        return false;
    };
    let mut path = [0; 1024];
    let mut length = path.len() as u32;
    let found = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        )
    };
    let _ = unsafe { CloseHandle(process) };
    let path = String::from_utf16_lossy(&path[..length as usize]);
    let name = path.rsplit('\\').next().unwrap_or_default();
    let own = [SERVICE_PROGRAM, APP_PROGRAM, WINDOW_PROGRAM];
    found.is_ok() && own.iter().any(|own| name.eq_ignore_ascii_case(own))
}
