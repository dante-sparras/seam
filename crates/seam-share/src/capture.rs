#![allow(unsafe_code)]

use std::{
    cell::{Cell, RefCell},
    io,
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread::{self, JoinHandle},
};

use seam_core::ComputerId;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{
                GetKeyState, ToUnicodeEx, VK_CAPITAL, VK_CONTROL, VK_MENU, VK_NUMLOCK, VK_SHIFT,
            },
            WindowsAndMessaging::{
                CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                GetCursorPos, GetMessageW, HC_ACTION, HHOOK, HWND_TOPMOST, KBDLLHOOKSTRUCT,
                LLKHF_EXTENDED, LLKHF_UP, LWA_ALPHA, MSG, MSLLHOOKSTRUCT, PostMessageW,
                RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetCursor,
                SetLayeredWindowAttributes, SetTimer, SetWindowPos, SetWindowsHookExW, ShowWindow,
                UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_LBUTTONDOWN,
                WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE,
                WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER,
                WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, XBUTTON2,
            },
        },
    },
    core::{PCWSTR, w},
};

use crate::{
    main_side::{Effect, MainSide, Moved, Verdict},
    windows_input::{
        MARK_OF_THE_SHARED_POINTER, is_down, is_window_in_front_out_of_reach, keyboard_of,
        layout_in_front, move_pointer_here, now, pointer, press_a_key_that_does_nothing,
        press_here, release_here, stay_awake, toggles,
    },
    wire::{Button, Stroke, ToOther},
};
use seam_screen::{PhysicalPixels, is_ordinary_desktop_shown};

const MARK_OF_AN_AGENT: usize = 0x5EA3_A6E7;
const ORDERS_ARRIVED: u32 = WM_APP + 1;
const TIME_BETWEEN_LOOKS: u32 = 500;
const LOOKS_BEFORE_RENEWING: u32 = 40;
const BLIND: i32 = 64;
const CONTROL_THAT_WINDOWS_ADDS_TO_ALTGR: u32 = 0x21D;

type Send = Box<dyn Fn(ComputerId, ToOther) + std::marker::Send>;
type Tell = Box<dyn Fn(bool) + std::marker::Send>;

enum Order {
    Perform(Vec<Effect>),
    Stop,
}

pub struct Capture {
    window: isize,
    orders: Mutex<mpsc::Sender<Order>>,
    thread: Option<JoinHandle<()>>,
}

struct Hooked {
    main: Arc<Mutex<MainSide>>,
    send: Send,
    away: Tell,
    locked: Tell,
    blind: HWND,
    keys: [u8; 256],
    was_used: Cell<bool>,
}

thread_local! {
    static HOOKED: RefCell<Option<Hooked>> = const { RefCell::new(None) };
}

struct Hooks(HHOOK, HHOOK);

impl Hooks {
    fn set() -> windows::core::Result<Self> {
        let program = unsafe { GetModuleHandleW(None) }?.into();
        let mouse = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(program), 0) }?;
        match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(program), 0) } {
            Ok(keyboard) => Ok(Self(mouse, keyboard)),
            Err(error) => {
                let _ = unsafe { UnhookWindowsHookEx(mouse) };
                Err(error)
            }
        }
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
        let _ = unsafe { UnhookWindowsHookEx(self.1) };
    }
}

impl Capture {
    pub fn start(
        main: Arc<Mutex<MainSide>>,
        send: impl Fn(ComputerId, ToOther) + std::marker::Send + 'static,
        away: impl Fn(bool) + std::marker::Send + 'static,
        locked: impl Fn(bool) + std::marker::Send + 'static,
    ) -> io::Result<Self> {
        let (orders, arriving) = mpsc::channel();
        let (started, is_started) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("capture".to_owned())
            .spawn(move || {
                let _physical_pixels = PhysicalPixels::on_this_thread();
                match create_blind().and_then(|blind| Ok((blind, Hooks::set()?))) {
                    Ok((blind, hooks)) => {
                        HOOKED.set(Some(Hooked {
                            main,
                            send: Box::new(send),
                            away: Box::new(away),
                            locked: Box::new(locked),
                            blind,
                            keys: [0; 256],
                            was_used: Cell::new(false),
                        }));
                        let _ = started.send(Ok(blind.0 as isize));
                        follow_orders(&arriving, hooks);
                        HOOKED.set(None);
                        let _ = unsafe { DestroyWindow(blind) };
                    }
                    Err(error) => {
                        let _ = started.send(Err(error));
                    }
                }
            })?;
        let window = is_started
            .recv()
            .map_err(|_| io::ErrorKind::BrokenPipe)?
            .map_err(io::Error::from)?;
        Ok(Self {
            window,
            orders: Mutex::new(orders),
            thread: Some(thread),
        })
    }

    pub fn perform(&self, effects: Vec<Effect>) {
        if !effects.is_empty() {
            self.order(Order::Perform(effects));
        }
    }

    fn order(&self, order: Order) {
        let orders = self.orders.lock().unwrap_or_else(PoisonError::into_inner);
        if orders.send(order).is_ok() {
            let window = HWND(self.window as *mut _);
            let _ = unsafe { PostMessageW(Some(window), ORDERS_ARRIVED, WPARAM(0), LPARAM(0)) };
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.order(Order::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn follow_orders(orders: &mpsc::Receiver<Order>, hooks: Hooks) {
    let mut hooks = hooks;
    let mut looks = 0_u32;
    unsafe { SetTimer(None, 0, TIME_BETWEEN_LOOKS, None) };
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 != -1 {
        if message.message == WM_TIMER {
            looks += 1;
            let windows_may_have_dropped_the_hooks = looks.is_multiple_of(LOOKS_BEFORE_RENEWING);
            if windows_may_have_dropped_the_hooks && let Ok(renewed) = Hooks::set() {
                hooks = renewed;
            }
            HOOKED.with_borrow_mut(|hooked| {
                if let Some(hooked) = hooked {
                    hooked.look_around();
                }
            });
        }
        unsafe { DispatchMessageW(&message) };
        for order in orders.try_iter() {
            match order {
                Order::Perform(effects) => {
                    HOOKED.with_borrow(|hooked| {
                        if let Some(hooked) = hooked {
                            hooked.perform(effects);
                        }
                    });
                }
                Order::Stop => {
                    drop(hooks);
                    return;
                }
            }
        }
    }
}

impl Hooked {
    fn look_around(&mut self) {
        let is_away = self.main().is_away();
        if !is_ordinary_desktop_shown() {
            self.keys = [0; 256];
            let effects = self.main().lose_the_desktop();
            return self.perform(effects);
        }
        if is_away && is_window_in_front_out_of_reach() {
            let effects = self.main().lose_the_desktop();
            return self.perform(effects);
        }
        if is_away && self.was_used.replace(false) {
            stay_awake();
        }
    }

    fn perform(&self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Send(to, message) => (self.send)(to, message),
                Effect::PointTo { x, y } => {
                    move_pointer_here(x, y);
                    if self.main().is_away() {
                        self.cover(x, y);
                    }
                }
                Effect::PressHere(stroke) => {
                    let is_still_held = self.main().holds(&stroke);
                    if is_still_held {
                        press_here(&stroke);
                    }
                }
                Effect::ReleaseHere(stroke) => release_here(&stroke),
                Effect::HidePointer => (self.away)(true),
                Effect::KeepMenusClosed => press_a_key_that_does_nothing(),
                Effect::Locked(is_locked) => (self.locked)(is_locked),
                Effect::ShowPointer => {
                    (self.away)(false);
                    let _ = unsafe { ShowWindow(self.blind, SW_HIDE) };
                }
            }
        }
    }

    fn cover(&self, x: i32, y: i32) {
        let _ = unsafe {
            SetWindowPos(
                self.blind,
                Some(HWND_TOPMOST),
                x - BLIND / 2,
                y - BLIND / 2,
                BLIND,
                BLIND,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
        move_pointer_here(x, y);
    }

    fn main(&self) -> std::sync::MutexGuard<'_, MainSide> {
        self.main.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn act_on(&self, act: impl FnOnce(&mut MainSide) -> (Verdict, Vec<Effect>)) -> Verdict {
        self.was_used.set(true);
        let (verdict, effects) = act(&mut self.main());
        self.perform(effects);
        verdict
    }

    fn mouse(&self, message: u32, event: &MSLLHOOKSTRUCT) -> Verdict {
        let data = (event.mouseData >> 16) as u16;
        let turn = i32::from(data.cast_signed());
        let extra = if data == XBUTTON2 {
            Button::Forward
        } else {
            Button::Back
        };
        let (button, is_down) = match message {
            WM_MOUSEMOVE => return self.moved(event.pt),
            WM_MOUSEWHEEL => return self.act_on(|main| main.wheel(turn, 0)),
            WM_MOUSEHWHEEL => return self.act_on(|main| main.wheel(0, turn)),
            WM_LBUTTONDOWN => (Button::Left, true),
            WM_LBUTTONUP => (Button::Left, false),
            WM_RBUTTONDOWN => (Button::Right, true),
            WM_RBUTTONUP => (Button::Right, false),
            WM_MBUTTONDOWN => (Button::Middle, true),
            WM_MBUTTONUP => (Button::Middle, false),
            WM_XBUTTONDOWN => (extra, true),
            WM_XBUTTONUP => (extra, false),
            _ => return Verdict::LetPass,
        };
        self.act_on(|main| main.button(button, is_down))
    }

    fn moved(&self, to: POINT) -> Verdict {
        if self.main().has_nothing_to_do_at((to.x, to.y)) {
            return Verdict::LetPass;
        }
        let mut from = POINT::default();
        let _ = unsafe { GetCursorPos(&mut from) };
        let is_away = self.main().is_away();
        if !is_away && self.main().holds_anything() {
            self.main().forget_what_is_up(is_down);
        }
        let moved = Moved {
            from: (from.x, from.y),
            to: (to.x, to.y),
            is_held_by_a_program: !is_away
                && (is_window_in_front_out_of_reach()
                    || pointer().is_none_or(|pointer| pointer.is_held_by_a_program)),
            toggles: toggles(),
            now: now(),
        };
        self.act_on(|main| main.moved(moved))
    }

    fn key(&mut self, event: &KBDLLHOOKSTRUCT) -> Verdict {
        let is_down = !event.flags.contains(LLKHF_UP);
        let key = (event.vkCode & 0xFF) as u16;
        self.remember(key, is_down);
        if event.scanCode == CONTROL_THAT_WINDOWS_ADDS_TO_ALTGR {
            self.main().altgr(is_down);
            return if self.main().is_away() {
                Verdict::Swallow
            } else {
                Verdict::LetPass
            };
        }
        let is_away = self.main().is_away();
        let layout = layout_in_front();
        if is_down {
            let mut main = self.main();
            if !is_away {
                main.forget_what_is_up(crate::windows_input::is_down);
            }
            if main.is_a_hotkey(key) {
                main.knows_toggles(toggles());
            }
        }
        let stroke = Stroke {
            key,
            scan: event.scanCode as u16,
            is_extended: event.flags.contains(LLKHF_EXTENDED),
            is_down,
            keyboard_layout: keyboard_of(layout),
            text: (is_away && is_down)
                .then(|| self.text_of(event, layout))
                .flatten(),
        };
        self.act_on(|main| main.key(stroke))
    }

    fn remember(&mut self, key: u16, is_down: bool) {
        let state = if is_down { 0x80 } else { 0 };
        self.keys[usize::from(key)] = state;
        for (both, one, other) in [
            (VK_SHIFT, 0xA0, 0xA1),
            (VK_CONTROL, 0xA2, 0xA3),
            (VK_MENU, 0xA4, 0xA5),
        ] {
            self.keys[usize::from(both.0)] = self.keys[one] | self.keys[other];
        }
        for toggle in [VK_CAPITAL, VK_NUMLOCK] {
            let is_on = unsafe { GetKeyState(toggle.0.into()) } & 1;
            self.keys[usize::from(toggle.0)] = u8::from(is_on != 0);
        }
    }

    fn text_of(
        &self,
        event: &KBDLLHOOKSTRUCT,
        layout: windows::Win32::UI::Input::KeyboardAndMouse::HKL,
    ) -> Option<String> {
        let is_down = |key: u16| self.keys[usize::from(key)] & 0x80 != 0;
        let is_altgr = is_down(VK_CONTROL.0) && is_down(VK_MENU.0);
        let is_shortcut = !is_altgr && (is_down(VK_CONTROL.0) || is_down(VK_MENU.0));
        if is_shortcut || is_down(0x5B) || is_down(0x5C) {
            return None;
        }
        let mut text = [0; 8];
        let length = unsafe {
            ToUnicodeEx(
                event.vkCode,
                event.scanCode,
                &self.keys,
                &mut text,
                0,
                Some(layout),
            )
        };
        let is_dead = length < 0;
        if is_dead {
            return Some(String::new());
        }
        let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
        let text = String::from_utf16(&text[..length.min(8)]).ok()?;
        (!text.chars().any(char::is_control)).then_some(text)
    }
}

fn is_seams_own(mark: usize) -> bool {
    [MARK_OF_AN_AGENT, MARK_OF_THE_SHARED_POINTER].contains(&(mark & 0xFFFF_FFFF))
}

unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, event: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = unsafe { &*(event.0 as *const MSLLHOOKSTRUCT) };
        if !is_seams_own(event.dwExtraInfo) {
            let verdict = HOOKED.with(|hooked| {
                let hooked = hooked.try_borrow().ok()?;
                Some(hooked.as_ref()?.mouse(message.0 as u32, event))
            });
            if verdict == Some(Verdict::Swallow) {
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, message, event) }
}

unsafe extern "system" fn on_key(code: i32, message: WPARAM, event: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = unsafe { &*(event.0 as *const KBDLLHOOKSTRUCT) };
        if !is_seams_own(event.dwExtraInfo) {
            let verdict = HOOKED.with(|hooked| {
                let mut hooked = hooked.try_borrow_mut().ok()?;
                Some(hooked.as_mut()?.key(event))
            });
            if verdict == Some(Verdict::Swallow) {
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, message, event) }
}

fn create_blind() -> windows::core::Result<HWND> {
    let program = unsafe { GetModuleHandleW(None) }?.into();
    let class = WNDCLASSW {
        lpfnWndProc: Some(respond),
        hInstance: program,
        lpszClassName: w!("SeamBlind"),
        ..Default::default()
    };
    unsafe { RegisterClassW(&class) };
    let window = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            w!("SeamBlind"),
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            BLIND,
            BLIND,
            None,
            None,
            Some(program),
            None,
        )
    }?;
    unsafe { SetLayeredWindowAttributes(window, COLORREF(0), 1, LWA_ALPHA) }?;
    Ok(window)
}

unsafe extern "system" fn respond(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    if message == WM_SETCURSOR {
        unsafe { SetCursor(None) };
        return LRESULT(1);
    }
    unsafe { DefWindowProcW(window, message, first, second) }
}
