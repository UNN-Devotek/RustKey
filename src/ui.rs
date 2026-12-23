//! The two windows, drawn and driven the same way on both platforms:
//! the *bar*, a slim strip that floats over the game and never takes focus, and the *panel*
//! with the window picker, the on-screen keyboard and the hotkeys.

use crate::canvas::{Canvas, Color, Rect, rect};
use crate::config::{Config, Profile};
use crate::engine::WindowId;
use crate::key::{ALL, Key, KeySet, LAYOUT_SIZE};
use crate::platform::WindowInfo;
use crate::shared::{Core, lock};

const BG: Color = 0x17181B;
const SURFACE: Color = 0x212327;
const RAISED: Color = 0x2D3036;
const HOVER: Color = 0x3A3E46;
const LINE: Color = 0x42464E;
const TEXT: Color = 0xE4E6EA;
const MUTED: Color = 0xA0A6B0;
/// Rust: copied keys and the primary action.
const RUST: Color = 0xE2703A;
const RUST_HOVER: Color = 0xEE8450;
/// Hotkey chords, so the two kinds of selection never look alike.
const CHORD: Color = 0xF0E6D8;
const CHORD_HOVER: Color = 0xFFFFFF;
const INK: Color = 0x17181B;
const GREEN: Color = 0x63C585;

const UNIT: f32 = 30.0;
const PAD: f32 = 16.0;
const LIST_W: f32 = 300.0;
const RIGHT_X: f32 = PAD + LIST_W + PAD;
const RIGHT_W: f32 = LAYOUT_SIZE.0 * UNIT;
const KEYS_Y: f32 = 106.0;
const LIST: Rect = rect(PAD, 104.0, LIST_W, 222.0);
const ROW_H: f32 = 37.0;

pub const PANEL_SIZE: (f32, f32) = (RIGHT_X + RIGHT_W + PAD, 340.0);
pub const BAR_SIZE: (f32, f32) = (380.0, 30.0);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Surface {
    Panel,
    Bar,
}

/// What the on-screen keyboard is editing.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Keys,
    Start,
    Stop,
    Profile,
}

/// Everything that can be clicked.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Id {
    ToggleRun,
    TogglePanel,
    Quit,
    ProfileMenu,
    ProfileItem(usize),
    CloseMenu,
    NewProfile,
    DeleteProfile,
    Confirm,
    Cancel,
    NameField,
    FilterField,
    Tab(Mode),
    Clear,
    Key(Key),
    Window(WindowId),
}

#[derive(PartialEq)]
enum Prompt {
    None,
    NewProfile(String),
    DeleteProfile,
}

/// What the platform layer has to do after an input event.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Effect {
    None,
    Redraw,
    TogglePanel,
    Quit,
}

#[derive(Default)]
struct Hits {
    areas: Vec<(Rect, Id)>,
    hot: Option<Id>,
}

impl Hits {
    /// Later areas are drawn on top, so they win.
    fn at(&self, pos: (f32, f32)) -> Option<Id> {
        self.areas.iter().rev().find(|(r, _)| r.contains(pos)).map(|(_, id)| *id)
    }
}

pub struct App {
    windows: Vec<WindowInfo>,
    filter: String,
    scroll: usize,
    mode: Mode,
    menu_open: bool,
    prompt: Prompt,
    /// Keyboard focus inside the panel.
    focus: Option<Id>,
    /// Keys held while the panel has focus. Doubles as the chord being recorded.
    held: KeySet,
    notice: Option<String>,
    saved: Config,
    panel: Hits,
    bar: Hits,
}

/// The parts of the engine a frame needs, copied out so drawing never holds up key handling.
struct View {
    running: bool,
    targets: Vec<WindowId>,
    config: Config,
    problem: Option<String>,
}

impl View {
    fn take() -> View {
        let core = lock();
        View {
            running: core.engine.running(),
            targets: core.engine.targets().to_vec(),
            config: core.engine.config.clone(),
            problem: core.sender.problem(),
        }
    }
    fn profile(&self) -> &Profile {
        &self.config.profiles[self.config.active]
    }
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl App {
    pub fn new(config: Config, notice: Option<String>) -> App {
        App {
            windows: Vec::new(),
            filter: String::new(),
            scroll: 0,
            mode: Mode::Keys,
            menu_open: false,
            prompt: Prompt::None,
            focus: None,
            held: KeySet::default(),
            notice,
            saved: config,
            panel: Hits::default(),
            bar: Hits::default(),
        }
    }

    // ---- input -------------------------------------------------------------------------

    fn hits(&mut self, surface: Surface) -> &mut Hits {
        match surface {
            Surface::Panel => &mut self.panel,
            Surface::Bar => &mut self.bar,
        }
    }

    /// `pos` is in logical pixels, or `None` when the pointer left the window.
    pub fn pointer(&mut self, surface: Surface, pos: Option<(f32, f32)>) -> Effect {
        let hits = self.hits(surface);
        let hot = pos.and_then(|p| hits.at(p));
        if hot == hits.hot {
            return Effect::None;
        }
        hits.hot = hot;
        Effect::Redraw
    }

    /// True if the bar should be dragged rather than clicked at this point.
    pub fn is_bar_handle(&self, pos: (f32, f32)) -> bool {
        self.bar.at(pos).is_none()
    }

    pub fn click(&mut self, surface: Surface, pos: (f32, f32)) -> Effect {
        self.focus = None;
        match self.hits(surface).at(pos) {
            Some(id) => self.activate(id),
            None => Effect::Redraw,
        }
    }

    pub fn wheel(&mut self, pos: (f32, f32), up: bool) -> Effect {
        if !LIST.contains(pos) {
            return Effect::None;
        }
        self.scroll = if up { self.scroll.saturating_sub(1) } else { self.scroll + 1 };
        Effect::Redraw // drawing clamps the offset
    }

    pub fn text(&mut self, c: char) -> Effect {
        if c.is_control() {
            return Effect::None;
        }
        match (self.focus, &mut self.prompt) {
            (Some(Id::NameField), Prompt::NewProfile(name)) if name.chars().count() < 40 => name.push(c),
            (Some(Id::FilterField), _) => {
                self.filter.push(c);
                self.scroll = 0;
            }
            _ => return Effect::None,
        }
        Effect::Redraw
    }

    /// A key pressed or released while the panel has focus.
    pub fn key(&mut self, key: Key, down: bool) -> Effect {
        if !down {
            self.held.remove(key);
            return Effect::None;
        }
        self.held.insert(key);
        let typing = matches!(self.focus, Some(Id::NameField | Id::FilterField));
        match key {
            Key::Tab => self.move_focus(),
            Key::Escape if self.menu_open => self.menu_open = false,
            Key::Escape if self.prompt != Prompt::None => return self.activate(Id::Cancel),
            Key::Escape if self.focus.is_some() => self.focus = None,
            Key::Backspace if typing => match (&mut self.prompt, self.focus) {
                (Prompt::NewProfile(name), Some(Id::NameField)) => drop(name.pop()),
                _ => drop(self.filter.pop()),
            },
            Key::Enter | Key::NumEnter if self.focus == Some(Id::NameField) => {
                return self.activate(Id::Confirm);
            }
            Key::Enter | Key::NumEnter | Key::Space if self.focus.is_some() && !typing => {
                return self.activate(self.focus.expect("checked"));
            }
            _ if self.mode != Mode::Keys && !typing => {
                *self.edited(&mut lock()) = self.held;
                self.save();
            }
            _ => return Effect::None,
        }
        Effect::Redraw
    }

    fn move_focus(&mut self) {
        let shift = self.held.shift();
        let ids: Vec<Id> = self.panel.areas.iter().map(|(_, id)| *id).collect();
        let here = self.focus.and_then(|f| ids.iter().position(|id| *id == f));
        let next = match (here, shift) {
            (None, false) => 0,
            (None, true) => ids.len().saturating_sub(1),
            (Some(i), false) => (i + 1) % ids.len(),
            (Some(i), true) => (i + ids.len() - 1) % ids.len(),
        };
        self.focus = ids.get(next).copied();
    }

    /// The panel gained or lost the window focus.
    pub fn panel_focus(&mut self, focused: bool) {
        self.held = KeySet::default();
        lock().engine.hotkeys_paused = focused && self.mode != Mode::Keys;
    }

    fn activate(&mut self, id: Id) -> Effect {
        self.notice = None;
        match id {
            Id::TogglePanel => return Effect::TogglePanel,
            Id::Quit => return Effect::Quit,
            Id::ToggleRun => {
                let mut core = lock();
                let run = !core.engine.running();
                core.engine.set_running(run);
                core.flush();
            }
            Id::ProfileMenu => self.menu_open = !self.menu_open,
            Id::CloseMenu => self.menu_open = false,
            Id::ProfileItem(i) => {
                self.menu_open = false;
                let mut core = lock();
                core.engine.set_profile(i);
                core.flush();
            }
            Id::NewProfile => {
                self.prompt = Prompt::NewProfile(String::new());
                self.focus = Some(Id::NameField);
            }
            Id::DeleteProfile => self.prompt = Prompt::DeleteProfile,
            Id::Cancel => {
                self.prompt = Prompt::None;
                self.focus = None;
            }
            Id::Confirm => self.confirm(),
            Id::NameField | Id::FilterField => self.focus = Some(id),
            Id::Tab(mode) => {
                self.mode = mode;
                self.panel_focus(true);
            }
            Id::Clear => *self.edited(&mut lock()) = KeySet::default(),
            Id::Key(key) => self.edited(&mut lock()).toggle(key),
            Id::Window(id) => self.toggle_window(id),
        }
        self.save();
        Effect::Redraw
    }

    fn confirm(&mut self) {
        let mut core = lock();
        match std::mem::replace(&mut self.prompt, Prompt::None) {
            Prompt::NewProfile(name) => {
                let name = name.trim().to_owned();
                let taken = core.engine.config.profiles.iter().any(|p| p.name == name);
                if name.is_empty() || taken {
                    let why = if taken { "That name is already used." } else { "Type a name first." };
                    self.notice = Some(why.into());
                    self.prompt = Prompt::NewProfile(name);
                    return;
                }
                let profile = Profile { name, keys: KeySet::default(), hotkey: KeySet::default() };
                core.engine.config.profiles.push(profile);
                let last = core.engine.config.profiles.len() - 1;
                core.engine.set_profile(last);
            }
            Prompt::DeleteProfile if core.engine.config.profiles.len() > 1 => {
                let old = core.engine.config.active;
                // Switch away first so held keys are released, then fix up the index.
                core.engine.set_profile(if old == 0 { 1 } else { 0 });
                core.engine.config.profiles.remove(old);
                core.engine.config.active = 0;
            }
            _ => {}
        }
        core.flush();
        self.focus = None;
    }

    fn toggle_window(&mut self, id: WindowId) {
        let Some(window) = self.windows.iter().find(|w| w.id == id) else { return };
        let mut core = lock();
        let adding = !core.engine.targets().contains(&id);
        if adding {
            core.sender.add(window);
        }
        core.engine.toggle_target(id);
        core.flush();
        if !adding {
            core.sender.remove(id);
        }
    }

    /// The key set the on-screen keyboard currently edits.
    fn edited<'a>(&self, core: &'a mut Core) -> &'a mut KeySet {
        let config = &mut core.engine.config;
        match self.mode {
            Mode::Keys => &mut config.profiles[config.active].keys,
            Mode::Start => &mut config.start,
            Mode::Stop => &mut config.stop,
            Mode::Profile => &mut config.profiles[config.active].hotkey,
        }
    }

    /// Write the settings if anything changed, including through a hotkey.
    pub fn save(&mut self) {
        let config = lock().engine.config.clone();
        if config != self.saved {
            if let Err(e) = config.save() {
                self.notice = Some(format!("Could not save settings: {e}"));
            }
            self.saved = config;
        }
    }

    /// Replace the list of running windows and forget targets that have closed. `alive` tells a
    /// closed window from one that is merely unlisted, such as on another virtual desktop.
    pub fn set_windows(&mut self, mut windows: Vec<WindowInfo>, alive: impl Fn(WindowId) -> bool) -> Effect {
        let mut core = lock();
        for id in core.engine.drop_targets(&alive) {
            core.sender.remove(id);
        }
        for old in &self.windows {
            if core.engine.targets().contains(&old.id) && !windows.iter().any(|w| w.id == old.id) {
                windows.push(old.clone());
            }
        }
        // A stable order: the system lists windows by stacking, which changes constantly.
        windows.sort_by_cached_key(|w| (w.process.to_lowercase(), w.title.to_lowercase(), w.pid));
        if windows == self.windows {
            return Effect::None;
        }
        self.windows = windows;
        Effect::Redraw
    }

    // ---- drawing -----------------------------------------------------------------------

    pub fn draw_bar(&mut self, c: &mut Canvas) {
        let view = View::take();
        let hot = self.bar.hot;
        let mut areas = Vec::new();
        let (w, h) = BAR_SIZE;
        c.clear(BG);
        c.outline(rect(0.0, 0.0, w, h), 0.0, 1.0, if view.running { RUST } else { LINE });

        // Grip, so it is clear the bar can be dragged.
        for (x, y) in [(9.0, 10.0), (13.0, 10.0), (9.0, 14.0), (13.0, 14.0), (9.0, 18.0), (13.0, 18.0)] {
            c.fill(rect(x, y, 2.0, 2.0), 0.0, MUTED);
        }
        let state = if view.running { "Copying" } else { "Stopped" };
        c.fill(rect(24.0, 11.0, 8.0, 8.0), 4.0, if view.running { GREEN } else { MUTED });
        c.text(rect(38.0, 0.0, 60.0, h), state, 13.0, TEXT);
        let summary = format!("{}  ·  {}", view.profile().name, plural(view.targets.len(), "window"));
        c.text(rect(98.0, 0.0, 146.0, h), &summary, 12.0, MUTED);

        let run = rect(w - 130.0, 4.0, 58.0, h - 8.0);
        button(
            c,
            run,
            if view.running { "Stop" } else { "Start" },
            Style::primary(!view.running),
            hot == Some(Id::ToggleRun),
        );
        areas.push((run, Id::ToggleRun));
        let open = rect(w - 66.0, 4.0, 62.0, h - 8.0);
        button(c, open, "Setup", Style::Plain, hot == Some(Id::TogglePanel));
        areas.push((open, Id::TogglePanel));
        self.bar.areas = areas;
    }

    pub fn draw_panel(&mut self, c: &mut Canvas) {
        let view = View::take();
        let mut f = Frame { c, areas: Vec::new(), hot: self.panel.hot, focus: self.focus };
        f.c.clear(BG);
        self.draw_run_button(&mut f, &view);
        self.draw_windows(&mut f, &view);
        self.draw_profile_row(&mut f, &view);
        self.draw_tabs(&mut f, &view);
        self.draw_keyboard(&mut f, &view);
        let (hint, color) = self.hint(&view);
        f.c.text(rect(RIGHT_X, 304.0, RIGHT_W, 22.0), &hint, 13.0, color);
        if self.menu_open {
            self.draw_menu(&mut f, &view);
        }
        self.panel.areas = f.areas;
    }

    fn draw_run_button(&self, f: &mut Frame, view: &View) {
        let r = rect(PAD, PAD, LIST_W, 36.0);
        let (label, hotkey) = if view.running {
            ("Stop copying", view.config.stop)
        } else {
            ("Start copying", view.config.start)
        };
        let style = Style::primary(!view.running);
        f.button(r, "", style, Id::ToggleRun);
        let ink = style.ink();
        f.c.text(rect(r.x + 14.0, r.y, 130.0, r.h), label, 14.0, ink);
        if !hotkey.is_empty() {
            let text = hotkey.describe();
            let w = f.c.measure(&text, 12.0).min(150.0);
            f.c.text(rect(r.x + r.w - 14.0 - w, r.y, w, r.h), &text, 12.0, ink);
        }
    }

    fn draw_windows(&mut self, f: &mut Frame, view: &View) {
        let field = rect(PAD, 64.0, LIST_W, 30.0);
        f.field(field, &self.filter, "Filter running windows", Id::FilterField);

        f.c.fill(LIST, 6.0, SURFACE);
        let needle = self.filter.to_lowercase();
        let ticked = |w: &WindowInfo| view.targets.contains(&w.id);
        // Ticked windows show whatever the filter says. Rows never move when ticked, so quick
        // clicks down the list land where they were aimed.
        let shown = |w: &&WindowInfo| {
            ticked(w) || format!("{} {}", w.title, w.process).to_lowercase().contains(&needle)
        };
        let rows: Vec<&WindowInfo> = self.windows.iter().filter(shown).collect();
        let visible = (LIST.h / ROW_H) as usize;
        self.scroll = self.scroll.min(rows.len().saturating_sub(visible));
        if rows.is_empty() {
            let text =
                if self.windows.is_empty() { "No windows found" } else { "Nothing matches the filter" };
            f.c.text_centered(LIST, text, 13.0, MUTED);
        }
        let scrolls = rows.len() > visible;
        for (i, window) in rows.iter().skip(self.scroll).take(visible).enumerate() {
            let r = rect(LIST.x, LIST.y + i as f32 * ROW_H, LIST.w - if scrolls { 10.0 } else { 0.0 }, ROW_H);
            let id = Id::Window(window.id);
            if f.hot == Some(id) {
                f.c.fill(r, 6.0, RAISED);
            }
            let tick = rect(r.x + 10.0, r.y + 10.0, 17.0, 17.0);
            if ticked(window) {
                f.c.fill(tick, 4.0, RUST);
                f.c.text_centered(tick, "✓", 13.0, INK);
            } else {
                f.c.outline(tick, 4.0, 1.5, MUTED);
            }
            let text = rect(r.x + 38.0, r.y + 4.0, r.w - 46.0, 16.0);
            f.c.text(text, &window.title, 13.0, TEXT);
            let detail = format!("{}  ·  {}", window.process, window.pid);
            f.c.text(rect(text.x, r.y + 19.0, text.w, 14.0), &detail, 11.0, MUTED);
            f.area(r, id, 6.0);
        }
        if scrolls {
            let track = LIST.h - 8.0;
            let thumb = track * visible as f32 / rows.len() as f32;
            let y = track * self.scroll as f32 / rows.len() as f32;
            f.c.fill(rect(LIST.x + LIST.w - 7.0, LIST.y + 4.0 + y, 4.0, thumb), 2.0, LINE);
        }
    }

    fn draw_profile_row(&self, f: &mut Frame, view: &View) {
        let y = PAD;
        let h = 36.0;
        let right = RIGHT_X + RIGHT_W;
        match &self.prompt {
            Prompt::None => {
                f.c.text(rect(RIGHT_X, y, 50.0, h), "Profile", 13.0, MUTED);
                let menu = rect(RIGHT_X + 56.0, y, 230.0, h);
                f.button(menu, "", Style::Plain, Id::ProfileMenu);
                f.c.text(rect(menu.x + 12.0, y, menu.w - 40.0, h), &view.profile().name, 14.0, TEXT);
                f.c.text(rect(menu.x + menu.w - 24.0, y, 14.0, h), "⌄", 14.0, MUTED);
                f.button(rect(RIGHT_X + 294.0, y, 60.0, h), "New", Style::Plain, Id::NewProfile);
                if view.config.profiles.len() > 1 {
                    f.button(rect(RIGHT_X + 362.0, y, 70.0, h), "Delete", Style::Plain, Id::DeleteProfile);
                }
                f.button(rect(right - 60.0, y, 60.0, h), "Quit", Style::Plain, Id::Quit);
            }
            Prompt::NewProfile(name) => {
                f.field(rect(RIGHT_X, y, 286.0, h), name, "Name for the new profile", Id::NameField);
                f.button(rect(RIGHT_X + 294.0, y, 120.0, h), "Create profile", Style::Primary, Id::Confirm);
                f.button(rect(RIGHT_X + 422.0, y, 70.0, h), "Cancel", Style::Plain, Id::Cancel);
            }
            Prompt::DeleteProfile => {
                let ask = format!("Delete “{}”? This cannot be undone.", view.profile().name);
                f.c.text(rect(RIGHT_X, y, 400.0, h), &ask, 14.0, TEXT);
                f.button(rect(right - 210.0, y, 124.0, h), "Delete profile", Style::Primary, Id::Confirm);
                f.button(rect(right - 78.0, y, 78.0, h), "Cancel", Style::Plain, Id::Cancel);
            }
        }
    }

    fn draw_tabs(&self, f: &mut Frame, view: &View) {
        let tabs = [
            (Mode::Keys, format!("Copied keys: {}", view.profile().keys.len())),
            (Mode::Start, format!("Start: {}", view.config.start.describe())),
            (Mode::Stop, format!("Stop: {}", view.config.stop.describe())),
            (Mode::Profile, format!("Profile: {}", view.profile().hotkey.describe())),
        ];
        let y = 64.0;
        let mut x = RIGHT_X;
        for (mode, label) in tabs {
            let w = (f.c.measure(&label, 13.0) + 24.0).min(190.0);
            let r = rect(x, y, w, 30.0);
            let id = Id::Tab(mode);
            let selected = self.mode == mode;
            if selected || f.hot == Some(id) {
                f.c.fill(r, 6.0, if selected { RAISED } else { SURFACE });
            }
            f.c.text(rect(x + 12.0, y, w - 24.0, 30.0), &label, 13.0, if selected { TEXT } else { MUTED });
            if selected {
                let color = if mode == Mode::Keys { RUST } else { CHORD };
                f.c.fill(rect(x + 12.0, y + 26.0, w - 24.0, 2.0), 1.0, color);
            }
            f.area(r, id, 6.0);
            x += w + 4.0;
        }
        f.button(rect(RIGHT_X + RIGHT_W - 60.0, y, 60.0, 30.0), "Clear", Style::Plain, Id::Clear);
    }

    fn draw_keyboard(&self, f: &mut Frame, view: &View) {
        let (set, on, on_hot) = match self.mode {
            Mode::Keys => (view.profile().keys, RUST, RUST_HOVER),
            Mode::Start => (view.config.start, CHORD, CHORD_HOVER),
            Mode::Stop => (view.config.stop, CHORD, CHORD_HOVER),
            Mode::Profile => (view.profile().hotkey, CHORD, CHORD_HOVER),
        };
        for &key in ALL {
            let def = key.def();
            let (x, y, w, h) = def.rect;
            let r = rect(RIGHT_X + x * UNIT, KEYS_Y + y * UNIT, w * UNIT, h * UNIT).inset(1.5);
            let id = Id::Key(key);
            let selected = set.contains(key);
            let color = match (selected, f.hot == Some(id)) {
                (true, false) => on,
                (true, true) => on_hot,
                (false, false) => RAISED,
                (false, true) => HOVER,
            };
            f.c.fill(r, 5.0, color);
            let size = if def.label.chars().count() > 2 { 10.5 } else { 13.0 };
            f.c.text_centered(r, def.label, size, if selected { INK } else { TEXT });
            f.area(r, id, 5.0);
        }
    }

    fn draw_menu(&self, f: &mut Frame, view: &View) {
        // Swallows clicks outside the menu.
        f.areas.push((rect(0.0, 0.0, PANEL_SIZE.0, PANEL_SIZE.1), Id::CloseMenu));
        let shown = view.config.profiles.len().min(8);
        let menu = rect(RIGHT_X + 56.0, 56.0, 230.0, shown as f32 * 32.0 + 8.0);
        f.c.fill(menu, 6.0, SURFACE);
        f.c.outline(menu, 6.0, 1.0, LINE);
        // Keep the active profile in view when there are more than fit.
        let first = view.config.active.saturating_sub(shown - 1);
        for (row, (i, p)) in view.config.profiles.iter().enumerate().skip(first).take(shown).enumerate() {
            let r = rect(menu.x + 4.0, menu.y + 4.0 + row as f32 * 32.0, menu.w - 8.0, 32.0);
            let id = Id::ProfileItem(i);
            if f.hot == Some(id) {
                f.c.fill(r, 4.0, HOVER);
            }
            let color = if i == view.config.active { RUST } else { TEXT };
            f.c.text(rect(r.x + 8.0, r.y, 110.0, r.h), &p.name, 13.0, color);
            if !p.hotkey.is_empty() {
                f.c.text(rect(r.x + 122.0, r.y, r.w - 128.0, r.h), &p.hotkey.describe(), 11.0, MUTED);
            }
            f.area(r, id, 4.0);
        }
    }

    /// One line saying what to do next, or what went wrong.
    fn hint(&self, view: &View) -> (String, Color) {
        if let Some(text) = self.notice.as_ref().or(view.problem.as_ref()) {
            return (text.clone(), RUST_HOVER);
        }
        if self.mode != Mode::Keys {
            let what = match self.mode {
                Mode::Start => "start copying",
                Mode::Stop => "stop copying",
                _ => "switch to this profile",
            };
            if let Some(other) = self.conflict(view) {
                return (format!("These keys also {other}. Pick a different combination."), RUST_HOVER);
            }
            return (format!("Press the keys that should {what}, or click them above."), MUTED);
        }
        let text = match (view.targets.len(), view.running) {
            (0, _) => "Tick the windows that should share your key presses.".to_owned(),
            (1, _) => "Tick at least one more window. Keys pressed in one ticked window go to the others."
                .to_owned(),
            (_, false) if view.config.start.is_empty() => "Ready. Press Start copying.".to_owned(),
            (_, false) => format!("Ready. Press Start copying or {}.", view.config.start.describe()),
            (n, true) => format!(
                "Copying {} between {}. Click a key to turn it on or off.",
                plural(view.profile().keys.len(), "key"),
                plural(n, "window")
            ),
        };
        (text, MUTED)
    }

    /// Start and stop may share a chord (it becomes a toggle); anything else would shadow.
    fn conflict(&self, view: &View) -> Option<String> {
        let c = &view.config;
        let profile_using = |set: KeySet, skip: Option<usize>| {
            let hit = c.profiles.iter().enumerate().find(|(i, p)| Some(*i) != skip && p.hotkey == set)?;
            (!set.is_empty()).then(|| format!("switch to “{}”", hit.1.name))
        };
        match self.mode {
            Mode::Keys => None,
            Mode::Start => profile_using(c.start, None),
            Mode::Stop => profile_using(c.stop, None),
            Mode::Profile => {
                let set = view.profile().hotkey;
                match set {
                    _ if set.is_empty() => None,
                    _ if set == c.start => Some("start copying".into()),
                    _ if set == c.stop => Some("stop copying".into()),
                    _ => profile_using(set, Some(c.active)),
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Style {
    Plain,
    Primary,
}

impl Style {
    fn primary(yes: bool) -> Style {
        if yes { Style::Primary } else { Style::Plain }
    }
    fn ink(self) -> Color {
        match self {
            Style::Plain => TEXT,
            Style::Primary => INK,
        }
    }
}

fn button(c: &mut Canvas, r: Rect, label: &str, style: Style, hot: bool) {
    let color = match (style, hot) {
        (Style::Plain, false) => RAISED,
        (Style::Plain, true) => HOVER,
        (Style::Primary, false) => RUST,
        (Style::Primary, true) => RUST_HOVER,
    };
    c.fill(r, 6.0, color);
    c.text_centered(r, label, 13.0, style.ink());
}

/// A panel being drawn: pixels plus the clickable areas collected along the way.
struct Frame<'a> {
    c: &'a mut Canvas,
    areas: Vec<(Rect, Id)>,
    hot: Option<Id>,
    focus: Option<Id>,
}

impl Frame<'_> {
    fn area(&mut self, r: Rect, id: Id, radius: f32) {
        if self.focus == Some(id) {
            self.c.outline(r, radius, 2.0, CHORD_HOVER);
        }
        self.areas.push((r, id));
    }

    fn button(&mut self, r: Rect, label: &str, style: Style, id: Id) {
        button(self.c, r, label, style, self.hot == Some(id));
        self.area(r, id, 6.0);
    }

    fn field(&mut self, r: Rect, value: &str, placeholder: &str, id: Id) {
        let focused = self.focus == Some(id);
        self.c.fill(r, 6.0, SURFACE);
        self.c.outline(r, 6.0, 1.0, if self.hot == Some(id) { MUTED } else { LINE });
        let text = rect(r.x + 12.0, r.y, r.w - 24.0, r.h);
        if value.is_empty() {
            self.c.text(text, placeholder, 13.0, MUTED);
        } else {
            self.c.text(text, value, 13.0, TEXT);
        }
        if focused {
            let x = text.x + self.c.measure(value, 13.0).min(text.w) + 1.0;
            self.c.fill(rect(x, r.y + 8.0, 1.5, r.h - 16.0), 0.0, TEXT);
        }
        self.area(r, id, 6.0);
    }
}
