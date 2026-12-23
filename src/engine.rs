//! Decides which key events go to which windows. No platform code and no I/O.

use crate::config::Config;
use crate::key::{Key, KeySet};

/// An HWND on Windows, an X11 window on Linux. Zero means "no window".
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct WindowId(pub usize);

/// One key event to deliver to one window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Delivery {
    pub target: WindowId,
    pub key: Key,
    pub down: bool,
    /// The key was already down (keyboard auto-repeat).
    pub repeat: bool,
    /// Keys physically held right now, for modifier flags.
    pub held: KeySet,
}

pub struct Engine {
    pub config: Config,
    /// Set while the user is recording a hotkey, so the chord does not fire.
    pub hotkeys_paused: bool,
    running: bool,
    targets: Vec<WindowId>,
    held: KeySet,
    /// Key-downs delivered whose key-up is still owed. This is what prevents stuck keys.
    owed: Vec<(WindowId, Key)>,
    outbox: Vec<Delivery>,
}

impl Engine {
    pub fn new(config: Config) -> Engine {
        Engine {
            config,
            hotkeys_paused: false,
            running: false,
            targets: Vec::new(),
            held: KeySet::default(),
            owed: Vec::new(),
            outbox: Vec::new(),
        }
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn targets(&self) -> &[WindowId] {
        &self.targets
    }

    /// Events waiting to be delivered, in order.
    pub fn take_outbox(&mut self) -> Vec<Delivery> {
        std::mem::take(&mut self.outbox)
    }

    /// Feed one physical key event. Returns true if a hotkey changed what the UI shows.
    pub fn key_event(&mut self, key: Key, down: bool, foreground: WindowId) -> bool {
        if !down {
            self.held.remove(key);
            self.release(|_, k| k == key);
            return false;
        }
        let repeat = self.held.contains(key);
        self.held.insert(key);
        if !repeat
            && !self.hotkeys_paused
            && let Some(changed) = self.hotkey(key)
        {
            return changed;
        }
        let copied = self.config.profiles[self.config.active].keys.contains(key);
        if self.running && copied && self.targets.contains(&foreground) {
            for i in 0..self.targets.len() {
                let target = self.targets[i];
                if target == foreground {
                    continue;
                }
                let sent = self.owed.contains(&(target, key));
                if !sent {
                    self.owed.push((target, key));
                }
                self.outbox.push(Delivery { target, key, down: true, repeat: sent, held: self.held });
            }
        }
        false
    }

    /// Act on the hotkey that `key` just completed. `Some` means there was one.
    ///
    /// Other held keys do not get in the way, so Stop works while running forward, but
    /// modifiers have to match: Ctrl+Shift+F9 is not Ctrl+F9.
    fn hotkey(&mut self, key: Key) -> Option<bool> {
        let held = self.held;
        let config = &self.config;
        let hit = |chord: KeySet| {
            chord.contains(key) && held.contains_all(chord) && held.modifiers() == chord.modifiers()
        };
        // With both "1" and "1+2" set, pressing 2 while holding 1 means the longer one.
        let chords = [config.start, config.stop].into_iter().chain(config.profiles.iter().map(|p| p.hotkey));
        let best = chords.filter(|c| hit(*c)).max_by_key(|c| c.len())?;

        if best == config.start || best == config.stop {
            // The same chord on both makes it a toggle.
            let run = if config.start == config.stop { !self.running } else { best == config.start };
            let changed = run != self.running;
            self.set_running(run);
            return Some(changed);
        }
        let profile = config.profiles.iter().position(|p| p.hotkey == best)?;
        let changed = profile != config.active;
        self.set_profile(profile);
        Some(changed)
    }

    pub fn set_running(&mut self, running: bool) {
        if !running {
            self.release(|_, _| true);
        }
        self.running = running;
    }

    pub fn set_profile(&mut self, index: usize) {
        if index != self.config.active && index < self.config.profiles.len() {
            self.release(|_, _| true);
            self.config.active = index;
        }
    }

    pub fn toggle_target(&mut self, id: WindowId) {
        if self.targets.contains(&id) {
            self.release(|t, _| t == id);
            self.targets.retain(|t| *t != id);
        } else {
            self.targets.push(id);
        }
    }

    /// Forget targets whose window is gone. Returns the ones removed.
    pub fn drop_targets(&mut self, alive: impl Fn(WindowId) -> bool) -> Vec<WindowId> {
        let gone: Vec<WindowId> = self.targets.iter().copied().filter(|t| !alive(*t)).collect();
        self.targets.retain(|t| !gone.contains(t));
        self.owed.retain(|(t, _)| !gone.contains(t));
        gone
    }

    /// Correct the held keys after a stretch where events may have been missed (lock screen,
    /// elevated windows, focus on a native Wayland window).
    pub fn resync(&mut self, held: KeySet) {
        self.held = held;
        self.release(|_, k| !held.contains(k));
    }

    fn release(&mut self, matches: impl Fn(WindowId, Key) -> bool) {
        let held = self.held;
        let outbox = &mut self.outbox;
        self.owed.retain(|&(target, key)| {
            let hit = matches(target, key);
            if hit {
                outbox.push(Delivery { target, key, down: false, repeat: false, held });
            }
            !hit
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Profile;

    const A: WindowId = WindowId(1);
    const B: WindowId = WindowId(2);
    const C: WindowId = WindowId(3);
    const OTHER: WindowId = WindowId(9);

    fn engine() -> Engine {
        let mut e = Engine::new(Config::default());
        [A, B, C].into_iter().for_each(|w| e.toggle_target(w));
        e.set_running(true);
        e
    }

    /// Drain the outbox as (window, key, down).
    fn sent(e: &mut Engine) -> Vec<(usize, Key, bool)> {
        e.take_outbox().iter().map(|d| (d.target.0, d.key, d.down)).collect()
    }

    /// Press and release a combination; true if any step reported a change.
    fn chord(e: &mut Engine, keys: &[Key]) -> bool {
        let mut changed = false;
        for key in keys {
            changed |= e.key_event(*key, true, A);
        }
        for key in keys.iter().rev() {
            e.key_event(*key, false, A);
        }
        changed
    }

    #[test]
    fn copies_to_every_target_except_the_focused_one() {
        let mut e = engine();
        e.key_event(Key::Digit1, true, B);
        e.key_event(Key::Digit1, false, B);
        let k = Key::Digit1;
        assert_eq!(sent(&mut e), [(1, k, true), (3, k, true), (1, k, false), (3, k, false)]);
    }

    #[test]
    fn ignores_unselected_keys_and_unlisted_windows() {
        let mut e = engine();
        e.key_event(Key::Q, true, A);
        e.key_event(Key::Digit1, true, OTHER);
        e.key_event(Key::Digit2, true, WindowId::default());
        assert_eq!(sent(&mut e), []);
    }

    #[test]
    fn marks_auto_repeat() {
        let mut e = engine();
        e.key_event(Key::Up, true, A);
        e.key_event(Key::Up, true, A);
        let repeats: Vec<bool> = e.take_outbox().iter().map(|d| d.repeat).collect();
        assert_eq!(repeats, [false, false, true, true]);
    }

    #[test]
    fn a_key_released_elsewhere_is_still_released_in_the_targets() {
        let mut e = engine();
        e.key_event(Key::Up, true, A);
        sent(&mut e);
        e.key_event(Key::Up, false, OTHER);
        assert_eq!(sent(&mut e), [(2, Key::Up, false), (3, Key::Up, false)]);
    }

    #[test]
    fn stopping_switching_and_removing_release_held_keys() {
        let up = |w| (w, Key::Up, false);

        let mut e = engine();
        e.key_event(Key::Up, true, A);
        sent(&mut e);
        e.toggle_target(B);
        assert_eq!(sent(&mut e), [up(2)]);
        e.set_running(false);
        assert_eq!(sent(&mut e), [up(3)]);
        e.key_event(Key::Up, false, A);
        assert_eq!(sent(&mut e), []);

        let mut e = engine();
        e.config.profiles.push(Profile { name: "2".into(), ..e.config.profiles[0].clone() });
        e.key_event(Key::Up, true, A);
        sent(&mut e);
        e.set_profile(1);
        assert_eq!(sent(&mut e), [up(2), up(3)]);
    }

    #[test]
    fn resync_releases_keys_whose_release_was_missed() {
        let mut e = engine();
        e.key_event(Key::Up, true, A);
        e.key_event(Key::Down, true, A);
        sent(&mut e);
        e.resync([Key::Down].into_iter().collect());
        assert_eq!(sent(&mut e), [(2, Key::Up, false), (3, Key::Up, false)]);
    }

    #[test]
    fn start_and_stop_hotkeys() {
        let mut e = engine();
        assert!(chord(&mut e, &[Key::LeftCtrl, Key::F10]));
        assert!(!e.running());
        assert!(!chord(&mut e, &[Key::LeftCtrl, Key::F10]), "already stopped");
        // Another modifier makes it a different combination.
        chord(&mut e, &[Key::LeftShift, Key::LeftCtrl, Key::F9]);
        assert!(!e.running());
        assert!(chord(&mut e, &[Key::LeftCtrl, Key::F9]));
        assert!(e.running());
    }

    #[test]
    fn stop_works_while_other_keys_are_held() {
        let mut e = engine();
        e.key_event(Key::Up, true, A);
        sent(&mut e);
        assert!(chord(&mut e, &[Key::LeftCtrl, Key::F10]));
        assert!(!e.running());
        assert_eq!(sent(&mut e), [(2, Key::Up, false), (3, Key::Up, false)]);
    }

    #[test]
    fn the_longest_matching_hotkey_wins() {
        let mut e = engine();
        let profile = |keys: &[Key]| Profile {
            name: String::new(),
            keys: KeySet::default(),
            hotkey: keys.iter().copied().collect(),
        };
        e.config.profiles = vec![profile(&[]), profile(&[Key::F2]), profile(&[Key::F1, Key::F2])];
        e.key_event(Key::F1, true, A);
        e.key_event(Key::F2, true, A);
        assert_eq!(e.config.active, 2);
    }

    #[test]
    fn one_chord_for_both_toggles_once_per_press() {
        let mut e = engine();
        e.config.stop = e.config.start;
        e.key_event(Key::LeftCtrl, true, A);
        e.key_event(Key::F9, true, A);
        e.key_event(Key::F9, true, A); // auto-repeat must not flip it back
        assert!(!e.running());
        e.key_event(Key::F9, false, A);
        e.key_event(Key::F9, true, A);
        assert!(e.running());
    }

    #[test]
    fn profile_hotkey_switches_even_while_stopped() {
        let mut e = engine();
        e.set_running(false);
        e.config.profiles.push(Profile {
            name: "Two".into(),
            keys: KeySet::default(),
            hotkey: [Key::LeftShift, Key::F2].into_iter().collect(),
        });
        assert!(chord(&mut e, &[Key::LeftShift, Key::F2]));
        assert_eq!(e.config.active, 1);
    }

    #[test]
    fn hotkeys_are_not_copied_and_can_be_paused() {
        let mut e = engine();
        e.config.start = [Key::Digit1].into_iter().collect();
        e.key_event(Key::Digit1, true, A);
        assert_eq!(sent(&mut e), []);
        e.key_event(Key::Digit1, false, A);
        e.set_running(false);
        e.hotkeys_paused = true;
        e.key_event(Key::Digit1, true, A);
        assert!(!e.running());
    }

    #[test]
    fn unset_hotkeys_never_match() {
        let mut e = engine();
        e.config.stop = KeySet::default();
        e.config.profiles[0].hotkey = KeySet::default();
        chord(&mut e, &[Key::Q]);
        assert!(e.running());
    }

    #[test]
    fn closed_windows_are_dropped_without_sending() {
        let mut e = engine();
        e.key_event(Key::Up, true, A);
        sent(&mut e);
        assert_eq!(e.drop_targets(|w| w != B), [B]);
        assert_eq!(e.targets(), [A, C]);
        assert_eq!(sent(&mut e), []);
    }
}
