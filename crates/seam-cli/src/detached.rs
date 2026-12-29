#![allow(unsafe_code)]

use std::path::Path;

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::Threading::{
            CreateProcessW, DETACHED_PROCESS, DeleteProcThreadAttributeList,
            EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList,
            LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcess, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS,
            PROCESS_CREATE_PROCESS, PROCESS_INFORMATION, STARTUPINFOEXW, STARTUPINFOW,
            UpdateProcThreadAttribute,
        },
        UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId},
    },
    core::{HSTRING, PWSTR, Result},
};

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub fn desktop_process() -> Option<u32> {
    let mut process = 0;
    let thread = unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut process)) };
    (thread != 0).then_some(process)
}

fn command_line(program: &Path, arguments: &[String]) -> String {
    let quoted = arguments.iter().map(|argument| format!(" \"{argument}\""));
    format!("\"{}\"{}", program.display(), quoted.collect::<String>())
}

pub fn start_as_child_of(parent: u32, program: &Path, arguments: &[String]) -> Result<()> {
    let line = command_line(program, arguments);
    let parent = Handle(unsafe { OpenProcess(PROCESS_CREATE_PROCESS, false, parent) }?);
    let mut size = 0;
    let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut size) };
    let mut room = vec![0_usize; size.div_ceil(size_of::<usize>())];
    let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr().cast());
    unsafe {
        InitializeProcThreadAttributeList(Some(list), 1, None, &mut size)?;
        let started = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
            Some((&raw const parent.0).cast()),
            size_of::<HANDLE>(),
            None,
            None,
        )
        .and_then(|()| start_with(program, &line, list));
        DeleteProcThreadAttributeList(list);
        started
    }
}

fn start_with(program: &Path, line: &str, list: LPPROC_THREAD_ATTRIBUTE_LIST) -> Result<()> {
    let startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of::<STARTUPINFOEXW>() as u32,
            ..Default::default()
        },
        lpAttributeList: list,
    };
    let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let folder = HSTRING::from(program.parent().unwrap_or(program));
    let mut started = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            &HSTRING::from(program),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            EXTENDED_STARTUPINFO_PRESENT | DETACHED_PROCESS,
            None,
            &folder,
            &startup.StartupInfo,
            &mut started,
        )
    }?;
    drop((Handle(started.hProcess), Handle(started.hThread)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_with_spaces_stay_one_argument() {
        let arguments = ["--name".to_owned(), "my laptop".to_owned()];

        assert_eq!(
            command_line(Path::new(r"C:\My Programs\seam-app.exe"), &arguments),
            r#""C:\My Programs\seam-app.exe" "--name" "my laptop""#
        );
    }
}
