#![allow(unsafe_code)]

use std::ffi::c_void;

use seam_core::Monitor;
use windows::{
    Win32::{
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GdiFlush, GetDC,
            GetMonitorInfoW, HBITMAP, HDC, HMONITOR, MONITORINFO, ReleaseDC, SRCCOPY, SelectObject,
        },
        System::StationsAndDesktops::{
            CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, OpenInputDesktop,
        },
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                SetThreadDpiAwarenessContext,
            },
            WindowsAndMessaging::MONITORINFOF_PRIMARY,
        },
    },
    core::BOOL,
};

use crate::{Picture, ScreenError, encode::png_from_bgrx};

const BYTES_PER_PIXEL: usize = 4;

pub fn take_picture(number: Option<u32>) -> Result<Picture, ScreenError> {
    let _physical_pixels = PhysicalPixels::on_this_thread();
    if !is_ordinary_desktop_shown() {
        return Err(ScreenError::SecureDesktop);
    }
    let places = places_of_monitors()?;
    let wanted = number.unwrap_or(1);
    let place = places
        .iter()
        .find(|place| place.monitor.number == wanted)
        .ok_or(match places.len() {
            0 => ScreenError::NoMonitor,
            count => ScreenError::NoSuchMonitor { wanted, count },
        })?;
    let pixels = copy_pixels(place)?;
    Ok(Picture {
        monitor: place.monitor,
        monitors: places.iter().map(|place| place.monitor).collect(),
        png: png_from_bgrx(place.monitor.width, place.monitor.height, &pixels)?,
    })
}

struct PhysicalPixels(DPI_AWARENESS_CONTEXT);

impl PhysicalPixels {
    fn on_this_thread() -> Self {
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for PhysicalPixels {
    fn drop(&mut self) {
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

fn is_ordinary_desktop_shown() -> bool {
    let shown =
        unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS::default(), false, DESKTOP_READOBJECTS) };
    match shown {
        Ok(desktop) => {
            let _ = unsafe { CloseDesktop(desktop) };
            true
        }
        Err(_) => false,
    }
}

struct Place {
    left: i32,
    top: i32,
    monitor: Monitor,
}

fn places_of_monitors() -> windows::core::Result<Vec<Place>> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    let found = LPARAM(&raw mut handles as isize);
    unsafe { EnumDisplayMonitors(None, None, Some(remember_monitor), found) }.ok()?;

    let mut places = Vec::new();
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
        places.push(Place {
            left,
            top,
            monitor: Monitor {
                number: 0,
                width: left.abs_diff(right),
                height: top.abs_diff(bottom),
                is_primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            },
        });
    }
    places.sort_by_key(|place| (!place.monitor.is_primary, place.left, place.top));
    for (number, place) in (1..).zip(&mut places) {
        place.monitor.number = number;
    }
    Ok(places)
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

fn copy_pixels(place: &Place) -> windows::core::Result<Vec<u8>> {
    let Monitor { width, height, .. } = place.monitor;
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
    let copied = unsafe {
        BitBlt(
            memory.0,
            0,
            0,
            width as i32,
            height as i32,
            Some(screen.0),
            place.left,
            place.top,
            SRCCOPY,
        )
    };
    let _ = unsafe { GdiFlush() };
    unsafe { SelectObject(memory.0, before) };
    copied?;

    let length = width as usize * height as usize * BYTES_PER_PIXEL;
    Ok(unsafe { std::slice::from_raw_parts(pixels.cast::<u8>(), length) }.to_vec())
}
