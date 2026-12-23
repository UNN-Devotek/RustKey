//! Everything that talks to the operating system. Each platform provides the same items:
//! `run` (windows, input thread, event loop), `Sender` (key delivery) and `show_error`.

use crate::engine::WindowId;

/// A top-level window the user can pick.
#[derive(Clone, PartialEq, Debug)]
pub struct WindowInfo {
    pub id: WindowId,
    pub title: String,
    /// Program name, e.g. `Wow.exe`.
    pub process: String,
    pub pid: u32,
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod wine;
#[cfg(target_os = "linux")]
pub use linux::{Sender, run, show_error};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Sender, run, show_error};

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("RustKey supports Windows and Linux");
