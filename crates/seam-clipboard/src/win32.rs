#![allow(unsafe_code)]

use std::{ffi::c_void, io, thread::sleep, time::Duration};

use seam_screen::png_from_bgrx;
use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        Graphics::Gdi::{
            BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS,
            DeleteDC, GetDIBits, GetObjectW, HBITMAP, HDC,
        },
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
                IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use crate::{
    Contents,
    picture::{bitmap_from, is_png},
};

const TEXT: u32 = 13;
const BITMAP_HANDLE: u32 = 2;
const BITMAP_IN_MEMORY: u32 = 8;
const MOST_PIXELS: usize = 100_000_000;
const TRIES: u32 = 25;
const PAUSE_BETWEEN_TRIES: Duration = Duration::from_millis(20);

struct Owner(HWND);

impl Owner {
    fn create() -> windows::core::Result<Self> {
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                PCWSTR::null(),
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
        Ok(Self(window))
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

struct Opened {
    _owner: Owner,
}

impl Opened {
    fn new() -> io::Result<Self> {
        let owner = Owner::create()?;
        let mut tries = 0;
        while let Err(error) = unsafe { OpenClipboard(Some(owner.0)) } {
            tries += 1;
            if tries == TRIES {
                return Err(error.into());
            }
            sleep(PAUSE_BETWEEN_TRIES);
        }
        Ok(Self { _owner: owner })
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

pub fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

pub fn read() -> io::Result<Contents> {
    let opened = Opened::new()?;
    if is_marked_as_secret(&opened) {
        return Ok(Contents::default());
    }
    let text = bytes_of(&opened, TEXT).map(|bytes| {
        let units = bytes.as_chunks::<2>().0.iter();
        let units: Vec<_> = units
            .map(|unit| u16::from_le_bytes(*unit))
            .take_while(|unit| *unit != 0)
            .collect();
        String::from_utf16_lossy(&units)
    });
    let png = bytes_of(&opened, format_called("PNG")).filter(|bytes| is_png(bytes));
    let pixels = if png.is_none() {
        pixels_of_the_bitmap(&opened)
    } else {
        None
    };
    drop(opened);
    let drawn = pixels.and_then(|(width, height, bgrx)| png_from_bgrx(width, height, &bgrx).ok());
    Ok(Contents {
        text: text.filter(|text| !text.is_empty()),
        image: png.or(drawn),
    })
}

pub fn write(contents: &Contents, unless_changed_since: u32) -> io::Result<Option<u32>> {
    let bitmap = contents.image.as_deref().map(bitmap_from).transpose()?;
    let opened = Opened::new()?;
    let has_the_person_copied_something = sequence() != unless_changed_since;
    if has_the_person_copied_something {
        return Ok(None);
    }
    unsafe { EmptyClipboard() }?;
    if let Some(text) = &contents.text {
        let units = text.encode_utf16().filter(|unit| *unit != 0).chain([0]);
        let bytes: Vec<u8> = units.flat_map(u16::to_le_bytes).collect();
        put(TEXT, &bytes)?;
    }
    if let (Some(png), Some(bitmap)) = (&contents.image, bitmap) {
        put(format_called("PNG"), png)?;
        put(BITMAP_IN_MEMORY, &bitmap)?;
    }
    drop(opened);
    Ok(Some(sequence()))
}

fn format_called(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) }
}

fn has(format: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

fn is_marked_as_secret(opened: &Opened) -> bool {
    let is_excluded = [
        "ExcludeClipboardContentFromMonitorProcessing",
        "Clipboard Viewer Ignore",
    ]
    .into_iter()
    .any(|name| has(format_called(name)));
    let is_forbidden = ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"]
        .into_iter()
        .any(|name| {
            let answer = bytes_of(opened, format_called(name));
            answer.is_some_and(|answer| answer.iter().take(4).all(|byte| *byte == 0))
        });
    is_excluded || is_forbidden
}

fn bytes_of(_: &Opened, format: u32) -> Option<Vec<u8>> {
    if !has(format) {
        return None;
    }
    let memory = HGLOBAL(unsafe { GetClipboardData(format) }.ok()?.0);
    let start = unsafe { GlobalLock(memory) };
    if start.is_null() {
        return None;
    }
    let size = unsafe { GlobalSize(memory) };
    let bytes = unsafe { std::slice::from_raw_parts(start.cast::<u8>(), size) }.to_vec();
    let _ = unsafe { GlobalUnlock(memory) };
    Some(bytes)
}

struct Canvas(HDC);

impl Drop for Canvas {
    fn drop(&mut self) {
        let _ = unsafe { DeleteDC(self.0) };
    }
}

fn pixels_of_the_bitmap(_: &Opened) -> Option<(u32, u32, Vec<u8>)> {
    if !has(BITMAP_HANDLE) {
        return None;
    }
    let picture = HBITMAP(unsafe { GetClipboardData(BITMAP_HANDLE) }.ok()?.0);
    let mut about = BITMAP::default();
    let known = unsafe {
        GetObjectW(
            picture.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut about).cast()),
        )
    };
    let width = u32::try_from(about.bmWidth).ok()?;
    let height = u32::try_from(about.bmHeight).ok()?;
    let pixels = (width as usize).checked_mul(height as usize)?;
    if known == 0 || pixels == 0 || pixels > MOST_PIXELS {
        return None;
    }
    let mut wanted = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: about.bmWidth,
            biHeight: -about.bmHeight,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let canvas = Canvas(unsafe { CreateCompatibleDC(None) });
    let mut bgrx = vec![0; pixels * 4];
    let rows = unsafe {
        GetDIBits(
            canvas.0,
            picture,
            0,
            height,
            Some(bgrx.as_mut_ptr().cast::<c_void>()),
            &mut wanted,
            DIB_RGB_COLORS,
        )
    };
    (rows > 0).then_some((width, height, bgrx))
}

fn put(format: u32, bytes: &[u8]) -> io::Result<()> {
    let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }?;
    let start = unsafe { GlobalLock(memory) };
    if start.is_null() {
        let _ = unsafe { GlobalFree(Some(memory)) };
        return Err(io::ErrorKind::OutOfMemory.into());
    }
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), start.cast::<u8>(), bytes.len()) };
    let _ = unsafe { GlobalUnlock(memory) };
    if let Err(error) = unsafe { SetClipboardData(format, Some(HANDLE(memory.0))) } {
        let _ = unsafe { GlobalFree(Some(memory)) };
        return Err(error.into());
    }
    Ok(())
}
