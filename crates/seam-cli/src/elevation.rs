#![allow(unsafe_code)]

use std::path::PathBuf;

use anyhow::{Context, bail};
use seam_core::{Instance, SERVICE_PROGRAM, folder_only_administrators_can_change};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0},
        System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
        UI::{
            Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_HIDE,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

struct RunningProcess(HANDLE);

impl Drop for RunningProcess {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub fn run_installed_service_program(instance: &Instance, arguments: &str) -> anyhow::Result<()> {
    let program = HSTRING::from(installed_service_program(instance)?.as_os_str());
    let arguments = HSTRING::from(arguments);
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    if let Err(error) = unsafe { ShellExecuteExW(&mut request) } {
        if error.code() == ERROR_CANCELLED.to_hresult() {
            bail!("an administrator did not approve it");
        }
        return Err(error).context("cannot ask for an administrator's approval");
    }
    let process = RunningProcess(request.hProcess);
    let mut code = 0;
    let ended = unsafe { WaitForSingleObject(process.0, INFINITE) } == WAIT_OBJECT_0;
    unsafe { GetExitCodeProcess(process.0, &mut code) }?;
    if !ended || code != 0 {
        bail!(
            "nothing changed. The question was answered with no, or the installed service is older \
             than this Seam. To update it, run as an administrator: seam-service update --instance {instance}"
        );
    }
    Ok(())
}

fn installed_service_program(instance: &Instance) -> anyhow::Result<PathBuf> {
    let installed = folder_only_administrators_can_change(instance)?.join(SERVICE_PROGRAM);
    if !installed.exists() {
        bail!("permissions can only be changed once Seam's service is installed on this computer");
    }
    Ok(installed)
}
