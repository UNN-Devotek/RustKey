//! The physical keys RustKey knows about, with their platform codes and on-screen position.

/// Set on `Def::scan` for keys that carry the "extended" flag in Windows messages.
pub const EXTENDED: u16 = 0x100;

pub struct Def {
    /// Stable name used in the config file.
    pub name: &'static str,
    /// Short caption for the on-screen keyboard.
    pub label: &'static str,
    /// Windows virtual-key code.
    pub vk: u16,
    /// Windows set-1 scancode, plus `EXTENDED` where it applies.
    pub scan: u16,
    /// Linux evdev code (an X11 keycode is this plus 8).
    pub evdev: u8,
    /// Position and size on the on-screen keyboard, in key units.
    pub rect: (f32, f32, f32, f32),
}

macro_rules! keys {
    ($($id:ident $label:literal $vk:literal $scan:literal $evdev:literal ($x:literal $y:literal $w:literal $h:literal);)+) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u8)]
        pub enum Key { $($id),+ }

        pub const ALL: &[Key] = &[$(Key::$id),+];

        const DEFS: &[Def] = &[$(Def {
            name: stringify!($id), label: $label, vk: $vk, scan: $scan, evdev: $evdev,
            rect: ($x, $y, $w, $h),
        }),+];
    };
}

keys! {
    Escape "Esc" 0x1B 0x01 1 (0.0 0.0 1.0 1.0);
    F1 "F1" 0x70 0x3B 59 (2.0 0.0 1.0 1.0);
    F2 "F2" 0x71 0x3C 60 (3.0 0.0 1.0 1.0);
    F3 "F3" 0x72 0x3D 61 (4.0 0.0 1.0 1.0);
    F4 "F4" 0x73 0x3E 62 (5.0 0.0 1.0 1.0);
    F5 "F5" 0x74 0x3F 63 (6.5 0.0 1.0 1.0);
    F6 "F6" 0x75 0x40 64 (7.5 0.0 1.0 1.0);
    F7 "F7" 0x76 0x41 65 (8.5 0.0 1.0 1.0);
    F8 "F8" 0x77 0x42 66 (9.5 0.0 1.0 1.0);
    F9 "F9" 0x78 0x43 67 (11.0 0.0 1.0 1.0);
    F10 "F10" 0x79 0x44 68 (12.0 0.0 1.0 1.0);
    F11 "F11" 0x7A 0x57 87 (13.0 0.0 1.0 1.0);
    F12 "F12" 0x7B 0x58 88 (14.0 0.0 1.0 1.0);

    Grave "`" 0xC0 0x29 41 (0.0 1.25 1.0 1.0);
    Digit1 "1" 0x31 0x02 2 (1.0 1.25 1.0 1.0);
    Digit2 "2" 0x32 0x03 3 (2.0 1.25 1.0 1.0);
    Digit3 "3" 0x33 0x04 4 (3.0 1.25 1.0 1.0);
    Digit4 "4" 0x34 0x05 5 (4.0 1.25 1.0 1.0);
    Digit5 "5" 0x35 0x06 6 (5.0 1.25 1.0 1.0);
    Digit6 "6" 0x36 0x07 7 (6.0 1.25 1.0 1.0);
    Digit7 "7" 0x37 0x08 8 (7.0 1.25 1.0 1.0);
    Digit8 "8" 0x38 0x09 9 (8.0 1.25 1.0 1.0);
    Digit9 "9" 0x39 0x0A 10 (9.0 1.25 1.0 1.0);
    Digit0 "0" 0x30 0x0B 11 (10.0 1.25 1.0 1.0);
    Minus "-" 0xBD 0x0C 12 (11.0 1.25 1.0 1.0);
    Equal "=" 0xBB 0x0D 13 (12.0 1.25 1.0 1.0);
    Backspace "Back" 0x08 0x0E 14 (13.0 1.25 2.0 1.0);

    Tab "Tab" 0x09 0x0F 15 (0.0 2.25 1.5 1.0);
    Q "Q" 0x51 0x10 16 (1.5 2.25 1.0 1.0);
    W "W" 0x57 0x11 17 (2.5 2.25 1.0 1.0);
    E "E" 0x45 0x12 18 (3.5 2.25 1.0 1.0);
    R "R" 0x52 0x13 19 (4.5 2.25 1.0 1.0);
    T "T" 0x54 0x14 20 (5.5 2.25 1.0 1.0);
    Y "Y" 0x59 0x15 21 (6.5 2.25 1.0 1.0);
    U "U" 0x55 0x16 22 (7.5 2.25 1.0 1.0);
    I "I" 0x49 0x17 23 (8.5 2.25 1.0 1.0);
    O "O" 0x4F 0x18 24 (9.5 2.25 1.0 1.0);
    P "P" 0x50 0x19 25 (10.5 2.25 1.0 1.0);
    LeftBracket "[" 0xDB 0x1A 26 (11.5 2.25 1.0 1.0);
    RightBracket "]" 0xDD 0x1B 27 (12.5 2.25 1.0 1.0);
    Backslash "\\" 0xDC 0x2B 43 (13.5 2.25 1.5 1.0);

    CapsLock "Caps" 0x14 0x3A 58 (0.0 3.25 1.75 1.0);
    A "A" 0x41 0x1E 30 (1.75 3.25 1.0 1.0);
    S "S" 0x53 0x1F 31 (2.75 3.25 1.0 1.0);
    D "D" 0x44 0x20 32 (3.75 3.25 1.0 1.0);
    F "F" 0x46 0x21 33 (4.75 3.25 1.0 1.0);
    G "G" 0x47 0x22 34 (5.75 3.25 1.0 1.0);
    H "H" 0x48 0x23 35 (6.75 3.25 1.0 1.0);
    J "J" 0x4A 0x24 36 (7.75 3.25 1.0 1.0);
    K "K" 0x4B 0x25 37 (8.75 3.25 1.0 1.0);
    L "L" 0x4C 0x26 38 (9.75 3.25 1.0 1.0);
    Semicolon ";" 0xBA 0x27 39 (10.75 3.25 1.0 1.0);
    Quote "'" 0xDE 0x28 40 (11.75 3.25 1.0 1.0);
    Enter "Enter" 0x0D 0x1C 28 (12.75 3.25 2.25 1.0);

    LeftShift "Shift" 0xA0 0x2A 42 (0.0 4.25 2.25 1.0);
    Z "Z" 0x5A 0x2C 44 (2.25 4.25 1.0 1.0);
    X "X" 0x58 0x2D 45 (3.25 4.25 1.0 1.0);
    C "C" 0x43 0x2E 46 (4.25 4.25 1.0 1.0);
    V "V" 0x56 0x2F 47 (5.25 4.25 1.0 1.0);
    B "B" 0x42 0x30 48 (6.25 4.25 1.0 1.0);
    N "N" 0x4E 0x31 49 (7.25 4.25 1.0 1.0);
    M "M" 0x4D 0x32 50 (8.25 4.25 1.0 1.0);
    Comma "," 0xBC 0x33 51 (9.25 4.25 1.0 1.0);
    Period "." 0xBE 0x34 52 (10.25 4.25 1.0 1.0);
    Slash "/" 0xBF 0x35 53 (11.25 4.25 1.0 1.0);
    RightShift "Shift" 0xA1 0x36 54 (12.25 4.25 2.75 1.0);

    LeftCtrl "Ctrl" 0xA2 0x1D 29 (0.0 5.25 1.25 1.0);
    LeftWin "Win" 0x5B 0x15B 125 (1.25 5.25 1.25 1.0);
    LeftAlt "Alt" 0xA4 0x38 56 (2.5 5.25 1.25 1.0);
    Space "Space" 0x20 0x39 57 (3.75 5.25 6.25 1.0);
    RightAlt "Alt" 0xA5 0x138 100 (10.0 5.25 1.25 1.0);
    RightWin "Win" 0x5C 0x15C 126 (11.25 5.25 1.25 1.0);
    Menu "Menu" 0x5D 0x15D 127 (12.5 5.25 1.25 1.0);
    RightCtrl "Ctrl" 0xA3 0x11D 97 (13.75 5.25 1.25 1.0);

    PrintScreen "Prt" 0x2C 0x137 99 (15.25 0.0 1.0 1.0);
    ScrollLock "Scr" 0x91 0x46 70 (16.25 0.0 1.0 1.0);
    Pause "Pau" 0x13 0x45 119 (17.25 0.0 1.0 1.0);
    Insert "Ins" 0x2D 0x152 110 (15.25 1.25 1.0 1.0);
    Home "Hom" 0x24 0x147 102 (16.25 1.25 1.0 1.0);
    PageUp "PgU" 0x21 0x149 104 (17.25 1.25 1.0 1.0);
    Delete "Del" 0x2E 0x153 111 (15.25 2.25 1.0 1.0);
    End "End" 0x23 0x14F 107 (16.25 2.25 1.0 1.0);
    PageDown "PgD" 0x22 0x151 109 (17.25 2.25 1.0 1.0);
    Up "↑" 0x26 0x148 103 (16.25 4.25 1.0 1.0);
    Left "←" 0x25 0x14B 105 (15.25 5.25 1.0 1.0);
    Down "↓" 0x28 0x150 108 (16.25 5.25 1.0 1.0);
    Right "→" 0x27 0x14D 106 (17.25 5.25 1.0 1.0);

    NumLock "Num" 0x90 0x145 69 (18.5 1.25 1.0 1.0);
    NumDivide "/" 0x6F 0x135 98 (19.5 1.25 1.0 1.0);
    NumMultiply "*" 0x6A 0x37 55 (20.5 1.25 1.0 1.0);
    NumSubtract "-" 0x6D 0x4A 74 (21.5 1.25 1.0 1.0);
    Num7 "7" 0x67 0x47 71 (18.5 2.25 1.0 1.0);
    Num8 "8" 0x68 0x48 72 (19.5 2.25 1.0 1.0);
    Num9 "9" 0x69 0x49 73 (20.5 2.25 1.0 1.0);
    NumAdd "+" 0x6B 0x4E 78 (21.5 2.25 1.0 2.0);
    Num4 "4" 0x64 0x4B 75 (18.5 3.25 1.0 1.0);
    Num5 "5" 0x65 0x4C 76 (19.5 3.25 1.0 1.0);
    Num6 "6" 0x66 0x4D 77 (20.5 3.25 1.0 1.0);
    Num1 "1" 0x61 0x4F 79 (18.5 4.25 1.0 1.0);
    Num2 "2" 0x62 0x50 80 (19.5 4.25 1.0 1.0);
    Num3 "3" 0x63 0x51 81 (20.5 4.25 1.0 1.0);
    NumEnter "Ent" 0x0D 0x11C 96 (21.5 4.25 1.0 2.0);
    Num0 "0" 0x60 0x52 82 (18.5 5.25 2.0 1.0);
    NumDecimal "." 0x6E 0x53 83 (20.5 5.25 1.0 1.0);
}

/// Size of the on-screen keyboard in key units.
pub const LAYOUT_SIZE: (f32, f32) = (22.5, 6.25);

impl Key {
    pub fn def(self) -> &'static Def {
        &DEFS[self as usize]
    }

    pub fn from_name(name: &str) -> Option<Key> {
        ALL.iter().copied().find(|k| k.def().name == name)
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn from_evdev(code: u8) -> Option<Key> {
        ALL.iter().copied().find(|k| k.def().evdev == code)
    }

    /// Identify a key from the data Windows attaches to key events.
    ///
    /// The virtual key wins so that letters follow the user's layout; the scancode only
    /// separates keys that share one (left/right modifiers, numpad without Num Lock).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn from_windows(vk: u16, scan: u16, extended: bool) -> Option<Key> {
        let full = scan | if extended { EXTENDED } else { 0 };
        let by_scan = || ALL.iter().copied().find(|k| k.def().scan == full);
        match vk {
            // Generic Shift/Ctrl/Alt, Enter, and the navigation block.
            0x10..=0x12 | 0x0D | 0x0C | 0x21..=0x28 | 0x2D | 0x2E => by_scan(),
            _ => ALL.iter().copied().find(|k| k.def().vk == vk),
        }
    }

    /// Name for hotkey captions, where left and right modifiers have to be told apart.
    pub fn long_label(self) -> String {
        let label = self.def().label;
        match self {
            Key::LeftShift | Key::LeftCtrl | Key::LeftAlt | Key::LeftWin => format!("Left {label}"),
            Key::RightShift | Key::RightCtrl | Key::RightAlt | Key::RightWin => format!("Right {label}"),
            _ if self as u8 >= Key::NumDivide as u8 => format!("Num {label}"),
            _ => label.to_owned(),
        }
    }

    fn is_modifier(self) -> bool {
        matches!(
            self,
            Key::LeftShift
                | Key::RightShift
                | Key::LeftCtrl
                | Key::RightCtrl
                | Key::LeftAlt
                | Key::RightAlt
                | Key::LeftWin
                | Key::RightWin
        )
    }
}

/// A set of keys. Hotkeys, copied keys and the currently held keys are all one of these.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct KeySet(u128);

impl KeySet {
    pub fn contains(self, key: Key) -> bool {
        self.0 & (1 << key as u32) != 0
    }
    pub fn insert(&mut self, key: Key) {
        self.0 |= 1 << key as u32;
    }
    pub fn remove(&mut self, key: Key) {
        self.0 &= !(1 << key as u32);
    }
    pub fn toggle(&mut self, key: Key) {
        self.0 ^= 1 << key as u32;
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn len(self) -> usize {
        self.0.count_ones() as usize
    }
    pub fn iter(self) -> impl Iterator<Item = Key> {
        ALL.iter().copied().filter(move |k| self.contains(*k))
    }
    pub fn contains_all(self, other: KeySet) -> bool {
        self.0 & other.0 == other.0
    }
    pub fn modifiers(self) -> KeySet {
        self.iter().filter(|k| k.is_modifier()).collect()
    }
    pub fn shift(self) -> bool {
        self.contains(Key::LeftShift) || self.contains(Key::RightShift)
    }
    pub fn ctrl(self) -> bool {
        self.contains(Key::LeftCtrl) || self.contains(Key::RightCtrl)
    }
    pub fn alt(self) -> bool {
        self.contains(Key::LeftAlt) || self.contains(Key::RightAlt)
    }

    /// "Left Ctrl+F9", modifiers first. Empty sets read as "not set".
    pub fn describe(self) -> String {
        if self.is_empty() {
            return "not set".to_owned();
        }
        let (mods, rest): (Vec<Key>, Vec<Key>) = self.iter().partition(|k| k.is_modifier());
        let names: Vec<String> = mods.into_iter().chain(rest).map(Key::long_label).collect();
        names.join("+")
    }
}

impl FromIterator<Key> for KeySet {
    fn from_iter<I: IntoIterator<Item = Key>>(keys: I) -> Self {
        let mut set = KeySet::default();
        keys.into_iter().for_each(|k| set.insert(k));
        set
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_unique_and_fits_a_set() {
        assert!(ALL.len() <= 128);
        for (i, a) in ALL.iter().enumerate() {
            for b in &ALL[i + 1..] {
                let (da, db) = (a.def(), b.def());
                assert_ne!(da.name, db.name);
                assert_ne!(da.evdev, db.evdev, "{} / {}", da.name, db.name);
                assert_ne!(da.scan, db.scan, "{} / {}", da.name, db.name);
                // Enter is the only virtual key shared by two physical keys.
                assert!(da.vk != db.vk || da.vk == 0x0D, "{} / {}", da.name, db.name);
            }
        }
    }

    #[test]
    fn on_screen_keys_do_not_overlap() {
        for (i, a) in ALL.iter().enumerate() {
            let (ax, ay, aw, ah) = a.def().rect;
            assert!(ax + aw <= LAYOUT_SIZE.0 && ay + ah <= LAYOUT_SIZE.1);
            for b in &ALL[i + 1..] {
                let (bx, by, bw, bh) = b.def().rect;
                let apart = ax + aw <= bx || bx + bw <= ax || ay + ah <= by || by + bh <= ay;
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn windows_events_resolve_to_the_physical_key() {
        for k in ALL {
            let d = k.def();
            let got = Key::from_windows(d.vk, d.scan & 0xFF, d.scan & EXTENDED != 0);
            assert_eq!(got, Some(*k));
        }
        // Generic modifiers, as seen in WM_KEYDOWN.
        assert_eq!(Key::from_windows(0x10, 0x36, false), Some(Key::RightShift));
        assert_eq!(Key::from_windows(0x11, 0x1D, true), Some(Key::RightCtrl));
        // Numpad 7 with Num Lock off arrives as VK_HOME without the extended flag.
        assert_eq!(Key::from_windows(0x24, 0x47, false), Some(Key::Num7));
        assert_eq!(Key::from_windows(0x24, 0x47, true), Some(Key::Home));
        // AZERTY: the key labelled A sits on the QWERTY Q position.
        assert_eq!(Key::from_windows(0x41, 0x10, false), Some(Key::A));
    }

    #[test]
    fn describes_chords_with_modifiers_first() {
        let set: KeySet = [Key::F9, Key::LeftCtrl].into_iter().collect();
        assert_eq!(set.describe(), "Left Ctrl+F9");
        assert_eq!(KeySet::default().describe(), "not set");
    }
}
