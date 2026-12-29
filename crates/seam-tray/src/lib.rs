#![allow(unsafe_code)]

mod drawing;

use std::{
    cell::RefCell,
    collections::VecDeque,
    io,
    sync::{Mutex, PoisonError, mpsc},
    thread::{self, JoinHandle},
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::{CreateBitmap, DeleteObject},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                GetSystemMetricsForDpi, SetThreadDpiAwarenessContext,
            },
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NIM_SETVERSION, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
                DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, EndMenu, GetMessageW,
                HICON, ICONINFO, KillTimer, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG,
                PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON,
                SetForegroundWindow, SetTimer, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
                TrackPopupMenuEx, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DISPLAYCHANGE, WM_NULL,
                WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const ORDERS_ARRIVED: u32 = WM_APP + 1;
const ICON_USED: u32 = WM_APP + 2;
const TRY_AGAIN: usize = 1;
const PAUSE_BEFORE_TRYING_AGAIN: u32 = 3_000;
const CHOSEN_BY_KEYBOARD: u32 = NIN_SELECT | 1;
const ICON: u32 = 1;
const STOP_OR_LET_BACK: usize = 1;
const QUIT: usize = 2;
const OPEN_WINDOW: usize = 3;
const SHARE: usize = 4;
const OPAQUE_EVERYWHERE: [u8; 1024] = [0; 1024];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    OpenWindow,
    Share(bool),
    StopAgents,
    LetAgentsBack,
    Quit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub agents_are_stopped: bool,
    pub is_sharing: bool,
}

enum Event {
    IconPressed,
    IconUsed(POINT),
    TaskbarChanged,
    AskedToClose,
}

thread_local! {
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}

enum Order {
    Show(Shown),
    Remove,
}

pub struct Tray {
    window: isize,
    orders: Mutex<mpsc::Sender<Order>>,
    thread: Option<JoinHandle<()>>,
}

struct Icon {
    window: HWND,
    name: String,
    shown: Shown,
}

impl Tray {
    pub fn start(name: String, on_choice: impl Fn(Choice) + Send + 'static) -> io::Result<Self> {
        let (orders, arriving) = mpsc::channel();
        let (started, is_started) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("tray".to_owned())
            .spawn(move || match create_window(&name) {
                Ok(window) => {
                    let _ = started.send(Ok(window.0 as isize));
                    let icon = Icon {
                        window,
                        name,
                        shown: Shown::default(),
                    };
                    icon.follow_orders(&arriving, &on_choice);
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
            thread: Some(thread),
        })
    }

    pub fn show(&self, shown: Shown) {
        self.order(Order::Show(shown));
    }

    fn order(&self, order: Order) {
        let orders = self.orders.lock().unwrap_or_else(PoisonError::into_inner);
        if orders.send(order).is_ok() {
            post(HWND(self.window as *mut _), ORDERS_ARRIVED);
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.order(Order::Remove);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn post(window: HWND, message: u32) {
    let _ = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) };
}

fn create_window(name: &str) -> windows::core::Result<HWND> {
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let program = unsafe { GetModuleHandleW(None) }?.into();
    let class = WNDCLASSW {
        lpfnWndProc: Some(respond),
        hInstance: program,
        lpszClassName: w!("SeamTray"),
        ..Default::default()
    };
    unsafe { RegisterClassW(&class) };
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("SeamTray"),
            &HSTRING::from(name),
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
    }
}

unsafe extern "system" fn respond(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    let an_open_menu_is_out_of_date = [ORDERS_ARRIVED, WM_CLOSE].contains(&message);
    if an_open_menu_is_out_of_date {
        let _ = unsafe { EndMenu() };
    }
    let event = match message {
        ICON_USED => match second.0 as u32 & 0xFFFF {
            WM_CONTEXTMENU => Event::IconUsed(place_of_use(first)),
            NIN_SELECT | CHOSEN_BY_KEYBOARD => Event::IconPressed,
            _ => return LRESULT(0),
        },
        WM_CLOSE => Event::AskedToClose,
        WM_DISPLAYCHANGE | WM_TIMER => Event::TaskbarChanged,
        _ if message == taskbar_created() => Event::TaskbarChanged,
        _ => return unsafe { DefWindowProcW(window, message, first, second) },
    };
    EVENTS.with_borrow_mut(|events| events.push_back(event));
    post(window, WM_NULL);
    LRESULT(0)
}

fn place_of_use(first: WPARAM) -> POINT {
    let word = |shift: u32| i32::from((first.0 >> shift) as u16 as i16);
    POINT {
        x: word(0),
        y: word(16),
    }
}

fn taskbar_created() -> u32 {
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
}

impl Icon {
    fn follow_orders(mut self, orders: &mpsc::Receiver<Order>, on_choice: &impl Fn(Choice)) {
        self.show();
        let mut message = MSG::default();
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 != -1 {
            unsafe { DispatchMessageW(&message) };
            while let Some(event) = EVENTS.with_borrow_mut(VecDeque::pop_front) {
                match event {
                    Event::IconUsed(place) => {
                        if let Ok(Some(choice)) = self.ask(place) {
                            on_choice(choice);
                        }
                    }
                    Event::IconPressed => on_choice(Choice::OpenWindow),
                    Event::TaskbarChanged => self.show(),
                    Event::AskedToClose => on_choice(Choice::Quit),
                }
            }
            for order in orders.try_iter() {
                match order {
                    Order::Show(shown) => {
                        self.shown = shown;
                        self.show();
                    }
                    Order::Remove => return self.remove(),
                }
            }
        }
    }

    fn ask(&self, at: POINT) -> windows::core::Result<Option<Choice>> {
        let (state, change, choice) = if self.shown.agents_are_stopped {
            (
                w!("Agents are stopped"),
                w!("Let agents back"),
                Choice::LetAgentsBack,
            )
        } else {
            (
                w!("Agents may work"),
                w!("Stop all agents"),
                Choice::StopAgents,
            )
        };
        let open = format!("Open {}", self.name);
        let chosen = unsafe {
            let menu = CreatePopupMenu()?;
            let sharing = if self.shown.is_sharing {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let filled = AppendMenuW(menu, MF_STRING, OPEN_WINDOW, &HSTRING::from(open))
                .and_then(|()| AppendMenuW(menu, sharing, SHARE, w!("Share mouse and keyboard")))
                .and_then(|()| AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()))
                .and_then(|()| AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, state))
                .and_then(|()| AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()))
                .and_then(|()| AppendMenuW(menu, MF_STRING, STOP_OR_LET_BACK, change))
                .and_then(|()| AppendMenuW(menu, MF_STRING, QUIT, w!("Quit Seam")));
            let _ = SetForegroundWindow(self.window);
            let how = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
            let chosen = TrackPopupMenuEx(menu, how.0, at.x, at.y, self.window, None);
            post(self.window, WM_NULL);
            let _ = DestroyMenu(menu);
            filled.map(|()| chosen.0 as usize)
        }?;
        Ok(match chosen {
            STOP_OR_LET_BACK => Some(choice),
            OPEN_WINDOW => Some(Choice::OpenWindow),
            SHARE => Some(Choice::Share(!self.shown.is_sharing)),
            QUIT => Some(Choice::Quit),
            _ => None,
        })
    }

    fn show(&self) {
        let dpi = unsafe { GetDpiForWindow(self.window) };
        let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) }.clamp(16, 64);
        let Ok(picture) = picture(size, self.shown.agents_are_stopped) else {
            return;
        };
        let mut icon = self.data();
        icon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        icon.uCallbackMessage = ICON_USED;
        icon.hIcon = picture;
        let tip = if self.shown.agents_are_stopped {
            format!("{}: agents are stopped", self.name)
        } else {
            self.name.clone()
        };
        let room = icon.szTip.len() - 1;
        for (place, unit) in icon.szTip[..room].iter_mut().zip(tip.encode_utf16()) {
            *place = unit;
        }
        unsafe {
            let _ = KillTimer(Some(self.window), TRY_AGAIN);
            let is_there = Shell_NotifyIconW(NIM_MODIFY, &icon).as_bool();
            if !is_there && Shell_NotifyIconW(NIM_ADD, &icon).as_bool() {
                icon.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &icon);
            } else if !is_there {
                SetTimer(
                    Some(self.window),
                    TRY_AGAIN,
                    PAUSE_BEFORE_TRYING_AGAIN,
                    None,
                );
            }
            let _ = DestroyIcon(picture);
        }
    }

    fn remove(&self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = DestroyWindow(self.window);
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: ICON,
            ..Default::default()
        }
    }
}

pub fn icon_that_stays(size: i32) -> Option<isize> {
    picture(size, false).ok().map(|icon| icon.0 as isize)
}

fn picture(size: i32, agents_are_stopped: bool) -> windows::core::Result<HICON> {
    let pixels = drawing::icon(size, agents_are_stopped);
    unsafe {
        let color = CreateBitmap(size, size, 1, 32, Some(pixels.as_ptr().cast()));
        let mask = CreateBitmap(size, size, 1, 1, Some(OPAQUE_EVERYWHERE.as_ptr().cast()));
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            hbmColor: color,
            hbmMask: mask,
            ..Default::default()
        });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}
