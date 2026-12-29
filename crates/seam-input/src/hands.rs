#![allow(unsafe_code)]

use std::io;

use seam_core::{Direction, MouseButton, is_a_program_of_seam_for_the_person};
use seam_screen::{PhysicalPixels, is_ordinary_desktop_shown};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, POINT},
    Security::TOKEN_QUERY,
    System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS,
            KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC,
            MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
            MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
            MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
            MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VK_RETURN, VK_TAB,
        },
        WindowsAndMessaging::{
            GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, SM_CXVIRTUALSCREEN,
            SM_CYVIRTUALSCREEN, SM_SWAPBUTTON, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WHEEL_DELTA,
            WindowFromPoint,
        },
    },
};

use crate::{
    keys::{in_order_of_pressing, is_extended},
    plan::{Place, Unit},
    raw_input::MARK_OF_AN_AGENT,
    real::Hands,
};

const WHOLE_DESKTOP: i64 = 65_536;

pub struct WindowsHands;

impl Hands for WindowsHands {
    fn may_reach(&self, unit: &Unit) -> Result<(), String> {
        let _physical_pixels = PhysicalPixels::on_this_thread();
        if !is_ordinary_desktop_shown() {
            return Err("its screen is locked or shows an administrator prompt".to_owned());
        }
        let window = match unit {
            Unit::ClickAt(place, _) | Unit::ScrollAt(place, _) => unsafe {
                WindowFromPoint(POINT {
                    x: place.left,
                    y: place.top,
                })
            },
            Unit::Press(_) | Unit::Write(_) => unsafe { GetForegroundWindow() },
        };
        if is_only_for_the_person(window) {
            return Err("only the person may use Seam's own windows".to_owned());
        }
        if runs_as_administrator(window) {
            return Err("that window runs as administrator".to_owned());
        }
        Ok(())
    }

    fn focused_window(&self) -> usize {
        unsafe { GetForegroundWindow() }.0 as usize
    }

    fn person_holds_something(&self) -> bool {
        (1..=0xFE).any(|key| unsafe { GetAsyncKeyState(key) } < 0)
    }

    fn send(&self, unit: &Unit) -> io::Result<()> {
        let _physical_pixels = PhysicalPixels::on_this_thread();
        send_as_one(&inputs_of(unit)?)
    }
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

fn is_only_for_the_person(window: HWND) -> bool {
    is_a_program_of_seam_for_the_person(process_of(window))
}

fn runs_as_administrator(window: HWND) -> bool {
    let process = process_of(window);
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

fn inputs_of(unit: &Unit) -> io::Result<Vec<INPUT>> {
    Ok(match unit {
        Unit::ClickAt(place, button) => {
            let (down, up) = match as_the_person_sees_it(*button) {
                MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
                MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
                MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            };
            vec![point_to(*place), mouse(down, 0), mouse(up, 0)]
        }
        Unit::ScrollAt(place, direction) => {
            let turn = WHEEL_DELTA as i32;
            let wheel = match direction {
                Direction::Up => mouse(MOUSEEVENTF_WHEEL, turn),
                Direction::Down => mouse(MOUSEEVENTF_WHEEL, -turn),
                Direction::Right => mouse(MOUSEEVENTF_HWHEEL, turn),
                Direction::Left => mouse(MOUSEEVENTF_HWHEEL, -turn),
            };
            vec![point_to(*place), wheel]
        }
        Unit::Press(keys) => {
            let keys = in_order_of_pressing(keys).map_err(io::Error::other)?;
            let downs = keys.iter().map(|key| virtual_key(*key, false));
            let ups = keys.iter().rev().map(|key| virtual_key(*key, true));
            downs.chain(ups).collect()
        }
        Unit::Write(text) => text.chars().flat_map(typed).collect(),
    })
}

fn typed(character: char) -> Vec<INPUT> {
    let whole_key = |key| vec![virtual_key(key, false), virtual_key(key, true)];
    match character {
        '\n' => whole_key(VK_RETURN),
        '\t' => whole_key(VK_TAB),
        _ => {
            let mut units = [0; 2];
            let units = character.encode_utf16(&mut units);
            let both = |unit: &u16| [text_unit(*unit, false), text_unit(*unit, true)];
            units.iter().flat_map(both).collect()
        }
    }
}

fn as_the_person_sees_it(button: MouseButton) -> MouseButton {
    let are_swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    match button {
        MouseButton::Left if are_swapped => MouseButton::Right,
        MouseButton::Right if are_swapped => MouseButton::Left,
        other => other,
    }
}

fn point_to(Place { left, top }: Place) -> INPUT {
    let metric = |index| i64::from(unsafe { GetSystemMetrics(index) });
    let scaled = |position: i32, start: i64, length: i64| {
        let middle_of_the_pixel = (i64::from(position) - start) * 2 + 1;
        i32::try_from(middle_of_the_pixel * WHOLE_DESKTOP / (length.max(1) * 2)).unwrap_or(0)
    };
    let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    let mut input = mouse(flags, 0);
    input.Anonymous.mi.dx = scaled(left, metric(SM_XVIRTUALSCREEN), metric(SM_CXVIRTUALSCREEN));
    input.Anonymous.mi.dy = scaled(top, metric(SM_YVIRTUALSCREEN), metric(SM_CYVIRTUALSCREEN));
    input
}

fn mouse(flags: MOUSE_EVENT_FLAGS, wheel: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                mouseData: wheel.cast_unsigned(),
                dwFlags: flags,
                dwExtraInfo: MARK_OF_AN_AGENT as usize,
                ..Default::default()
            },
        },
    }
}

fn virtual_key(key: VIRTUAL_KEY, is_release: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS::default();
    if is_extended(key) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if is_release {
        flags |= KEYEVENTF_KEYUP;
    }
    let scan = unsafe { MapVirtualKeyW(key.0.into(), MAPVK_VK_TO_VSC) };
    keyboard(key, scan as u16, flags)
}

fn text_unit(unit: u16, is_release: bool) -> INPUT {
    let release = if is_release {
        KEYEVENTF_KEYUP
    } else {
        KEYBD_EVENT_FLAGS::default()
    };
    keyboard(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | release)
}

fn keyboard(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: scan,
                dwFlags: flags,
                dwExtraInfo: MARK_OF_AN_AGENT as usize,
                ..Default::default()
            },
        },
    }
}

fn send_as_one(inputs: &[INPUT]) -> io::Result<()> {
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) } as usize;
    if sent == inputs.len() {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    let releases: Vec<INPUT> = inputs.iter().copied().filter(is_release).collect();
    if sent > 0 && !releases.is_empty() {
        unsafe { SendInput(&releases, size_of::<INPUT>() as i32) };
    }
    Err(error)
}

fn is_release(input: &INPUT) -> bool {
    if input.r#type == INPUT_KEYBOARD {
        let flags = unsafe { input.Anonymous.ki.dwFlags };
        return flags.contains(KEYEVENTF_KEYUP);
    }
    let flags = unsafe { input.Anonymous.mi.dwFlags };
    [
        MOUSEEVENTF_LEFTUP,
        MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_MIDDLEUP,
    ]
    .contains(&flags)
}
