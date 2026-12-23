//! Builds the window messages Windows would send for a key event. Used directly on Windows
//! and, through the helper in `bridge/`, for Wine and Proton windows on Linux.

use crate::engine::Delivery;
use crate::key::{EXTENDED, Key};

pub const WM_KEYDOWN: u32 = 0x100;
pub const WM_KEYUP: u32 = 0x101;
pub const WM_SYSKEYDOWN: u32 = 0x104;
pub const WM_SYSKEYUP: u32 = 0x105;

pub struct Message {
    pub msg: u32,
    pub wparam: u32,
    pub lparam: u32,
}

/// `scan` is the scancode including the `EXTENDED` bit.
pub fn encode(d: &Delivery, scan: u16) -> Message {
    // Messages carry the generic modifier; left and right differ only by scancode.
    let wparam = match d.key {
        Key::LeftShift | Key::RightShift => 0x10,
        Key::LeftCtrl | Key::RightCtrl => 0x11,
        Key::LeftAlt | Key::RightAlt => 0x12,
        key => key.def().vk as u32,
    };
    let is_alt = wparam == 0x12;
    let alt = d.held.alt() && !d.held.ctrl();
    // Alt combinations and F10 are "system" keys.
    let msg = match (d.down, alt || is_alt || d.key == Key::F10) {
        (true, false) => WM_KEYDOWN,
        (false, false) => WM_KEYUP,
        (true, true) => WM_SYSKEYDOWN,
        (false, true) => WM_SYSKEYUP,
    };
    let mut lparam = 1 | (scan as u32 & 0xFF) << 16;
    if scan & EXTENDED != 0 {
        lparam |= 1 << 24;
    }
    if alt {
        lparam |= 1 << 29;
    }
    if d.repeat || !d.down {
        lparam |= 1 << 30; // the key was down before this message
    }
    if !d.down {
        lparam |= 1 << 31;
    }
    Message { msg, wparam, lparam }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::WindowId;

    fn enc(key: Key, down: bool, repeat: bool, held: &[Key]) -> (u32, u32, u32) {
        let held = held.iter().copied().collect();
        let m = encode(&Delivery { target: WindowId(1), key, down, repeat, held }, key.def().scan);
        (m.msg, m.wparam, m.lparam)
    }

    // Expected values are what a real window logs for the same key presses.
    #[test]
    fn matches_real_messages() {
        use Key::*;
        assert_eq!(enc(A, true, false, &[A]), (WM_KEYDOWN, 0x41, 0x001E_0001));
        assert_eq!(enc(A, true, true, &[A]), (WM_KEYDOWN, 0x41, 0x401E_0001));
        assert_eq!(enc(A, false, false, &[]), (WM_KEYUP, 0x41, 0xC01E_0001));
        assert_eq!(enc(LeftShift, true, false, &[LeftShift]), (WM_KEYDOWN, 0x10, 0x002A_0001));
        assert_eq!(enc(Up, true, false, &[Up]), (WM_KEYDOWN, 0x26, 0x0148_0001));
        assert_eq!(enc(Digit1, true, false, &[LeftAlt, Digit1]), (WM_SYSKEYDOWN, 0x31, 0x2002_0001));
        assert_eq!(enc(Digit1, true, false, &[LeftCtrl, LeftAlt]).0, WM_KEYDOWN);
        assert_eq!(enc(LeftAlt, false, false, &[]), (WM_SYSKEYUP, 0x12, 0xC038_0001));
        assert_eq!(enc(F10, true, false, &[F10]), (WM_SYSKEYDOWN, 0x79, 0x0044_0001));
    }
}
