#![allow(unsafe_code)]

use seam_core::WindowId;
use seam_screen::PhysicalPixels;
use windows::Win32::{
    Foundation::{HWND, POINT},
    UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetWindowThreadProcessId, WindowFromPoint},
};

pub fn process_of(window: WindowId) -> Option<u32> {
    let mut process = 0;
    let handle = HWND(window as usize as *mut _);
    unsafe { GetWindowThreadProcessId(handle, Some(&mut process)) };
    (process != 0).then_some(process)
}

pub fn window_at(x: i32, y: i32) -> Option<WindowId> {
    let _physical_pixels = PhysicalPixels::on_this_thread();
    let touched = unsafe { WindowFromPoint(POINT { x, y }) };
    let window = unsafe { GetAncestor(touched, GA_ROOT) };
    (!window.is_invalid()).then_some(window.0 as usize as WindowId)
}
