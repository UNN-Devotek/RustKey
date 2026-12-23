//! Profiles and hotkeys, stored as one JSON file in the user's config directory.

use crate::key::{Key, KeySet};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

#[derive(Clone, PartialEq, Debug)]
pub struct Profile {
    pub name: String,
    /// Keys copied to the other windows while this profile is active.
    pub keys: KeySet,
    /// Switches to this profile.
    pub hotkey: KeySet,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    /// Never empty.
    pub profiles: Vec<Profile>,
    /// Always a valid index into `profiles`.
    pub active: usize,
    pub start: KeySet,
    pub stop: KeySet,
    /// Last position of the overlay bar, in screen pixels.
    pub bar: Option<(i32, i32)>,
}

impl Default for Config {
    fn default() -> Self {
        use Key::*;
        // The same starting profile TopKey ships with.
        let keys = [
            Up, Down, Left, Right, Grave, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7,
            Digit8, Digit9, Digit0, Minus, Equal,
        ];
        Config {
            profiles: vec![Profile {
                name: "Default".into(),
                keys: keys.into_iter().collect(),
                hotkey: [LeftShift, F1].into_iter().collect(),
            }],
            active: 0,
            start: [LeftCtrl, F9].into_iter().collect(),
            stop: [LeftCtrl, F10].into_iter().collect(),
            bar: None,
        }
    }
}

/// On-disk form: keys by name, so the file stays readable and survives key table changes.
#[derive(Serialize, Deserialize)]
struct File {
    active_profile: String,
    start_hotkey: Vec<String>,
    stop_hotkey: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bar_position: Option<(i32, i32)>,
    profiles: Vec<FileProfile>,
}

#[derive(Serialize, Deserialize)]
struct FileProfile {
    name: String,
    keys: Vec<String>,
    #[serde(default)]
    hotkey: Vec<String>,
}

fn names(set: KeySet) -> Vec<String> {
    set.iter().map(|k| k.def().name.to_owned()).collect()
}

fn set(names: &[String]) -> KeySet {
    names.iter().filter_map(|n| Key::from_name(n)).collect()
}

impl Config {
    fn from_json(text: &str) -> Result<Config, serde_json::Error> {
        let file: File = serde_json::from_str(text)?;
        let profiles: Vec<Profile> = file
            .profiles
            .iter()
            .map(|p| Profile { name: p.name.clone(), keys: set(&p.keys), hotkey: set(&p.hotkey) })
            .collect();
        if profiles.is_empty() {
            return Ok(Config::default());
        }
        Ok(Config {
            active: profiles.iter().position(|p| p.name == file.active_profile).unwrap_or(0),
            profiles,
            start: set(&file.start_hotkey),
            stop: set(&file.stop_hotkey),
            bar: file.bar_position,
        })
    }

    fn to_json(&self) -> String {
        let file = File {
            active_profile: self.profiles[self.active].name.clone(),
            start_hotkey: names(self.start),
            stop_hotkey: names(self.stop),
            bar_position: self.bar,
            profiles: self
                .profiles
                .iter()
                .map(|p| FileProfile { name: p.name.clone(), keys: names(p.keys), hotkey: names(p.hotkey) })
                .collect(),
        };
        serde_json::to_string_pretty(&file).expect("config is plain data")
    }

    /// Load the saved config, or the defaults if there is none. An unreadable file is moved
    /// aside instead of being overwritten, and the reason is returned for the status line.
    pub fn load() -> (Config, Option<String>) {
        let path = path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Config::default(), None),
            Err(e) => return (Config::default(), Some(format!("Could not read settings: {e}"))),
        };
        match Config::from_json(&text) {
            Ok(config) => (config, None),
            Err(e) => {
                let _ = fs::rename(&path, path.with_extension("json.bad"));
                let note = format!("Settings were unreadable and moved to config.json.bad ({e})");
                (Config::default(), Some(note))
            }
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let path = path();
        fs::create_dir_all(path.parent().expect("config path has a parent"))?;
        // Write then rename, so a crash can never leave half a file behind.
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, self.to_json())?;
        fs::rename(tmp, path)
    }
}

fn path() -> PathBuf {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    #[cfg(windows)]
    let dir = var("APPDATA").unwrap_or_default().join("RustKey");
    #[cfg(not(windows))]
    let dir = var("XDG_CONFIG_HOME")
        .unwrap_or_else(|| var("HOME").unwrap_or_default().join(".config"))
        .join("rustkey");
    dir.join("config.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip() {
        let mut config = Config::default();
        config.profiles.push(Profile {
            name: "Healer \"2\"".into(),
            keys: [Key::Q, Key::NumEnter].into_iter().collect(),
            hotkey: KeySet::default(),
        });
        config.active = 1;
        config.bar = Some((-1200, 4));
        assert_eq!(Config::from_json(&config.to_json()).unwrap(), config);
    }

    #[test]
    fn tolerates_unknown_keys_and_a_missing_active_profile() {
        let text = r#"{"active_profile":"gone","start_hotkey":["F9","Nope"],"stop_hotkey":[],
            "profiles":[{"name":"a","keys":["A"]}]}"#;
        let config = Config::from_json(text).unwrap();
        assert_eq!(config.active, 0);
        assert_eq!(config.start, [Key::F9].into_iter().collect());
        assert_eq!(config.bar, None);
    }

    #[test]
    fn never_yields_an_empty_profile_list() {
        let text = r#"{"active_profile":"","start_hotkey":[],"stop_hotkey":[],"profiles":[]}"#;
        assert!(!Config::from_json(text).unwrap().profiles.is_empty());
        assert!(Config::from_json("{").is_err());
    }
}
