//! Key delivery into Wine and Proton prefixes, through the helper in `bridge/`.

use crate::engine::{Delivery, WindowId};
use crate::winmsg;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::{env, fs, thread};

const HELPER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bridge.exe"));

/// How to start another program next to a running Wine program.
#[derive(PartialEq)]
struct Prefix {
    loader: PathBuf,
    path: Option<OsString>,
}

/// The helper running in one prefix, and the windows it serves.
pub struct Bridge {
    prefix: Prefix,
    child: Child,
    pipe: ChildStdin,
    windows: Vec<WindowId>,
}

pub fn is_wine(pid: u32) -> bool {
    fs::read_link(format!("/proc/{pid}/exe"))
        .is_ok_and(|exe| exe.file_name().is_some_and(|n| n.as_bytes().starts_with(b"wine")))
}

/// The program's own name for a Wine process, e.g. `Wow.exe`.
pub fn program_name(pid: u32) -> Option<String> {
    let cmdline = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let program = cmdline.split(|b| *b == 0).next()?;
    let name = program.rsplit(|b| matches!(b, b'\\' | b'/')).next()?;
    (!name.is_empty()).then(|| String::from_utf8_lossy(name).into_owned())
}

/// Route a window to a helper in its prefix, starting one if there is none yet.
pub fn connect(bridges: &mut Vec<Bridge>, window: WindowId, pid: u32) -> io::Result<()> {
    let environ = environ(pid)?;
    let prefix = Prefix {
        loader: loader(pid, &environ)?,
        path: environ.get(OsStr::new("WINEPREFIX")).cloned(),
    };
    if let Some(bridge) = bridges.iter_mut().find(|b| b.prefix == prefix) {
        if bridge.child.try_wait()?.is_none() {
            bridge.windows.push(window);
            return Ok(());
        }
    }
    bridges.retain(|b| b.prefix != prefix);

    let helper = install_helper()?;
    let mut child = Command::new(&prefix.loader)
        .arg(&helper)
        .env_clear()
        .envs(environ)
        // The game may see these through a container; ours are the ones valid out here.
        .envs(["DISPLAY", "XAUTHORITY"].into_iter().filter_map(|k| Some((k, env::var_os(k)?))))
        .env("WINEDEBUG", "-all")
        .current_dir(helper.parent().expect("helper has a parent"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let pipe = child.stdin.take().expect("stdin is piped");
    bridges.push(Bridge { prefix, child, pipe, windows: vec![window] });
    Ok(())
}

/// Stop serving a window. A helper with nothing left to do exits, so it never keeps a prefix
/// (and Steam's idea of a running game) alive.
pub fn disconnect(bridges: &mut Vec<Bridge>, window: WindowId) {
    for bridge in bridges.iter_mut() {
        bridge.windows.retain(|w| *w != window);
    }
    for bridge in bridges.extract_if(.., |b| b.windows.is_empty()) {
        let Bridge { pipe, mut child, .. } = bridge;
        drop(pipe);
        thread::spawn(move || child.wait());
    }
}

/// Send a key event if this window is served by a helper. `None` if it is not.
pub fn deliver(bridges: &mut [Bridge], d: &Delivery) -> Option<io::Result<()>> {
    let bridge = bridges.iter_mut().find(|b| b.windows.contains(&d.target))?;
    let m = winmsg::encode(d, d.key.def().scan);
    let mut record = [0; 16];
    for (slot, value) in record.chunks_exact_mut(4).zip([d.target.0 as u32, m.msg, m.wparam, m.lparam]) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
    Some(bridge.pipe.write_all(&record))
}

fn environ(pid: u32) -> io::Result<BTreeMap<OsString, OsString>> {
    // Per-process details Wine sets for its own children, and libraries injected into the game.
    const SKIP: [&str; 5] =
        ["WINELOADERNOEXEC", "WINEPRELOADRESERVE", "WINESERVERSOCKET", "LD_PRELOAD", "WAYLAND_DISPLAY"];
    let raw = fs::read(format!("/proc/{pid}/environ"))?;
    let pairs = raw.split(|b| *b == 0).filter_map(|entry| {
        let eq = entry.iter().position(|b| *b == b'=')?;
        let (key, value) = (&entry[..eq], &entry[eq + 1..]);
        (!SKIP.iter().any(|s| s.as_bytes() == key))
            .then(|| (OsString::from_vec(key.to_vec()), OsString::from_vec(value.to_vec())))
    });
    Ok(pairs.collect())
}

/// The `wine` that started this process. Mixing Wine versions in one prefix does not work.
fn loader(pid: u32, environ: &BTreeMap<OsString, OsString>) -> io::Result<PathBuf> {
    if let Some(loader) = environ.get(OsStr::new("WINELOADER")).map(PathBuf::from) {
        if loader.is_file() {
            return Ok(loader);
        }
    }
    let exe = fs::read_link(format!("/proc/{pid}/exe"))?;
    find_loader(&exe).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "its Wine installation was not found"))
}

/// `…/lib/wine/x86_64-unix/wine-preloader` belongs to `…/bin/wine`.
fn find_loader(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .skip(1)
        .flat_map(|dir| [dir.join("bin/wine64"), dir.join("bin/wine")])
        .find(|path| path.is_file())
}

fn install_helper() -> io::Result<PathBuf> {
    let cache = env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".cache")))
        .unwrap_or_else(env::temp_dir);
    let path = cache.join("rustkey/bridge.exe");
    if fs::read(&path).is_ok_and(|have| have == HELPER) {
        return Ok(path);
    }
    fs::create_dir_all(path.parent().expect("helper has a parent"))?;
    // A running copy cannot be overwritten, but it can be replaced.
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, HELPER)?;
    fs::rename(tmp, &path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_loader_above_the_running_binary() {
        let root = env::temp_dir().join(format!("rustkey-loader-{}", std::process::id()));
        let unix = root.join("files/lib/wine/x86_64-unix");
        fs::create_dir_all(&unix).unwrap();
        fs::create_dir_all(root.join("files/bin")).unwrap();
        fs::write(root.join("files/bin/wine"), "").unwrap();
        let found = find_loader(&unix.join("wine64-preloader"));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, Some(root.join("files/bin/wine")));
    }
}
