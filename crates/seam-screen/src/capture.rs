#![allow(unsafe_code)]

use std::ffi::c_void;

use seam_core::Monitor;
use windows::{
    Win32::{
        Foundation::{E_FAIL, HANDLE, LPARAM, RECT},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GdiFlush, GetDC,
            GetMonitorInfoW, HBITMAP, HDC, HMONITOR, MONITORINFO, ReleaseDC, SRCCOPY, SelectObject,
        },
        System::StationsAndDesktops::{
            CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, GetUserObjectInformationW,
            OpenInputDesktop, UOI_NAME,
        },
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                GetDpiForMonitor, MDT_EFFECTIVE_DPI, MDT_RAW_DPI, MONITOR_DPI_TYPE,
                SetThreadDpiAwarenessContext,
            },
            WindowsAndMessaging::MONITORINFOF_PRIMARY,
        },
    },
    core::BOOL,
};

const BYTES_PER_PIXEL: usize = 4;

pub struct PhysicalPixels(DPI_AWARENESS_CONTEXT);

impl PhysicalPixels {
    pub fn on_this_thread() -> Self {
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for PhysicalPixels {
    fn drop(&mut self) {
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

pub fn is_ordinary_desktop_shown() -> bool {
    let shown =
        unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS::default(), false, DESKTOP_READOBJECTS) };
    match shown {
        Ok(desktop) => {
            let mut name = [0_u16; 64];
            let named = unsafe {
                GetUserObjectInformationW(
                    HANDLE(desktop.0),
                    UOI_NAME,
                    Some(name.as_mut_ptr().cast()),
                    size_of_val(&name) as u32,
                    None,
                )
            };
            let _ = unsafe { CloseDesktop(desktop) };
            let ordinary = "Default\0".encode_utf16();
            named.is_ok() && ordinary.zip(name).all(|(own, found)| own == found)
        }
        Err(_) => false,
    }
}

pub struct Found {
    pub monitor: Monitor,
    pub reported_pixels_per_inch: Option<f64>,
    pub scaled_pixels_per_inch: f64,
}

pub fn unnumbered_monitors() -> windows::core::Result<Vec<Monitor>> {
    Ok(found_monitors()?
        .into_iter()
        .map(|found| found.monitor)
        .collect())
}

pub fn found_monitors() -> windows::core::Result<Vec<Found>> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    let found = LPARAM(&raw mut handles as isize);
    unsafe { EnumDisplayMonitors(None, None, Some(remember_monitor), found) }.ok()?;

    let mut monitors = Vec::new();
    for handle in handles {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe { GetMonitorInfoW(handle, &mut info) }.ok()?;
        let RECT {
            left,
            top,
            right,
            bottom,
        } = info.rcMonitor;
        let monitor = Monitor {
            number: 0,
            left,
            top,
            width: left.abs_diff(right),
            height: top.abs_diff(bottom),
            is_primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
        };
        monitors.push(Found {
            monitor,
            reported_pixels_per_inch: pixels_per_inch(handle, MDT_RAW_DPI),
            scaled_pixels_per_inch: pixels_per_inch(handle, MDT_EFFECTIVE_DPI).unwrap_or(96.0),
        });
    }
    Ok(monitors)
}

fn pixels_per_inch(monitor: HMONITOR, kind: MONITOR_DPI_TYPE) -> Option<f64> {
    let (mut across, mut down) = (0, 0);
    unsafe { GetDpiForMonitor(monitor, kind, &mut across, &mut down) }.ok()?;
    (across > 0).then(|| f64::from(across))
}

unsafe extern "system" fn remember_monitor(
    monitor: HMONITOR,
    _: HDC,
    _: *mut RECT,
    found: LPARAM,
) -> BOOL {
    let handles = unsafe { &mut *(found.0 as *mut Vec<HMONITOR>) };
    handles.push(monitor);
    true.into()
}

struct ScreenContext(HDC);

impl Drop for ScreenContext {
    fn drop(&mut self) {
        unsafe { ReleaseDC(None, self.0) };
    }
}

struct MemoryContext(HDC);

impl Drop for MemoryContext {
    fn drop(&mut self) {
        let _ = unsafe { DeleteDC(self.0) };
    }
}

struct Bitmap(HBITMAP);

impl Drop for Bitmap {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

pub fn copy_pixels(monitor: &Monitor) -> windows::core::Result<Vec<u8>> {
    let Monitor { width, height, .. } = *monitor;
    let from_the_top_down = -(height as i32);
    let format = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: from_the_top_down,
            biPlanes: 1,
            biBitCount: 8 * BYTES_PER_PIXEL as u16,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let screen = ScreenContext(unsafe { GetDC(None) });
    let mut pixels: *mut c_void = std::ptr::null_mut();
    let bitmap = Bitmap(unsafe {
        CreateDIBSection(
            Some(screen.0),
            &format,
            DIB_RGB_COLORS,
            &mut pixels,
            None,
            0,
        )
    }?);
    let memory = MemoryContext(unsafe { CreateCompatibleDC(Some(screen.0)) });
    let before = unsafe { SelectObject(memory.0, bitmap.0.into()) };
    if before.is_invalid() {
        return Err(E_FAIL.into());
    }
    let copied = unsafe {
        BitBlt(
            memory.0,
            0,
            0,
            width as i32,
            height as i32,
            Some(screen.0),
            monitor.left,
            monitor.top,
            SRCCOPY,
        )
    };
    let _ = unsafe { GdiFlush() };
    unsafe { SelectObject(memory.0, before) };
    copied?;

    let length = width as usize * height as usize * BYTES_PER_PIXEL;
    Ok(unsafe { std::slice::from_raw_parts(pixels.cast::<u8>(), length) }.to_vec())
}
