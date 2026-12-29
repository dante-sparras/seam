use std::{sync::Once, thread};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateRoundRectRgn,
            CreateSolidBrush, DEFAULT_CHARSET, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX,
            DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FF_DONTCARE, FW_SEMIBOLD,
            FillRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor,
            SetWindowRgn, TRANSPARENT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
                GetMessageW, GetWindowTextW, LWA_ALPHA, MSG, PostQuitMessage, RegisterClassW,
                SW_SHOWNOACTIVATE, SetLayeredWindowAttributes, SetTimer, ShowWindow, WM_PAINT,
                WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::{HSTRING, w},
};

const TIME_TO_READ: u32 = 2_500;
const BACKGROUND: COLORREF = COLORREF(0x0020_2020);
const FOREGROUND: COLORREF = COLORREF(0x00FF_FFFF);
const MOSTLY_OPAQUE: u8 = 235;

type Area = (i32, i32, u32, u32);

pub fn show_name_on(name: &str, monitors: Vec<Area>) {
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let name = HSTRING::from(name);
    let _ = thread::Builder::new()
        .name("name".to_owned())
        .spawn(move || {
            let Ok(_turn) = ONE_AT_A_TIME.try_lock() else {
                return;
            };
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            let plates: Vec<_> = monitors
                .into_iter()
                .filter_map(|monitor| create(&name, monitor).ok())
                .collect();
            if plates.is_empty() {
                return;
            }
            unsafe { SetTimer(None, 0, TIME_TO_READ, None) };
            let mut message = MSG::default();
            while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
                if message.message == WM_TIMER {
                    unsafe { PostQuitMessage(0) };
                }
                unsafe { DispatchMessageW(&message) };
            }
            for plate in plates {
                let _ = unsafe { DestroyWindow(plate) };
            }
        });
}

fn create(name: &HSTRING, (left, top, width, height): Area) -> windows::core::Result<HWND> {
    static REGISTERED: Once = Once::new();
    let program = unsafe { GetModuleHandleW(None) }?.into();
    REGISTERED.call_once(|| {
        let class = WNDCLASSW {
            lpfnWndProc: Some(respond),
            hInstance: program,
            lpszClassName: w!("SeamName"),
            ..Default::default()
        };
        unsafe { RegisterClassW(&class) };
    });
    let (width, height) = (width.cast_signed(), height.cast_signed());
    let (own_width, own_height) = (width * 6 / 10, height / 5);
    let never_in_the_way =
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
    let window = unsafe {
        CreateWindowExW(
            never_in_the_way,
            w!("SeamName"),
            name,
            WS_POPUP,
            left + (width - own_width) / 2,
            top + (height - own_height) / 2,
            own_width,
            own_height,
            None,
            None,
            Some(program),
            None,
        )
    }?;
    let round = own_height / 4;
    unsafe {
        let shape = CreateRoundRectRgn(0, 0, own_width + 1, own_height + 1, round, round);
        SetWindowRgn(window, Some(shape), true);
        SetLayeredWindowAttributes(window, COLORREF(0), MOSTLY_OPAQUE, LWA_ALPHA)?;
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
    }
    Ok(window)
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
    unsafe { DefWindowProcW(window, message, first, second) }
}

fn paint(window: HWND) {
    let mut text = [0; 256];
    let length = unsafe { GetWindowTextW(window, &mut text) }.max(0) as usize;
    let mut area = RECT::default();
    let mut painting = PAINTSTRUCT::default();
    unsafe {
        let _ = GetClientRect(window, &mut area);
        let font = CreateFontW(
            -area.bottom / 2,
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
        );
        let context = BeginPaint(window, &mut painting);
        let background = CreateSolidBrush(BACKGROUND);
        FillRect(context, &area, background);
        let _ = DeleteObject(background.into());
        let before = SelectObject(context, font.into());
        SetBkMode(context, TRANSPARENT);
        SetTextColor(context, FOREGROUND);
        DrawTextW(
            context,
            &mut text[..length],
            &mut area,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(context, before);
        let _ = EndPaint(window, &painting);
        let _ = DeleteObject(font.into());
    }
}
