#![allow(unsafe_code)]

use std::{io, sync::mpsc, thread};

use windows::{
    Win32::{
        Foundation::HWND,
        System::SystemInformation::{GetTickCount, GetTickCount64},
        UI::{
            Input::{
                GetRawInputData, HRAWINPUT, KeyboardAndMouse::GetLastInputInfo,
                KeyboardAndMouse::LASTINPUTINFO, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
                RID_INPUT, RIDEV_INPUTSINK, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
                RegisterRawInputDevices,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG, WINDOW_EX_STYLE,
                WINDOW_STYLE, WM_INPUT,
            },
        },
    },
    core::w,
};

pub const MARK_OF_AN_AGENT: u32 = 0x5EA3_A6E7;

const GENERIC_DESKTOP: u16 = 1;
const MOUSE: u16 = 2;
const KEYBOARD: u16 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Person,
    Agent,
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

pub fn listen(hear: impl Fn(Source) + Send + 'static) -> io::Result<()> {
    let (started, is_started) = mpsc::channel();
    thread::Builder::new()
        .name("input-watch".to_owned())
        .spawn(move || match register() {
            Ok(_window) => {
                let _ = started.send(Ok(()));
                hear_every_input(&hear);
            }
            Err(error) => {
                let _ = started.send(Err(error));
            }
        })?;
    is_started
        .recv()
        .map_err(|_| io::ErrorKind::BrokenPipe)?
        .map_err(io::Error::from)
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
    let devices = [MOUSE, KEYBOARD].map(|device| RAWINPUTDEVICE {
        usUsagePage: GENERIC_DESKTOP,
        usUsage: device,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: window,
    });
    unsafe { RegisterRawInputDevices(&devices, size_of::<RAWINPUTDEVICE>() as u32) }?;
    Ok(window)
}

fn hear_every_input(hear: &impl Fn(Source)) {
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message == WM_INPUT
            && let Some(source) = source_of(HRAWINPUT(message.lParam.0 as *mut _))
        {
            hear(source);
        }
        unsafe { DispatchMessageW(&message) };
    }
}

fn source_of(handle: HRAWINPUT) -> Option<Source> {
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
