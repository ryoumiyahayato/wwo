//! Unicode clipboard access for explicit edit commands in the focused game.
use std::ffi::c_void;
use winit::window::Window;

type Handle = *mut c_void;
const CF_UNICODETEXT: u32 = 13;
const GMEM_MOVEABLE: u32 = 2;

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(owner: Handle) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn GetClipboardData(format: u32) -> Handle;
    fn SetClipboardData(format: u32, data: Handle) -> Handle;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> Handle;
    fn GlobalFree(memory: Handle) -> Handle;
    fn GlobalSize(memory: Handle) -> usize;
    fn GlobalLock(memory: Handle) -> Handle;
    fn GlobalUnlock(memory: Handle) -> i32;
}

struct Open;
impl Open {
    fn for_window(window: &Window) -> Option<Self> {
        let hwnd = crate::desktop_start::window_handle(window)?;
        (unsafe { OpenClipboard(hwnd as Handle) } != 0).then(|| Self)
    }
}
impl Drop for Open {
    fn drop(&mut self) { unsafe { CloseClipboard(); } }
}

pub(super) fn read(window: &Window) -> Option<String> {
    let _open = Open::for_window(window)?;
    // A search accepts 48 Unicode scalars. Bound the copy even for a
    // clipboard owner that omits the terminator or offers a huge document.
    unsafe {
        let data = GetClipboardData(CF_UNICODETEXT);
        if data.is_null() { return None; }
        let count = (GlobalSize(data) / 2).min(1024);
        let ptr = GlobalLock(data).cast::<u16>();
        if ptr.is_null() { return None; }
        let units = std::slice::from_raw_parts(ptr, count);
        let end = units.iter().position(|&v| v == 0).unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..end]);
        GlobalUnlock(data);
        Some(text)
    }
}

pub(super) fn write(window: &Window, text: &str) -> bool {
    let Some(_open) = Open::for_window(window) else { return false };
    let units: Vec<_> = text.encode_utf16().chain([0]).collect();
    // SetClipboardData assumes ownership only on success. Prepare the
    // buffer completely before replacing the previous clipboard contents.
    unsafe {
        let data = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2);
        if data.is_null() { return false; }
        let ptr = GlobalLock(data).cast::<u16>();
        if !ptr.is_null() {
            ptr.copy_from_nonoverlapping(units.as_ptr(), units.len());
            GlobalUnlock(data);
            if EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, data).is_null() {
                return true;
            }
        }
        GlobalFree(data);
        false
    }
}
