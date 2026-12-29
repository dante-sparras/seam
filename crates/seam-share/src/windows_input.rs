#![allow(unsafe_code)]

use std::collections::HashMap;

use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, POINT, RECT},
    Security::TOKEN_QUERY,
    System::{
        Power::{ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState},
        SystemInformation::GetTickCount64,
        Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, GetKeyState, GetKeyboardLayout, HKL, INPUT, INPUT_0, INPUT_KEYBOARD,
            INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
            KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE,
            MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
            MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
            MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP,
            MOUSEINPUT, MapVirtualKeyExW, SendInput, VIRTUAL_KEY, VK_CAPITAL, VK_CONTROL, VK_LWIN,
            VK_MENU, VK_NUMLOCK, VK_RWIN, VK_SCROLL, VK_SHIFT, VkKeyScanExW,
        },
        WindowsAndMessaging::{
            CURSORINFO, GetClipCursor, GetCursorInfo, GetCursorPos, GetForegroundWindow,
            GetSystemMetrics, GetWindowThreadProcessId, MSG, PM_NOREMOVE, PeekMessageW,
            SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_MOUSEPRESENT, SM_XVIRTUALSCREEN,
            SM_YVIRTUALSCREEN, SetCursorPos, XBUTTON1, XBUTTON2,
        },
    },
};

use crate::{
    main_side::KEY_THAT_DOES_NOTHING,
    other_side::{Act, Pointer},
    wire::{Button, Stroke, ToMain, Toggles},
};

pub const MARK_OF_THE_SHARED_POINTER: usize = 0x5EA3_5A2E;

const WHOLE_DESKTOP: i64 = 65_536;

enum Pressed {
    Key(VIRTUAL_KEY, u16, bool),
    Character,
}

#[derive(Default)]
pub struct Hands {
    pressed: HashMap<(u16, bool), Pressed>,
}

impl Hands {
    pub fn perform(&mut self, acts: Vec<Act>) -> Vec<ToMain> {
        let mut told = Vec::new();
        for act in acts {
            match act {
                Act::PointTo { x, y } => send(&[point_to(x, y)]),
                Act::Push { right, down } => {
                    let mut push = mouse(MOUSEEVENTF_MOVE, 0);
                    push.Anonymous.mi.dx = right;
                    push.Anonymous.mi.dy = down;
                    send(&[push]);
                }
                Act::Button { button, is_down } => send(&[of_button(button, is_down)]),
                Act::Wheel { up, right } => {
                    let turns = [(MOUSEEVENTF_WHEEL, up), (MOUSEEVENTF_HWHEEL, right)];
                    for (kind, turn) in turns.into_iter().filter(|(_, turn)| *turn != 0) {
                        send(&[mouse(kind, turn.cast_unsigned())]);
                    }
                }
                Act::Key(stroke) => self.press(&stroke),
                Act::LetGo(stroke) => {
                    hide_the_release_of(&stroke);
                    self.press(&stroke);
                }
                Act::Toggle(wanted) => switch_to(wanted),
                Act::Tell(message) => told.push(message),
            }
        }
        told
    }

    fn press(&mut self, stroke: &Stroke) {
        let id = (stroke.key, stroke.is_extended);
        if !stroke.is_down {
            match self.pressed.remove(&id) {
                Some(Pressed::Key(key, scan, is_extended)) => {
                    send(&[key_input(key, scan, is_extended, true)]);
                }
                Some(Pressed::Character) => {}
                None => send(&[as_it_came(stroke)]),
            }
            return;
        }
        let here = layout_in_front();
        let is_same_layout = keyboard_of(here) == stroke.keyboard_layout;
        let text = stroke.text.as_deref().filter(|_| !is_same_layout);
        let pressed = match text {
            None => key_on(here, stroke, is_same_layout),
            Some(text) => single(text)
                .and_then(|unit| key_that_types(here, unit))
                .unwrap_or(Pressed::Character),
        };
        match &pressed {
            Pressed::Key(key, scan, is_extended) => {
                send(&[key_input(*key, *scan, *is_extended, false)]);
            }
            Pressed::Character => {
                for unit in text.unwrap_or_default().encode_utf16() {
                    send(&[character(unit, false), character(unit, true)]);
                }
            }
        }
        self.pressed.insert(id, pressed);
    }
}

pub fn pointer() -> Option<Pointer> {
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at) }.ok()?;
    Some(Pointer {
        at: (at.x, at.y),
        is_held_by_a_program: is_confined() || is_hidden(),
        now: now(),
    })
}

pub fn now() -> u64 {
    unsafe { GetTickCount64() }
}

pub fn is_down(key: u16) -> bool {
    let state = unsafe { GetAsyncKeyState(key.into()) };
    state < 0
}

pub fn is_window_in_front_out_of_reach() -> bool {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process)) };
    if process == 0 {
        return false;
    }
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) })
    else {
        return true;
    };
    let mut token = HANDLE::default();
    let is_out_of_reach = unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.is_err();
    if !is_out_of_reach {
        let _ = unsafe { CloseHandle(token) };
    }
    let _ = unsafe { CloseHandle(process) };
    is_out_of_reach
}

pub fn stay_awake() {
    unsafe { SetThreadExecutionState(ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED) };
}

pub fn release_here(stroke: &Stroke) {
    hide_the_release_of(stroke);
    press_here(stroke);
}

fn hide_the_release_of(stroke: &Stroke) {
    const MENU_KEYS: [u16; 5] = [0x5B, 0x5C, 0x12, 0xA4, 0xA5];
    if MENU_KEYS.contains(&stroke.key) {
        press_a_key_that_does_nothing();
    }
}

pub fn press_a_key_that_does_nothing() {
    let key = VIRTUAL_KEY(KEY_THAT_DOES_NOTHING);
    send(&[
        key_input(key, 0, false, false),
        key_input(key, 0, false, true),
    ]);
}

pub fn move_pointer_here(x: i32, y: i32) {
    let _ = unsafe { SetCursorPos(x, y) };
}

pub fn press_here(stroke: &Stroke) {
    send(&[as_it_came(stroke)]);
}

pub fn toggles() -> Toggles {
    let mut message = MSG::default();
    let _brings_the_state_of_the_keys_up_to_date =
        unsafe { PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE) };
    let is_on = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0.into()) } & 1 != 0;
    Toggles {
        caps: is_on(VK_CAPITAL),
        num: is_on(VK_NUMLOCK),
        scroll: is_on(VK_SCROLL),
    }
}

pub fn layout_in_front() -> HKL {
    let thread = unsafe { GetWindowThreadProcessId(GetForegroundWindow(), None) };
    unsafe { GetKeyboardLayout(thread) }
}

pub fn keyboard_of(layout: HKL) -> u32 {
    (layout.0 as usize as u32) >> 16
}

fn switch_to(wanted: Toggles) {
    let now = toggles();
    for (key, is_on, should_be_on) in [
        (VK_CAPITAL, now.caps, wanted.caps),
        (VK_NUMLOCK, now.num, wanted.num),
    ] {
        if is_on != should_be_on {
            let is_extended = key == VK_NUMLOCK;
            let scan = scan_of(key, layout_in_front());
            send(&[
                key_input(key, scan, is_extended, false),
                key_input(key, scan, is_extended, true),
            ]);
        }
    }
}

fn is_confined() -> bool {
    let mut clip = RECT::default();
    if unsafe { GetClipCursor(&mut clip) }.is_err() {
        return false;
    }
    let metric = |index| unsafe { GetSystemMetrics(index) };
    let (width, height) = (clip.right - clip.left, clip.bottom - clip.top);
    width < metric(SM_CXVIRTUALSCREEN) || height < metric(SM_CYVIRTUALSCREEN)
}

fn is_hidden() -> bool {
    let mut info = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    let has_a_mouse = unsafe { GetSystemMetrics(SM_MOUSEPRESENT) } != 0;
    has_a_mouse && unsafe { GetCursorInfo(&mut info) }.is_ok() && info.flags.0 == 0
}

fn key_on(here: HKL, stroke: &Stroke, is_same_layout: bool) -> Pressed {
    let key = VIRTUAL_KEY(stroke.key);
    let scan = if is_same_layout {
        stroke.scan
    } else {
        scan_of(key, here)
    };
    Pressed::Key(key, scan, stroke.is_extended)
}

fn key_that_types(here: HKL, unit: u16) -> Option<Pressed> {
    let found = unsafe { VkKeyScanExW(unit, here) };
    if found == -1 {
        return None;
    }
    let [key, needed] = found.to_le_bytes();
    let is_down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0.into()) } < 0;
    let has = [(1, VK_SHIFT), (2, VK_CONTROL), (4, VK_MENU)]
        .into_iter()
        .filter(|(_, key)| is_down(*key))
        .fold(0, |all, (bit, _)| all | bit);
    let key = VIRTUAL_KEY(key.into());
    (needed == has && !is_down(VK_LWIN) && !is_down(VK_RWIN))
        .then(|| Pressed::Key(key, scan_of(key, here), false))
}

fn single(text: &str) -> Option<u16> {
    let mut units = text.encode_utf16();
    let unit = units.next()?;
    units.next().is_none().then_some(unit)
}

fn scan_of(key: VIRTUAL_KEY, layout: HKL) -> u16 {
    unsafe { MapVirtualKeyExW(key.0.into(), MAPVK_VK_TO_VSC, Some(layout)) as u16 }
}

fn as_it_came(stroke: &Stroke) -> INPUT {
    key_input(
        VIRTUAL_KEY(stroke.key),
        stroke.scan,
        stroke.is_extended,
        !stroke.is_down,
    )
}

fn key_input(key: VIRTUAL_KEY, scan: u16, is_extended: bool, is_release: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS::default();
    if is_extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if is_release {
        flags |= KEYEVENTF_KEYUP;
    }
    keyboard(key, scan, flags)
}

fn character(unit: u16, is_release: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if is_release {
        flags |= KEYEVENTF_KEYUP;
    }
    keyboard(VIRTUAL_KEY(0), unit, flags)
}

fn keyboard(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: scan,
                dwFlags: flags,
                dwExtraInfo: MARK_OF_THE_SHARED_POINTER,
                ..Default::default()
            },
        },
    }
}

fn of_button(button: Button, is_down: bool) -> INPUT {
    let (down, up, data) = match button {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        Button::Back => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1),
        Button::Forward => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON2),
    };
    mouse(if is_down { down } else { up }, data.into())
}

fn point_to(x: i32, y: i32) -> INPUT {
    let metric = |index| i64::from(unsafe { GetSystemMetrics(index) });
    let scaled = |position: i32, start: i64, length: i64| {
        let middle_of_the_pixel = (i64::from(position) - start) * 2 + 1;
        i32::try_from(middle_of_the_pixel * WHOLE_DESKTOP / (length.max(1) * 2)).unwrap_or(0)
    };
    let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    let mut input = mouse(flags, 0);
    input.Anonymous.mi.dx = scaled(x, metric(SM_XVIRTUALSCREEN), metric(SM_CXVIRTUALSCREEN));
    input.Anonymous.mi.dy = scaled(y, metric(SM_YVIRTUALSCREEN), metric(SM_CYVIRTUALSCREEN));
    input
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                mouseData: data,
                dwFlags: flags,
                dwExtraInfo: MARK_OF_THE_SHARED_POINTER,
                ..Default::default()
            },
        },
    }
}

fn send(inputs: &[INPUT]) {
    unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
}
