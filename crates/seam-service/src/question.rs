#![allow(unsafe_code)]

use windows::{
    Win32::UI::WindowsAndMessaging::{
        IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW,
    },
    core::{HSTRING, w},
};

pub fn person_says_yes(question: &str) -> bool {
    let style = MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST;
    let answer = unsafe { MessageBoxW(None, &HSTRING::from(question), w!("Seam"), style) };
    answer == IDYES
}
