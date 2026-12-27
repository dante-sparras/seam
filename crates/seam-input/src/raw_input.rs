#![allow(unsafe_code)]

use std::{io, sync::mpsc, thread, time::Duration};

use windows::{
    Win32::{
        Foundation::HWND,
        System::SystemInformation::{GetTickCount, GetTickCount64},
        UI::{
            Input::{
                GetRawInputData, HRAWINPUT, KeyboardAndMouse::GetLastInputInfo,
                KeyboardAndMouse::LASTINPUTINFO, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
                RID_HEADER, RID_INPUT, RIDEV_INPUTSINK, RIM_TYPEHID, RIM_TYPEKEYBOARD,
                RIM_TYPEMOUSE, RegisterRawInputDevices,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DispatchMessageW, GetMessageW, HWND_MESSAGE, IsWindow, MSG,
                SetTimer, WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT,
            },
        },
    },
    core::w,
};

use crate::ledger::Source;

pub const MARK_OF_AN_AGENT: u32 = 0x5EA3_A6E7;

const MILLISECONDS_BETWEEN_CHECKS: u32 = 100;
const PAUSE_BETWEEN_TRIES: Duration = Duration::from_secs(1);
const GENERIC_DESKTOP: u16 = 1;
const MOUSE: u16 = 2;
const KEYBOARD: u16 = 6;
const DIGITIZER: u16 = 0x0D;
const PEN: u16 = 2;
const TOUCH_SCREEN: u16 = 4;
const TOUCHPAD: u16 = 5;

pub trait Listener: Send + 'static {
    fn hear(&self, source: Source);
    fn check(&self);
}

pub fn now() -> u64 {
    unsafe { GetTickCount64() }
}

pub fn last_input_in_this_session() -> u64 {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    let now = now();
    if !unsafe { GetLastInputInfo(&mut last) }.as_bool() {
        return now;
    }
    let ago = unsafe { GetTickCount() }.wrapping_sub(last.dwTime);
    now.saturating_sub(ago.into())
}

pub fn listen(listener: impl Listener) -> io::Result<()> {
    let (started, is_started) = mpsc::channel();
    thread::Builder::new()
        .name("input-watch".to_owned())
        .spawn(move || {
            let mut window = match register() {
                Ok(window) => window,
                Err(error) => {
                    let _ = started.send(Err(error));
                    return;
                }
            };
            let _ = started.send(Ok(()));
            loop {
                hear_until_closed(window, &listener);
                window = register_again();
            }
        })?;
    is_started
        .recv()
        .map_err(|_| io::ErrorKind::BrokenPipe)?
        .map_err(io::Error::from)
}

fn register_again() -> HWND {
    loop {
        if let Ok(window) = register() {
            return window;
        }
        thread::sleep(PAUSE_BETWEEN_TRIES);
    }
}

fn register() -> windows::core::Result<HWND> {
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            None,
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }?;
    let devices = [
        (GENERIC_DESKTOP, MOUSE),
        (GENERIC_DESKTOP, KEYBOARD),
        (DIGITIZER, PEN),
        (DIGITIZER, TOUCH_SCREEN),
        (DIGITIZER, TOUCHPAD),
    ]
    .map(|(page, device)| RAWINPUTDEVICE {
        usUsagePage: page,
        usUsage: device,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: window,
    });
    unsafe { RegisterRawInputDevices(&devices, size_of::<RAWINPUTDEVICE>() as u32) }?;
    if unsafe { SetTimer(Some(window), 1, MILLISECONDS_BETWEEN_CHECKS, None) } == 0 {
        return Err(windows::core::Error::from_thread());
    }
    Ok(window)
}

fn hear_until_closed(window: HWND, listener: &impl Listener) {
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message == WM_INPUT
            && let Some(source) = source_of(HRAWINPUT(message.lParam.0 as *mut _))
        {
            listener.hear(source);
        }
        listener.check();
        unsafe { DispatchMessageW(&message) };
        if !unsafe { IsWindow(Some(window)) }.as_bool() {
            return;
        }
    }
}

fn source_of(handle: HRAWINPUT) -> Option<Source> {
    let mut header = RAWINPUTHEADER::default();
    let mut size = size_of::<RAWINPUTHEADER>() as u32;
    let copied = unsafe {
        GetRawInputData(
            handle,
            RID_HEADER,
            Some((&raw mut header).cast()),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if copied == u32::MAX {
        return None;
    }
    if header.dwType == RIM_TYPEHID.0 {
        return Some(Source::Person);
    }

    let mut input = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let copied = unsafe {
        GetRawInputData(
            handle,
            RID_INPUT,
            Some((&raw mut input).cast()),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if copied == u32::MAX {
        return None;
    }
    let mark = if input.header.dwType == RIM_TYPEMOUSE.0 {
        unsafe { input.data.mouse.ulExtraInformation }
    } else if input.header.dwType == RIM_TYPEKEYBOARD.0 {
        unsafe { input.data.keyboard.ExtraInformation }
    } else {
        return None;
    };
    Some(if mark == MARK_OF_AN_AGENT {
        Source::Agent
    } else {
        Source::Person
    })
}
