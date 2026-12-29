#![allow(unsafe_code)]

use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, WPARAM},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{
            FindWindowW, ICON_BIG, ICON_SMALL, SW_RESTORE, SendMessageW, SetForegroundWindow,
            ShowWindow, WM_SETICON,
        },
    },
    core::{HSTRING, w},
};

pub fn is_first_window_called(title: &str) -> bool {
    let name = HSTRING::from(format!(r"Local\window of {title}"));
    let mutex = unsafe { CreateMutexW(None, false, &name) };
    let is_another_there = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let _stays_open_until_this_program_ends = mutex;
    !is_another_there
}

pub fn bring_to_front(title: &str) {
    let found = unsafe { FindWindowW(w!("WinUIDesktopWin32WindowClass"), &HSTRING::from(title)) };
    if let Ok(window) = found {
        let _ = unsafe { ShowWindow(window, SW_RESTORE) };
        let _ = unsafe { SetForegroundWindow(window) };
    }
}

pub fn give_icon(window: *mut core::ffi::c_void) {
    for (kind, size) in [(ICON_SMALL, 16), (ICON_BIG, 32)] {
        if let Some(icon) = seam_tray::icon_that_stays(size) {
            let (kind, icon) = (WPARAM(kind as usize), LPARAM(icon));
            unsafe { SendMessageW(HWND(window), WM_SETICON, Some(kind), Some(icon)) };
        }
    }
}
