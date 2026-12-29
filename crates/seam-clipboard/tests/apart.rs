#![allow(unsafe_code, clippy::unwrap_used)]

use seam_clipboard::{Clipboard, Contents, WindowsClipboard};
use seam_screen::png_from_bgrx;
use windows::{
    Win32::{
        Foundation::{GENERIC_ALL, HANDLE},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock},
            StationsAndDesktops::{
                CreateDesktopW, CreateWindowStationW, SetProcessWindowStation, SetThreadDesktop,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

fn use_a_clipboard_apart_from_the_person() {
    unsafe {
        let station = CreateWindowStationW(PCWSTR::null(), 0, GENERIC_ALL.0, None).unwrap();
        SetProcessWindowStation(station).unwrap();
        let desktop = CreateDesktopW(
            w!("seam-clipboard-test"),
            PCWSTR::null(),
            None,
            Default::default(),
            GENERIC_ALL.0,
            None,
        )
        .unwrap();
        SetThreadDesktop(desktop).unwrap();
    }
}

fn copy_as_a_password_manager_does(mark: &str) {
    let put = |format: u32, bytes: &[u8]| unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len()).unwrap();
        let start = GlobalLock(memory).cast::<u8>();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), start, bytes.len());
        let _ = GlobalUnlock(memory);
        SetClipboardData(format, Some(HANDLE(memory.0))).unwrap();
    };
    unsafe {
        OpenClipboard(None).unwrap();
        EmptyClipboard().unwrap();
        put(13, &[b'x', 0, 0, 0]);
        put(RegisterClipboardFormatW(&HSTRING::from(mark)), &[0; 4]);
        CloseClipboard().unwrap();
    }
}

#[test]
fn text_and_pictures_come_back_as_they_were_and_secrets_never_do() {
    use_a_clipboard_apart_from_the_person();
    let clipboard = WindowsClipboard;
    assert!(clipboard.read().unwrap().is_empty());

    let text = Contents {
        text: Some("hej å 😀\r\nline two".to_owned()),
        image: None,
    };
    let write = |contents| {
        clipboard
            .write(contents, clipboard.sequence())
            .unwrap()
            .unwrap()
    };
    let sequence = write(&text);
    assert_eq!(clipboard.sequence(), sequence);
    assert!(clipboard.read().unwrap() == text);

    let both = Contents {
        text: Some("a cell".to_owned()),
        image: Some(png_from_bgrx(2, 1, &[255, 0, 0, 0, 0, 128, 255, 0]).unwrap()),
    };
    assert_ne!(write(&both), sequence);
    assert!(clipboard.read().unwrap() == both);
    assert_eq!(clipboard.write(&text, sequence).unwrap(), None);
    assert!(clipboard.read().unwrap() == both);

    for mark in [
        "ExcludeClipboardContentFromMonitorProcessing",
        "Clipboard Viewer Ignore",
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
    ] {
        copy_as_a_password_manager_does(mark);
        assert!(clipboard.read().unwrap().is_empty(), "{mark}");
    }
}
