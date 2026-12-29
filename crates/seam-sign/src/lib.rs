#![allow(unsafe_code)]

mod nameplate;

pub use nameplate::show_name_on;

use std::{
    io,
    sync::{Mutex, PoisonError, mpsc},
    thread,
};

use seam_core::{KeyCombination, Modifier};
use seam_input::virtual_key_of;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateRoundRectRgn,
            CreateSolidBrush, DEFAULT_CHARSET, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX,
            DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FF_DONTCARE, FW_SEMIBOLD,
            FillRect, GetDC, GetTextExtentPoint32W, HFONT, InvalidateRect, OUT_DEFAULT_PRECIS,
            PAINTSTRUCT, ReleaseDC, SelectObject, SetBkMode, SetTextColor, SetWindowRgn,
            TRANSPARENT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetThreadDpiAwarenessContext,
            },
            Input::KeyboardAndMouse::{
                HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
                RegisterHotKey, UnregisterHotKey,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
                GetSystemMetrics, GetWindowTextW, HWND_TOPMOST, LWA_ALPHA, MSG, PostMessageW,
                RegisterClassW, SM_CXSCREEN, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
                SetLayeredWindowAttributes, SetWindowPos, SetWindowTextW, ShowWindow, WM_APP,
                WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY, WM_PAINT, WNDCLASSW,
                WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
                WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const ORDERS_ARRIVED: u32 = WM_APP + 1;
const SCREEN_CHANGED: u32 = WM_APP + 2;
const HOTKEYS: [i32; 2] = [1, 2];
const BACKGROUND: COLORREF = COLORREF(0x0024_1C8F);
const FOREGROUND: COLORREF = COLORREF(0x00FF_FFFF);
const MOSTLY_OPAQUE: u8 = 235;
const NORMAL_DPI: i32 = 96;
const FONT_HEIGHT: i32 = 18;
const HEIGHT: i32 = 32;
const SIDE: i32 = 18;

enum Order {
    Show(String),
    Hide,
    UseHotkey(HotkeyCode, mpsc::Sender<Result<(), String>>),
}

#[derive(Clone, Copy)]
struct HotkeyCode {
    modifiers: HOT_KEY_MODIFIERS,
    key: u32,
}

pub struct Sign {
    window: isize,
    orders: Mutex<mpsc::Sender<Order>>,
}

impl Sign {
    pub fn start(on_hotkey: impl Fn() + Send + 'static) -> io::Result<Self> {
        let (orders, arriving) = mpsc::channel();
        let (started, is_started) = mpsc::channel();
        thread::Builder::new()
            .name("sign".to_owned())
            .spawn(move || match create_window() {
                Ok(window) => {
                    let _ = started.send(Ok(window.0 as isize));
                    follow_orders(window, &arriving, &on_hotkey);
                }
                Err(error) => {
                    let _ = started.send(Err(error));
                }
            })?;
        let window = is_started
            .recv()
            .map_err(|_| io::ErrorKind::BrokenPipe)?
            .map_err(io::Error::from)?;
        Ok(Self {
            window,
            orders: Mutex::new(orders),
        })
    }

    pub fn show(&self, text: &str) {
        self.order(Order::Show(text.to_owned()));
    }

    pub fn hide(&self) {
        self.order(Order::Hide);
    }

    pub fn use_hotkey(&self, keys: &KeyCombination) -> Result<(), String> {
        let code = code_of(keys)?;
        let (answer, answered) = mpsc::channel();
        self.order(Order::UseHotkey(code, answer));
        answered
            .recv()
            .unwrap_or_else(|_| Err("the sign has stopped".to_owned()))
    }

    fn order(&self, order: Order) {
        let orders = self.orders.lock().unwrap_or_else(PoisonError::into_inner);
        if orders.send(order).is_ok() {
            let window = HWND(self.window as *mut _);
            let _ = unsafe { PostMessageW(Some(window), ORDERS_ARRIVED, WPARAM(0), LPARAM(0)) };
        }
    }
}

fn code_of(keys: &KeyCombination) -> Result<HotkeyCode, String> {
    let modifiers = keys.modifiers.iter().map(|modifier| match modifier {
        Modifier::Ctrl => MOD_CONTROL,
        Modifier::Alt => MOD_ALT,
        Modifier::Shift => MOD_SHIFT,
        Modifier::Win => MOD_WIN,
    });
    Ok(HotkeyCode {
        modifiers: modifiers.fold(MOD_NOREPEAT, |all, each| all | each),
        key: virtual_key_of(keys)?.into(),
    })
}

fn create_window() -> windows::core::Result<HWND> {
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let program = unsafe { GetModuleHandleW(None) }?.into();
    let class = WNDCLASSW {
        lpfnWndProc: Some(respond),
        hInstance: program,
        lpszClassName: w!("SeamSign"),
        ..Default::default()
    };
    unsafe { RegisterClassW(&class) };
    let never_in_the_way =
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
    let window = unsafe {
        CreateWindowExW(
            never_in_the_way,
            w!("SeamSign"),
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(program),
            None,
        )
    }?;
    unsafe { SetLayeredWindowAttributes(window, COLORREF(0), MOSTLY_OPAQUE, LWA_ALPHA) }?;
    Ok(window)
}

fn follow_orders(window: HWND, orders: &mpsc::Receiver<Order>, on_hotkey: &impl Fn()) {
    let mut message = MSG::default();
    let mut hotkey = None;
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 != -1 {
        if message.message == WM_HOTKEY {
            on_hotkey();
        }
        for order in orders.try_iter() {
            match order {
                Order::Show(text) => show(window, &text),
                Order::Hide => {
                    let _ = unsafe { ShowWindow(window, SW_HIDE) };
                }
                Order::UseHotkey(code, answer) => {
                    let _ = answer.send(use_hotkey(window, code, &mut hotkey));
                }
            }
        }
        unsafe { DispatchMessageW(&message) };
    }
}

fn use_hotkey(window: HWND, code: HotkeyCode, current: &mut Option<i32>) -> Result<(), String> {
    let [first, second] = HOTKEYS;
    let next = if *current == Some(first) {
        second
    } else {
        first
    };
    unsafe { RegisterHotKey(Some(window), next, code.modifiers, code.key) }
        .map_err(|_| "another program already uses it".to_owned())?;
    if let Some(previous) = current.replace(next) {
        let _ = unsafe { UnregisterHotKey(Some(window), previous) };
    }
    Ok(())
}

fn show(window: HWND, text: &str) {
    let _ = unsafe { SetWindowTextW(window, &HSTRING::from(text)) };
    lay_out(window);
    let while_hidden = dpi_of(window);
    let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
    let scaling_changed_while_hidden = dpi_of(window) != while_hidden;
    if scaling_changed_while_hidden {
        lay_out(window);
    }
}

fn lay_out(window: HWND) {
    let scaled = |size: i32| size * dpi_of(window) / NORMAL_DPI;
    let widest = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let width = (width_of(window, &text_of(window)) + 2 * scaled(SIDE)).min(widest);
    let height = scaled(HEIGHT);
    let left = (widest - width) / 2;
    let shape = unsafe { CreateRoundRectRgn(0, -height, width + 1, height + 1, height, height) };
    unsafe { SetWindowRgn(window, Some(shape), true) };
    let _ = unsafe {
        SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            left,
            0,
            width,
            height,
            SWP_NOACTIVATE,
        )
    };
    let _ = unsafe { InvalidateRect(Some(window), None, true) };
}

fn text_of(window: HWND) -> Vec<u16> {
    let mut text = [0; 512];
    let length = unsafe { GetWindowTextW(window, &mut text) }.max(0) as usize;
    text[..length].to_vec()
}

fn dpi_of(window: HWND) -> i32 {
    i32::try_from(unsafe { GetDpiForWindow(window) })
        .ok()
        .filter(|dpi| *dpi > 0)
        .unwrap_or(NORMAL_DPI)
}

struct Font(HFONT);

impl Font {
    fn for_window(window: HWND) -> Self {
        Self(unsafe {
            CreateFontW(
                -FONT_HEIGHT * dpi_of(window) / NORMAL_DPI,
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                FF_DONTCARE.0.into(),
                w!("Segoe UI"),
            )
        })
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

fn width_of(window: HWND, text: &[u16]) -> i32 {
    let font = Font::for_window(window);
    let mut size = SIZE::default();
    unsafe {
        let context = GetDC(Some(window));
        let before = SelectObject(context, font.0.into());
        let _ = GetTextExtentPoint32W(context, text, &mut size);
        SelectObject(context, before);
        ReleaseDC(Some(window), context);
    }
    size.cx
}

unsafe extern "system" fn respond(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    if message == WM_PAINT {
        paint(window);
        return LRESULT(0);
    }
    if [WM_DPICHANGED, WM_DISPLAYCHANGE].contains(&message) {
        let _ = unsafe { PostMessageW(Some(window), SCREEN_CHANGED, WPARAM(0), LPARAM(0)) };
        return LRESULT(0);
    }
    if message == SCREEN_CHANGED {
        lay_out(window);
        return LRESULT(0);
    }
    let another_program_wants_it_gone = message == WM_CLOSE;
    if another_program_wants_it_gone {
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(window, message, first, second) }
}

fn paint(window: HWND) {
    let mut text = text_of(window);
    let font = Font::for_window(window);
    let mut area = RECT::default();
    let mut painting = PAINTSTRUCT::default();
    unsafe {
        let _ = GetClientRect(window, &mut area);
        let context = BeginPaint(window, &mut painting);
        let background = CreateSolidBrush(BACKGROUND);
        FillRect(context, &area, background);
        let _ = DeleteObject(background.into());
        let before = SelectObject(context, font.0.into());
        SetBkMode(context, TRANSPARENT);
        SetTextColor(context, FOREGROUND);
        DrawTextW(
            context,
            &mut text,
            &mut area,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(context, before);
        let _ = EndPaint(window, &painting);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::{IsWindow, SendMessageW};

    use super::*;

    fn keys(written: &str) -> KeyCombination {
        written.parse().unwrap()
    }

    #[test]
    fn a_hotkey_that_is_taken_leaves_the_old_one_working() {
        let (ours, theirs) = (Sign::start(|| {}).unwrap(), Sign::start(|| {}).unwrap());
        ours.use_hotkey(&keys("ctrl+alt+shift+win+f9")).unwrap();
        theirs.use_hotkey(&keys("ctrl+alt+shift+win+f10")).unwrap();

        assert!(ours.use_hotkey(&keys("ctrl+alt+shift+win+f10")).is_err());

        let still_ours = theirs.use_hotkey(&keys("ctrl+alt+shift+win+f9"));
        assert!(still_ours.is_err());
    }

    #[test]
    fn another_program_cannot_close_the_sign() {
        let sign = Sign::start(|| {}).unwrap();
        let window = HWND(sign.window as *mut _);

        unsafe { SendMessageW(window, WM_CLOSE, None, None) };

        assert!(unsafe { IsWindow(Some(window)) }.as_bool());
    }
}
