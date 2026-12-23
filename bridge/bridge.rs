//! Runs inside a game's Wine prefix and posts key messages to its windows.
//!
//! Wine drops X11 key events for windows that are not focused, but `PostMessage` between
//! programs in one prefix works exactly as on Windows. RustKey starts one of these per prefix
//! and writes 16-byte records to its stdin: X11 window, message, wParam, lParam (u32, little
//! endian). It exits when RustKey closes the pipe.
//!
//! No std and no import libraries, so it builds on Linux with nothing but rustc.

#![no_std]
#![no_main]

use core::ptr::{null, null_mut};

type Handle = isize;

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetStdHandle(which: u32) -> Handle;
    fn ReadFile(file: Handle, buf: *mut u8, len: u32, read: *mut u32, overlapped: *mut u8) -> i32;
    fn ExitProcess(code: u32) -> !;
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn FindWindowExA(parent: Handle, after: Handle, class: *const u8, title: *const u8) -> Handle;
    fn GetPropA(window: Handle, name: *const u8) -> Handle;
    fn PostMessageW(window: Handle, msg: u32, wparam: usize, lparam: isize) -> i32;
}

const STD_INPUT_HANDLE: u32 = -10i32 as u32;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { ExitProcess(1) }
}

/// The X11 window behind a Wine window, which Wine records as a window property.
fn x11_window(window: Handle) -> u32 {
    unsafe { GetPropA(window, c"__wine_x11_whole_window".as_ptr().cast()) as u32 }
}

fn find(xid: u32) -> Handle {
    let mut window = 0;
    loop {
        window = unsafe { FindWindowExA(0, window, null(), null()) };
        if window == 0 || x11_window(window) == xid {
            return window;
        }
    }
}

#[unsafe(no_mangle)]
extern "system" fn start() -> ! {
    let stdin = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    // Handles already looked up; checked on use because Wine can recreate X11 windows.
    let mut known = [0 as Handle; 16];
    let mut next = 0;
    loop {
        let mut record = [0u32; 4];
        let mut filled = 0;
        while filled < 16 {
            let mut read = 0;
            let ok = unsafe {
                let at = record.as_mut_ptr().cast::<u8>().add(filled as usize);
                ReadFile(stdin, at, 16 - filled, &mut read, null_mut())
            };
            if ok == 0 || read == 0 {
                unsafe { ExitProcess(0) }
            }
            filled += read;
        }
        let [xid, msg, wparam, lparam] = record;
        let cached = known.iter().copied().find(|w| *w != 0 && x11_window(*w) == xid);
        let window = cached.unwrap_or_else(|| {
            let found = find(xid);
            known[next % known.len()] = found;
            next = next.wrapping_add(1);
            found
        });
        if window != 0 {
            unsafe { PostMessageW(window, msg, wparam as usize, lparam as i32 as isize) };
        }
    }
}
