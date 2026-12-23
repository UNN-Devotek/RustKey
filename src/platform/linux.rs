//! X11 backend. On Wayland desktops this runs through XWayland, where almost all games live;
//! native Wayland windows cannot be listed or reached by any program.

use super::{WindowInfo, wine};
use crate::canvas::{Canvas, physical};
use crate::config::Config;
use crate::engine::{Delivery, WindowId};
use crate::key::{ALL, Key, KeySet};
use crate::shared::{self, lock};
use crate::ui::{App, BAR_SIZE, Effect, PANEL_SIZE, Surface};
use std::{fs, thread};
use x11rb::CURRENT_TIME;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::ReplyError;
use x11rb::properties::{WmHints, WmSizeHints, WmSizeHintsSpecification};
use x11rb::protocol::Event;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::xinput::{self, ConnectionExt as _, KeyEventFlags, XIEventMask};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        UTF8_STRING,
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_WM_ICON,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_STATE,
        _NET_WM_STATE_ABOVE,
        _NET_WM_STATE_SKIP_TASKBAR,
        _RUSTKEY_INSTANCE,
        _RUSTKEY_EVENT,
    }
}

/// Values carried by a `_RUSTKEY_EVENT` client message.
const STATE_CHANGED: u32 = 0;
const WINDOWS_CHANGED: u32 = 1;
const FOCUS_CHANGED: u32 = 2;
const SHOW_PANEL: u32 = 3;

pub fn show_error(message: &str) {
    eprintln!("rustkey: {message}");
}

fn connect() -> Res<(RustConnection, Window, Atoms)> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let atoms = Atoms::new(&conn)?.reply()?;
    Ok((conn, root, atoms))
}

fn notify(conn: &RustConnection, atoms: &Atoms, window: Window, what: u32) -> Res<()> {
    let event = ClientMessageEvent::new(32, window, atoms._RUSTKEY_EVENT, [what, 0, 0, 0, 0]);
    conn.send_event(false, window, EventMask::NO_EVENT, event)?;
    conn.flush()?;
    Ok(())
}

// ---- keycodes --------------------------------------------------------------------------

/// Which key each X11 keycode is, and what it types.
struct Keymap {
    keys: Vec<Option<Key>>,
    /// Keysyms per keycode: plain and shifted.
    syms: Vec<[u32; 2]>,
}

impl Keymap {
    fn load(conn: &RustConnection) -> Res<Keymap> {
        let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
        let reply = conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        let mut keys: Vec<Option<Key>> = (0..=255u8).map(|c| Key::from_evdev(c.wrapping_sub(8))).collect();
        let mut syms = vec![[0; 2]; 256];
        for (i, s) in reply.keysyms.chunks(reply.keysyms_per_keycode as usize).enumerate() {
            let code = min as usize + i;
            syms[code] = [s.first().copied().unwrap_or(0), s.get(1).copied().unwrap_or(0)];
            // Letters follow the user's layout, so the on-screen A is the key that types A.
            if let Ok(c @ b'a'..=b'z') = u8::try_from(syms[code][0]) {
                keys[code] = Key::from_name((c.to_ascii_uppercase() as char).encode_utf8(&mut [0; 4]));
            }
        }
        Ok(Keymap { keys, syms })
    }

    fn code(&self, key: Key) -> Option<u8> {
        self.keys.iter().position(|k| *k == Some(key)).map(|c| c as u8)
    }

    fn held(&self, conn: &RustConnection) -> Res<KeySet> {
        let down = conn.query_keymap()?.reply()?.keys;
        Ok((0..256).filter(|c| down[c / 8] & (1 << (c % 8)) != 0).filter_map(|c| self.keys[c]).collect())
    }

    fn typed(&self, code: u8, state: KeyButMask) -> Option<char> {
        let [plain, shifted] = self.syms[code as usize];
        let sym = if state.contains(KeyButMask::SHIFT) { shifted } else { plain };
        let c = match sym {
            0x20..=0x7E | 0xA0..=0xFF => char::from_u32(sym),
            0x0100_0000..=0x0110_FFFF => char::from_u32(sym - 0x0100_0000),
            _ => None,
        }?;
        // Caps Lock only affects letters.
        let flip = state.contains(KeyButMask::LOCK) && !state.contains(KeyButMask::SHIFT);
        Some(if flip { c.to_uppercase().next().unwrap_or(c) } else { c })
    }
}

// ---- delivery --------------------------------------------------------------------------

pub struct Sender {
    conn: RustConnection,
    root: Window,
    codes: Vec<Option<u8>>,
    bridges: Vec<wine::Bridge>,
    problem: Option<String>,
}

impl Sender {
    fn new() -> Res<Sender> {
        let (conn, root, _) = connect()?;
        let map = Keymap::load(&conn)?;
        let codes = ALL.iter().map(|k| map.code(*k)).collect();
        Ok(Sender { conn, root, codes, bridges: Vec::new(), problem: None })
    }

    pub fn problem(&self) -> Option<String> {
        self.problem.clone()
    }

    pub fn add(&mut self, window: &WindowInfo) {
        self.problem = None;
        if wine::is_wine(window.pid)
            && let Err(e) = wine::connect(&mut self.bridges, window.id, window.pid)
        {
            self.problem = Some(format!("Cannot send keys to {}: {e}", window.process));
        }
    }

    pub fn remove(&mut self, id: WindowId) {
        wine::disconnect(&mut self.bridges, id);
    }

    pub fn deliver(&mut self, deliveries: &[Delivery]) {
        for d in deliveries {
            match wine::deliver(&mut self.bridges, d) {
                Some(Ok(())) => {}
                Some(Err(e)) => {
                    self.problem =
                        Some(format!("The Wine helper stopped ({e}). Untick and tick the window again."))
                }
                None => self.deliver_x11(d),
            }
        }
        // A lost X connection ends the UI thread, which reports it.
        let _ = self.conn.flush();
    }

    fn deliver_x11(&self, d: &Delivery) {
        let Some(code) = self.codes[d.key as usize] else { return };
        let mut state = KeyButMask::default();
        for (on, mask) in [
            (d.held.shift(), KeyButMask::SHIFT),
            (d.held.ctrl(), KeyButMask::CONTROL),
            (d.held.alt(), KeyButMask::MOD1),
        ] {
            if on {
                state |= mask;
            }
        }
        let window = d.target.0 as Window;
        let event = KeyPressEvent {
            response_type: if d.down { KEY_PRESS_EVENT } else { KEY_RELEASE_EVENT },
            detail: code,
            sequence: 0,
            time: CURRENT_TIME,
            root: self.root,
            event: window,
            child: x11rb::NONE,
            root_x: 0,
            root_y: 0,
            event_x: 0,
            event_y: 0,
            state,
            same_screen: true,
        };
        let mask = if d.down { EventMask::KEY_PRESS } else { EventMask::KEY_RELEASE };
        if let Ok(cookie) = self.conn.send_event(false, window, mask, event) {
            cookie.ignore_error(); // the window may have just closed
        }
    }
}

// ---- input thread ----------------------------------------------------------------------

fn active_window(conn: &RustConnection, root: Window, atoms: &Atoms) -> Res<WindowId> {
    let reply = conn.get_property(false, root, atoms._NET_ACTIVE_WINDOW, AtomEnum::ANY, 0, 1)?.reply()?;
    let id = reply.value32().and_then(|mut v| v.next()).unwrap_or(0);
    Ok(WindowId(id as usize))
}

/// Watches the keyboard and the focused window. Raw events arrive no matter which X11 window
/// has focus, and need no special permissions.
fn watch_input(ui: Window) -> Res<()> {
    let (conn, root, atoms) = connect()?;
    conn.xinput_xi_query_version(2, 2)?.reply()?;
    let mask = XIEventMask::RAW_KEY_PRESS | XIEventMask::RAW_KEY_RELEASE;
    let masters = u16::from(xinput::Device::ALL_MASTER);
    conn.xinput_xi_select_events(root, &[xinput::EventMask { deviceid: masters, mask: vec![mask] }])?;
    let watch = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    conn.change_window_attributes(root, &watch)?.check()?;

    let mut keymap = Keymap::load(&conn)?;
    let mut foreground = active_window(&conn, root, &atoms)?;
    loop {
        let (code, down) = match conn.wait_for_event()? {
            Event::XinputRawKeyPress(e) => (e.detail, true),
            Event::XinputRawKeyRelease(e) if !e.flags.contains(KeyEventFlags::KEY_REPEAT) => {
                (e.detail, false)
            }
            Event::PropertyNotify(e) if e.atom == atoms._NET_ACTIVE_WINDOW => {
                foreground = active_window(&conn, root, &atoms)?;
                let held = keymap.held(&conn)?;
                let mut core = lock();
                core.engine.resync(held);
                core.flush();
                drop(core);
                notify(&conn, &atoms, ui, FOCUS_CHANGED)?;
                continue;
            }
            Event::PropertyNotify(e) if e.atom == atoms._NET_CLIENT_LIST => {
                notify(&conn, &atoms, ui, WINDOWS_CHANGED)?;
                continue;
            }
            Event::MappingNotify(_) => {
                keymap = Keymap::load(&conn)?;
                continue;
            }
            _ => continue,
        };
        let Some(key) = keymap.keys.get(code as usize).copied().flatten() else { continue };
        let mut core = lock();
        let changed = core.engine.key_event(key, down, foreground);
        core.flush();
        drop(core);
        if changed {
            notify(&conn, &atoms, ui, STATE_CHANGED)?;
        }
    }
}

// ---- windows ---------------------------------------------------------------------------

fn window_pid(conn: &RustConnection, atoms: &Atoms, window: Window) -> Res<Option<u32>> {
    // The X server knows the real process even when the program lives in a container.
    let spec = ClientIdSpec { client: window, mask: ClientIdMask::LOCAL_CLIENT_PID };
    if let Ok(reply) = conn.res_query_client_ids(&[spec])?.reply()
        && let Some(pid) = reply.ids.iter().find_map(|id| id.value.first().copied())
    {
        return Ok(Some(pid));
    }
    let reply = conn.get_property(false, window, atoms._NET_WM_PID, AtomEnum::CARDINAL, 0, 1)?.reply()?;
    Ok(reply.value32().and_then(|mut v| v.next()))
}

fn window_info(conn: &RustConnection, atoms: &Atoms, window: Window) -> Res<Option<WindowInfo>> {
    let state = conn.get_property(false, window, atoms._NET_WM_STATE, AtomEnum::ATOM, 0, 64)?.reply()?;
    if state.value32().is_some_and(|mut v| v.any(|a| a == atoms._NET_WM_STATE_SKIP_TASKBAR)) {
        return Ok(None);
    }
    let text = |property: Atom, kind: Atom| -> Result<String, ReplyError> {
        let reply = conn.get_property(false, window, property, kind, 0, 256)?.reply()?;
        Ok(String::from_utf8_lossy(&reply.value).trim().to_owned())
    };
    let mut title = text(atoms._NET_WM_NAME, atoms.UTF8_STRING)?;
    if title.is_empty() {
        title = text(AtomEnum::WM_NAME.into(), AtomEnum::ANY.into())?;
    }
    let pid = window_pid(conn, atoms, window)?.unwrap_or(0);
    if pid == std::process::id() || title.is_empty() {
        return Ok(None);
    }
    let process = if wine::is_wine(pid) {
        wine::program_name(pid)
    } else {
        fs::read_to_string(format!("/proc/{pid}/comm")).ok().map(|s| s.trim().to_owned())
    };
    let process = process.unwrap_or_else(|| "unknown program".to_owned());
    Ok(Some(WindowInfo { id: WindowId(window as usize), title, process, pid }))
}

fn client_list(conn: &RustConnection, root: Window, atoms: &Atoms) -> Res<Vec<Window>> {
    let list = conn.get_property(false, root, atoms._NET_CLIENT_LIST, AtomEnum::WINDOW, 0, 4096)?.reply()?;
    Ok(list.value32().map(Iterator::collect).unwrap_or_default())
}

/// One of our own windows.
struct Pane {
    window: Window,
    canvas: Canvas,
    visible: bool,
}

struct Ui {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
    gc: Gcontext,
    scale: f32,
    keymap: Keymap,
    bar: Pane,
    panel: Pane,
    bar_pos: (i32, i32),
    /// Pointer offset inside the bar while it is being dragged.
    drag: Option<(i32, i32)>,
    app: App,
}

pub fn run() -> Result<(), String> {
    start().map_err(|e| match e.downcast_ref::<x11rb::errors::ConnectError>() {
        Some(_) => format!("could not reach an X11 display ({e}). On Wayland, XWayland must be enabled."),
        None => e.to_string(),
    })
}

fn start() -> Res<()> {
    let (conn, root, atoms) = connect()?;

    // Two copies would send every key twice, so a second launch just opens the first one's panel.
    let owner = conn.get_selection_owner(atoms._RUSTKEY_INSTANCE)?.reply()?.owner;
    if owner != x11rb::NONE {
        return notify(&conn, &atoms, owner, SHOW_PANEL);
    }

    let (config, notice) = Config::load();
    let bar_pos = config.bar;
    let app = App::new(config.clone(), notice);
    shared::init(config, Sender::new()?);

    let dpi: Option<f32> =
        x11rb::resource_manager::new_from_default(&conn)?.get_value("Xft.dpi", "").ok().flatten();
    let scale = (dpi.unwrap_or(96.0) / 96.0).clamp(1.0, 4.0);
    let gc = conn.generate_id()?;
    conn.create_gc(gc, root, &CreateGCAux::new().graphics_exposures(0))?;
    let bar = pane(&conn, root, BAR_SIZE, scale, true)?;
    let panel = pane(&conn, root, PANEL_SIZE, scale, false)?;
    let keymap = Keymap::load(&conn)?;
    let mut ui = Ui { conn, root, atoms, gc, scale, keymap, bar, panel, bar_pos: (0, 0), drag: None, app };
    ui.setup(bar_pos)?;

    let bar = ui.bar.window;
    thread::Builder::new().name("input".into()).spawn(move || {
        if let Err(e) = watch_input(bar) {
            show_error(&format!("keyboard input stopped: {e}"));
            std::process::exit(1);
        }
    })?;
    ui.run()
}

fn pane(conn: &RustConnection, root: Window, size: (f32, f32), scale: f32, bar: bool) -> Res<Pane> {
    let canvas = Canvas::new(size, scale);
    let window = conn.generate_id()?;
    let mut events = EventMask::EXPOSURE
        | EventMask::POINTER_MOTION
        | EventMask::LEAVE_WINDOW
        | EventMask::BUTTON_PRESS
        | EventMask::BUTTON_RELEASE;
    if !bar {
        events |= EventMask::KEY_PRESS | EventMask::KEY_RELEASE | EventMask::FOCUS_CHANGE;
    }
    // Bypassing the window manager keeps the bar above full-screen games and means that
    // clicking it never takes focus from the game.
    let aux = CreateWindowAux::new().event_mask(events).override_redirect(u32::from(bar));
    let (w, h) = (canvas.width as u16, canvas.height as u16);
    conn.create_window(0, window, root, 0, 0, w, h, 0, WindowClass::INPUT_OUTPUT, 0, &aux)?;
    Ok(Pane { window, canvas, visible: false })
}

impl Ui {
    fn setup(&mut self, saved: Option<(i32, i32)>) -> Res<()> {
        let (conn, atoms) = (&self.conn, &self.atoms);
        for pane in [&self.bar, &self.panel] {
            let w = pane.window;
            conn.change_property8(
                PropMode::REPLACE,
                w,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                b"rustkey\0RustKey\0",
            )?;
            conn.change_property8(PropMode::REPLACE, w, AtomEnum::WM_NAME, AtomEnum::STRING, b"RustKey")?;
            conn.change_property8(PropMode::REPLACE, w, atoms._NET_WM_NAME, atoms.UTF8_STRING, b"RustKey")?;
            conn.change_property32(
                PropMode::REPLACE,
                w,
                atoms._NET_WM_PID,
                AtomEnum::CARDINAL,
                &[std::process::id()],
            )?;
        }
        let w = self.panel.window;
        conn.change_property32(
            PropMode::REPLACE,
            w,
            atoms.WM_PROTOCOLS,
            AtomEnum::ATOM,
            &[atoms.WM_DELETE_WINDOW],
        )?;
        conn.change_property32(
            PropMode::REPLACE,
            w,
            atoms._NET_WM_STATE,
            AtomEnum::ATOM,
            &[atoms._NET_WM_STATE_ABOVE],
        )?;
        conn.change_property32(PropMode::REPLACE, w, atoms._NET_WM_ICON, AtomEnum::CARDINAL, &icon())?;
        WmHints { input: Some(true), ..WmHints::new() }.set(conn, w)?;
        conn.set_selection_owner(self.bar.window, atoms._RUSTKEY_INSTANCE, CURRENT_TIME)?;

        conn.randr_select_input(self.root, randr::NotifyMask::SCREEN_CHANGE)?;
        self.move_bar(saved)?;
        self.conn.map_window(self.bar.window)?;
        self.bar.visible = true;
        self.refresh_windows()?;
        self.show_panel(true)
    }

    /// Monitors as (x, y, width, height), the primary one first.
    fn monitors(&self) -> Res<Vec<(i32, i32, i32, i32)>> {
        let mut monitors = self.conn.randr_get_monitors(self.root, true)?.reply()?.monitors;
        monitors.sort_by_key(|m| !m.primary);
        Ok(monitors.iter().map(|m| (m.x.into(), m.y.into(), m.width.into(), m.height.into())).collect())
    }

    /// The saved spot if it is still on a screen, otherwise the top centre of the primary one.
    fn place_bar(&self, saved: Option<(i32, i32)>) -> Res<(i32, i32)> {
        let (w, h) = (self.bar.canvas.width as i32, self.bar.canvas.height as i32);
        let monitors = self.monitors()?;
        let on_screen = |(x, y): (i32, i32)| {
            let (cx, cy) = (x + w / 2, y + h / 2);
            monitors.iter().any(|m| cx >= m.0 && cx < m.0 + m.2 && cy >= m.1 && cy < m.1 + m.3)
        };
        let m = monitors.first().copied().unwrap_or((0, 0, 1280, 720));
        Ok(saved.filter(|p| on_screen(*p)).unwrap_or((m.0 + (m.2 - w) / 2, m.1)))
    }

    fn move_bar(&mut self, to: Option<(i32, i32)>) -> Res<()> {
        self.bar_pos = self.place_bar(to)?;
        let at = ConfigureWindowAux::new().x(self.bar_pos.0).y(self.bar_pos.1);
        self.conn.configure_window(self.bar.window, &at)?;
        Ok(())
    }

    fn show_panel(&mut self, show: bool) -> Res<()> {
        let w = self.panel.window;
        self.panel.visible = show;
        if !show {
            self.conn.unmap_window(w)?;
            return Ok(());
        }
        // Drop down from the bar, kept on the same monitor.
        let (pw, ph) = physical(PANEL_SIZE, self.scale);
        let (pw, ph) = (pw as i32, ph as i32);
        let (bw, bh) = (self.bar.canvas.width as i32, self.bar.canvas.height as i32);
        let (cx, cy) = (self.bar_pos.0 + bw / 2, self.bar_pos.1 + bh / 2);
        let monitors = self.monitors()?;
        let m = monitors
            .iter()
            .find(|m| cx >= m.0 && cx < m.0 + m.2 && cy >= m.1 && cy < m.1 + m.3)
            .copied()
            .unwrap_or((0, 0, pw, ph));
        let gap = (48.0 * self.scale) as i32; // room for the title bar
        let below = self.bar_pos.1 + bh + gap;
        let y = if below + ph <= m.1 + m.3 { below } else { self.bar_pos.1 - ph - gap / 4 };
        let x = (cx - pw / 2).min(m.0 + m.2 - pw).max(m.0);
        let hints = WmSizeHints {
            position: Some((WmSizeHintsSpecification::UserSpecified, x, y)),
            size: Some((WmSizeHintsSpecification::ProgramSpecified, pw, ph)),
            min_size: Some((pw, ph)),
            max_size: Some((pw, ph)),
            ..WmSizeHints::new()
        };
        hints.set_normal_hints(&self.conn, w)?;
        self.conn.configure_window(w, &ConfigureWindowAux::new().x(x).y(y))?;
        self.conn.map_window(w)?;
        // Ask to be focused, so typing and hotkey recording work straight away.
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let activate =
            ClientMessageEvent::new(32, w, self.atoms._NET_ACTIVE_WINDOW, [2, CURRENT_TIME, 0, 0, 0]);
        self.conn.send_event(false, self.root, mask, activate)?;
        Ok(())
    }

    fn refresh_windows(&mut self) -> Res<Effect> {
        let clients = client_list(&self.conn, self.root, &self.atoms)?;
        // Windows can close while we look; those are simply left out.
        let info = |w: &Window| window_info(&self.conn, &self.atoms, *w).ok().flatten();
        let windows = clients.iter().filter_map(info).collect();
        Ok(self.app.set_windows(windows, |id| clients.contains(&(id.0 as Window))))
    }

    fn run(&mut self) -> Res<()> {
        self.redraw()?;
        loop {
            self.conn.flush()?;
            // Take everything that is waiting, then draw once.
            let mut dirty = false;
            let mut next = Some(self.conn.wait_for_event()?);
            while let Some(event) = next {
                match self.handle(event)? {
                    Effect::None => {}
                    Effect::Redraw => dirty = true,
                    Effect::TogglePanel => {
                        self.show_panel(!self.panel.visible)?;
                        dirty = true;
                    }
                    Effect::Quit => return self.quit(),
                }
                next = self.conn.poll_for_event()?;
            }
            if dirty {
                self.redraw()?;
            }
        }
    }

    fn quit(&mut self) -> Res<()> {
        self.app.save();
        let mut core = lock();
        core.engine.set_running(false);
        core.flush();
        Ok(())
    }

    fn surface(&self, window: Window) -> Surface {
        if window == self.bar.window { Surface::Bar } else { Surface::Panel }
    }

    fn logical(&self, x: i16, y: i16) -> (f32, f32) {
        (f32::from(x) / self.scale, f32::from(y) / self.scale)
    }

    fn handle(&mut self, event: Event) -> Res<Effect> {
        Ok(match event {
            Event::Expose(e) if e.count == 0 => {
                self.blit(self.surface(e.window))?;
                Effect::None
            }
            Event::MotionNotify(e) => {
                if let Some((dx, dy)) = self.drag {
                    self.bar_pos = (i32::from(e.root_x) - dx, i32::from(e.root_y) - dy);
                    let at = ConfigureWindowAux::new().x(self.bar_pos.0).y(self.bar_pos.1);
                    self.conn.configure_window(self.bar.window, &at)?;
                    return Ok(Effect::None);
                }
                self.app.pointer(self.surface(e.event), Some(self.logical(e.event_x, e.event_y)))
            }
            Event::LeaveNotify(e) => self.app.pointer(self.surface(e.event), None),
            Event::ButtonPress(e) => {
                let (surface, pos) = (self.surface(e.event), self.logical(e.event_x, e.event_y));
                match e.detail {
                    1 if surface == Surface::Bar && self.app.is_bar_handle(pos) => {
                        self.drag = Some((e.event_x.into(), e.event_y.into()));
                        Effect::None
                    }
                    1 => self.app.click(surface, pos),
                    4 | 5 if surface == Surface::Panel => self.app.wheel(pos, e.detail == 4),
                    _ => Effect::None,
                }
            }
            Event::ButtonRelease(e) if e.detail == 1 && self.drag.take().is_some() => {
                // Nudge back if it was dropped off-screen, then remember the spot.
                self.move_bar(Some(self.bar_pos))?;
                lock().engine.config.bar = Some(self.bar_pos);
                self.app.save();
                Effect::None
            }
            Event::KeyPress(e) => {
                let effect = match self.keymap.keys[e.detail as usize] {
                    Some(key) => self.app.key(key, true),
                    None => Effect::None,
                };
                let chord = e.state.contains(KeyButMask::CONTROL) || e.state.contains(KeyButMask::MOD1);
                match self.keymap.typed(e.detail, e.state) {
                    Some(c) if effect == Effect::None && !chord => self.app.text(c),
                    _ => effect,
                }
            }
            Event::KeyRelease(e) => match self.keymap.keys[e.detail as usize] {
                Some(key) => self.app.key(key, false),
                None => Effect::None,
            },
            Event::FocusIn(_) => {
                self.app.panel_focus(true);
                Effect::None
            }
            Event::FocusOut(_) => {
                self.app.panel_focus(false);
                Effect::None
            }
            Event::MappingNotify(_) => {
                self.keymap = Keymap::load(&self.conn)?;
                Effect::None
            }
            Event::RandrScreenChangeNotify(_) => {
                self.move_bar(Some(self.bar_pos))?;
                Effect::None
            }
            Event::ClientMessage(e) if e.type_ == self.atoms.WM_PROTOCOLS => Effect::TogglePanel,
            Event::ClientMessage(e) if e.type_ == self.atoms._RUSTKEY_EVENT => match e.data.as_data32()[0] {
                WINDOWS_CHANGED => self.refresh_windows()?,
                FOCUS_CHANGED => {
                    // Plain X11 window managers may have raised the new window over the bar.
                    let above = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
                    self.conn.configure_window(self.bar.window, &above)?;
                    Effect::None
                }
                SHOW_PANEL => {
                    self.show_panel(true)?;
                    Effect::Redraw
                }
                _ => {
                    self.app.save();
                    Effect::Redraw
                }
            },
            _ => Effect::None,
        })
    }

    fn redraw(&mut self) -> Res<()> {
        self.app.draw_bar(&mut self.bar.canvas);
        self.blit(Surface::Bar)?;
        if self.panel.visible {
            self.app.draw_panel(&mut self.panel.canvas);
            self.blit(Surface::Panel)?;
        }
        Ok(())
    }

    fn blit(&self, surface: Surface) -> Res<()> {
        let pane = match surface {
            Surface::Bar => &self.bar,
            Surface::Panel => &self.panel,
        };
        let Canvas { width, pixels, .. } = &pane.canvas;
        // One request can only carry so much, so send bands of whole rows.
        let rows = ((self.conn.maximum_request_bytes() - 64) / (width * 4)).max(1);
        for (i, band) in pixels.chunks(rows * width).enumerate() {
            let bytes: Vec<u8> = band.iter().flat_map(|p| p.to_le_bytes()).collect();
            let (w, h, y) = (*width as u16, (band.len() / width) as u16, (i * rows) as i16);
            self.conn.put_image(ImageFormat::Z_PIXMAP, pane.window, self.gc, w, h, 0, y, 0, 24, &bytes)?;
        }
        Ok(())
    }
}

/// `_NET_WM_ICON` data: width, height, then ARGB pixels.
fn icon() -> Vec<u32> {
    let rgba = include_bytes!("../../assets/icon-64.rgba");
    let pixels = rgba.as_chunks().0.iter().map(|&[r, g, b, a]| u32::from_be_bytes([a, r, g, b]));
    [64, 64].into_iter().chain(pixels).collect()
}
