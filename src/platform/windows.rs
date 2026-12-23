//! Win32 backend: a low-level keyboard hook on its own thread, and `PostMessage` delivery.

use super::WindowInfo;
use crate::canvas::{Canvas, physical};
use crate::config::Config;
use crate::engine::{Delivery, WindowId};
use crate::key::{ALL, Key};
use crate::shared::{self, lock};
use crate::ui::{App, BAR_SIZE, Effect, PANEL_SIZE, Surface};
use crate::winmsg;
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut, without_provenance};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::{BOOL, w};

const CLASS: *const u16 = w!("RustKeyWindow");
const PANEL_TITLE: *const u16 = w!("RustKey");
const BAR_TITLE: *const u16 = w!("RustKey bar");
const PANEL_STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

// Private messages to the panel window.
const STATE_CHANGED: u32 = WM_APP;
const FOCUS_CHANGED: u32 = WM_APP + 1;
const SHOW_PANEL: u32 = WM_APP + 2;

pub fn show_error(message: &str) {
    let text: Vec<u16> = message.encode_utf16().chain([0]).collect();
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), PANEL_TITLE, MB_OK | MB_ICONERROR) };
}

fn hwnd(id: WindowId) -> HWND {
    id.0 as HWND
}

// ---- delivery --------------------------------------------------------------------------

pub struct Sender {
    problem: Option<String>,
}

impl Sender {
    pub fn problem(&self) -> Option<String> {
        self.problem.clone()
    }

    pub fn add(&mut self, window: &WindowInfo) {
        self.problem = None;
        // Windows refuses messages from a normal program to an elevated one. Find out now.
        let ok = unsafe { PostMessageW(hwnd(window.id), WM_NULL, 0, 0) };
        if ok == 0 && unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
            let who = &window.process;
            self.problem =
                Some(format!("{who} runs as administrator. Start RustKey as administrator to reach it."));
        }
    }

    pub fn remove(&mut self, _: WindowId) {}

    pub fn deliver(&mut self, deliveries: &[Delivery]) {
        for d in deliveries {
            let m = winmsg::encode(d, scancode(d.key));
            unsafe { PostMessageW(hwnd(d.target), m.msg, m.wparam as WPARAM, m.lparam as i32 as LPARAM) };
        }
    }
}

/// The key's scancode in the current layout, which games often read instead of the key code.
fn scancode(key: Key) -> u16 {
    let def = key.def();
    // Only letters and symbols move between layouts.
    let movable = matches!(def.vk, 0x30..=0x5A | 0xBA..=0xDE);
    match unsafe { MapVirtualKeyW(def.vk.into(), MAPVK_VK_TO_VSC) } {
        scan if movable && scan != 0 => scan as u16,
        _ => def.scan,
    }
}

// ---- input thread ----------------------------------------------------------------------

/// The panel window, for the hook callbacks, which cannot carry any state of their own.
static PANEL: AtomicUsize = AtomicUsize::new(0);

fn notify(message: u32) {
    unsafe { PostMessageW(PANEL.load(Ordering::Relaxed) as HWND, message, 0, 0) };
}

/// Windows delays every key press on the system until this returns, so it does nothing slow:
/// the lock is only ever held for moments and `PostMessage` does not wait for the receiver.
unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let extended = event.flags & LLKHF_EXTENDED != 0;
        // AltGr is preceded by a made-up Ctrl press with an impossible scancode.
        let made_up = event.scanCode & 0x200 != 0;
        let key = Key::from_windows(event.vkCode as u16, event.scanCode as u16, extended);
        if let Some(key) = key.filter(|_| !made_up) {
            let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let foreground = WindowId(unsafe { GetForegroundWindow() } as usize);
            let mut core = lock();
            let changed = core.engine.key_event(key, down, foreground);
            core.flush();
            drop(core);
            if changed {
                notify(STATE_CHANGED);
            }
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    // The hook is blind while the lock screen or an elevated window has focus.
    let down = |k: &Key| *k != Key::NumEnter && unsafe { GetAsyncKeyState(k.def().vk.into()) } < 0;
    let held = ALL.iter().copied().filter(down).collect();
    let mut core = lock();
    core.engine.resync(held);
    core.flush();
    drop(core);
    notify(FOCUS_CHANGED);
}

fn watch_input() -> Result<(), String> {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        if SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), GetModuleHandleW(null()), 0).is_null() {
            return Err(format!("Windows refused the keyboard hook (error {})", GetLastError()));
        }
        let (event, flags) = (EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT);
        SetWinEventHook(event, event, null_mut(), Some(on_foreground), 0, 0, flags);
        let mut msg = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

// ---- window list -----------------------------------------------------------------------

fn list_windows() -> Vec<WindowInfo> {
    unsafe extern "system" fn visit(window: HWND, list: LPARAM) -> BOOL {
        let list = unsafe { &mut *(list as *mut Vec<WindowInfo>) };
        list.extend(window_info(window));
        TRUE
    }
    let mut list: Vec<WindowInfo> = Vec::new();
    unsafe { EnumWindows(Some(visit), &raw mut list as LPARAM) };
    list
}

/// Details of a window the user would recognise from the taskbar, or `None` for the rest.
fn window_info(window: HWND) -> Option<WindowInfo> {
    unsafe {
        let tool = GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0;
        if IsWindowVisible(window) == 0 || tool || !GetWindow(window, GW_OWNER).is_null() {
            return None;
        }
        // Suspended store apps count as visible but are "cloaked".
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if cloaked != 0 || pid == GetCurrentProcessId() {
            return None;
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(window, buf.as_mut_ptr(), buf.len() as i32);
        let title = String::from_utf16_lossy(&buf[..len as usize]);
        if title.is_empty() {
            return None;
        }
        let process = process_name(pid).unwrap_or_else(|| "unknown program".to_owned());
        Some(WindowInfo { id: WindowId(window as usize), title, process, pid })
    }
}

fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        (ok != 0).then(|| path.rsplit('\\').next().unwrap_or(&path).to_owned())
    }
}

// ---- windows ---------------------------------------------------------------------------

/// One of our own windows.
struct Pane {
    window: HWND,
    canvas: Canvas,
    scale: f32,
}

struct Ui {
    app: App,
    bar: Pane,
    panel: Pane,
    /// Pointer offset inside the bar while it is being dragged.
    drag: Option<POINT>,
}

thread_local! {
    /// Window procedures are re-entered by calls like `SetWindowPos`, so nothing that sends
    /// messages may run while this is borrowed. `with` returns `None` rather than panic.
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    UI.with(|ui| ui.try_borrow_mut().ok()?.as_mut().map(f))
}

impl Ui {
    fn surface(&self, window: HWND) -> Surface {
        if window == self.bar.window { Surface::Bar } else { Surface::Panel }
    }

    fn pane(&mut self, surface: Surface) -> &mut Pane {
        match surface {
            Surface::Bar => &mut self.bar,
            Surface::Panel => &mut self.panel,
        }
    }

    /// A pointer position from a mouse message, in logical pixels.
    fn logical(&mut self, surface: Surface, p: POINT) -> (f32, f32) {
        let scale = self.pane(surface).scale;
        (p.x as f32 / scale, p.y as f32 / scale)
    }

    fn invalidate(&self) {
        for window in [self.bar.window, self.panel.window] {
            unsafe { InvalidateRect(window, null(), FALSE) };
        }
    }
}

pub fn run() -> Result<(), String> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Two copies would send every key twice, so a second launch just opens the first one's
        // panel. The handle is kept until the process ends.
        CreateMutexW(null(), FALSE, w!("Local\\RustKey.Instance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let first = FindWindowW(CLASS, PANEL_TITLE);
            AllowSetForegroundWindow(ASFW_ANY);
            PostMessageW(first, SHOW_PANEL, 0, 0);
            return Ok(());
        }

        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            hIcon: LoadIconW(instance, without_provenance(1)),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: CLASS,
            ..zeroed()
        };
        if RegisterClassW(&class) == 0 {
            return Err(format!("could not register a window class (error {})", GetLastError()));
        }
        // The bar never takes focus, so clicking it leaves the game in the foreground.
        let floating = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let create = |ex, title, style| {
            CreateWindowExW(ex, CLASS, title, style, 0, 0, 0, 0, null_mut(), null_mut(), instance, null())
        };
        let bar = create(floating, BAR_TITLE, WS_POPUP);
        let panel = create(WS_EX_TOPMOST, PANEL_TITLE, PANEL_STYLE);
        if bar.is_null() || panel.is_null() {
            return Err(format!("could not create a window (error {})", GetLastError()));
        }
        let dark = 1i32;
        let dark_attribute = DWMWA_USE_IMMERSIVE_DARK_MODE as u32;
        DwmSetWindowAttribute(panel, dark_attribute, (&raw const dark).cast(), size_of::<i32>() as u32);

        let (config, notice) = Config::load();
        let saved = config.bar;
        let app = App::new(config.clone(), notice);
        shared::init(config, Sender { problem: None });
        PANEL.store(panel as usize, Ordering::Relaxed);
        let pane = |window, size| Pane { window, canvas: Canvas::new(size, 1.0), scale: 1.0 };
        let ui = Ui { app, bar: pane(bar, BAR_SIZE), panel: pane(panel, PANEL_SIZE), drag: None };
        UI.with(|slot| *slot.borrow_mut() = Some(ui));

        place_bar(saved.map(|(x, y)| POINT { x, y }));
        ShowWindow(bar, SW_SHOWNOACTIVATE);
        refresh_windows();
        show_panel(true);
        // Closed games are noticed by polling: Windows has no cheap event for it.
        SetTimer(panel, 1, 2000, None);

        thread::spawn(|| {
            if let Err(message) = watch_input() {
                show_error(&message);
                std::process::exit(1);
            }
        });

        let mut msg = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            // Keys the panel acts on must not also turn into typed characters.
            if msg.hwnd == panel && on_panel_key(&msg) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let mut core = lock();
        core.engine.set_running(false);
        core.flush();
    }
    Ok(())
}

/// Returns true if the panel used the key.
fn on_panel_key(msg: &MSG) -> bool {
    let down = match msg.message {
        WM_KEYDOWN | WM_SYSKEYDOWN => true,
        WM_KEYUP | WM_SYSKEYUP => false,
        _ => return false,
    };
    let (scan, extended) = ((msg.lParam >> 16 & 0xFF) as u16, msg.lParam >> 24 & 1 != 0);
    let Some(key) = Key::from_windows(msg.wParam as u16, scan, extended) else { return false };
    let effect = with(|ui| ui.app.key(key, down)).unwrap_or(Effect::None);
    apply(effect);
    effect != Effect::None
}

/// Carry out what the UI asked for. Must not be called while `UI` is borrowed.
fn apply(effect: Effect) {
    match effect {
        Effect::None => {}
        Effect::Redraw => {
            with(|ui| ui.invalidate());
        }
        Effect::TogglePanel => {
            let panel = PANEL.load(Ordering::Relaxed) as HWND;
            show_panel(unsafe { IsWindowVisible(panel) == 0 || IsIconic(panel) != 0 });
        }
        Effect::Quit => {
            with(|ui| ui.app.save());
            unsafe { PostQuitMessage(0) };
        }
    }
}

fn refresh_windows() {
    let windows = list_windows();
    let alive = |id| unsafe { IsWindow(hwnd(id)) != 0 };
    apply(with(|ui| ui.app.set_windows(windows, alive)).unwrap_or(Effect::None));
}

fn work_area(monitor: HMONITOR) -> RECT {
    unsafe {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..zeroed() };
        GetMonitorInfoW(monitor, &mut info);
        info.rcWork
    }
}

/// Resize a pane's canvas for a monitor's DPI and return its size in pixels.
fn rescale(surface: Surface, dpi: u32) -> (i32, i32) {
    let scale = dpi as f32 / 96.0;
    let size = match surface {
        Surface::Bar => BAR_SIZE,
        Surface::Panel => PANEL_SIZE,
    };
    with(|ui| {
        let pane = ui.pane(surface);
        if pane.scale != scale {
            pane.scale = scale;
            pane.canvas = Canvas::new(size, scale);
        }
    });
    let (w, h) = physical(size, scale);
    (w as i32, h as i32)
}

/// Put the bar at `at` if that is on a screen, otherwise top centre of the primary monitor.
fn place_bar(at: Option<POINT>) {
    let Some(bar) = with(|ui| ui.bar.window) else { return };
    unsafe {
        let middle = |p: POINT| POINT { x: p.x + 40, y: p.y + 15 };
        let at = at.filter(|p| !MonitorFromPoint(middle(*p), MONITOR_DEFAULTTONULL).is_null());
        let monitor = MonitorFromPoint(at.unwrap_or(POINT { x: 0, y: 0 }), MONITOR_DEFAULTTOPRIMARY);
        let (mut dpi, mut y_dpi) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut y_dpi);
        let (w, h) = rescale(Surface::Bar, dpi);
        let area = work_area(monitor);
        let at = at.unwrap_or(POINT { x: (area.left + area.right - w) / 2, y: area.top });
        SetWindowPos(bar, HWND_TOPMOST, at.x, at.y, w, h, SWP_NOACTIVATE);
    }
    apply(Effect::Redraw);
}

fn show_panel(show: bool) {
    let Some((bar, panel)) = with(|ui| (ui.bar.window, ui.panel.window)) else { return };
    unsafe {
        if !show {
            ShowWindow(panel, SW_HIDE);
            return;
        }
        refresh_windows();
        // Drop down from the bar, kept on the same monitor.
        let mut b = zeroed::<RECT>();
        GetWindowRect(bar, &mut b);
        let area = work_area(MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST));
        let dpi = GetDpiForWindow(bar);
        let (w, h) = rescale(Surface::Panel, dpi);
        let mut r = RECT { left: 0, top: 0, right: w, bottom: h };
        AdjustWindowRectExForDpi(&mut r, PANEL_STYLE, FALSE, WS_EX_TOPMOST, dpi);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let gap = 12;
        let y = if b.bottom + gap + h <= area.bottom { b.bottom + gap } else { b.top - gap - h };
        let x = ((b.left + b.right - w) / 2).min(area.right - w).max(area.left);
        ShowWindow(panel, SW_SHOWNORMAL);
        SetWindowPos(panel, HWND_TOPMOST, x, y.max(area.top), w, h, 0);
        SetForegroundWindow(panel);
    }
    apply(Effect::Redraw);
}

fn paint(window: HWND) {
    with(|ui| unsafe {
        let pane = if window == ui.bar.window {
            ui.app.draw_bar(&mut ui.bar.canvas);
            &ui.bar
        } else {
            ui.app.draw_panel(&mut ui.panel.canvas);
            &ui.panel
        };
        let (w, h) = (pane.canvas.width as i32, pane.canvas.height as i32);
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // rows run top to bottom
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..zeroed()
        };
        let mut ps = zeroed();
        let dc = BeginPaint(window, &mut ps);
        let pixels = pane.canvas.pixels.as_ptr().cast();
        SetDIBitsToDevice(dc, 0, 0, w as u32, h as u32, 0, 0, 0, h as u32, pixels, &info, DIB_RGB_COLORS);
        EndPaint(window, &ps);
    });
}

fn point(lparam: LPARAM) -> POINT {
    POINT { x: (lparam & 0xFFFF) as i16 as i32, y: (lparam >> 16 & 0xFFFF) as i16 as i32 }
}

fn cursor() -> POINT {
    unsafe {
        let mut p = zeroed();
        GetCursorPos(&mut p);
        p
    }
}

unsafe extern "system" fn on_message(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let is_bar = with(|ui| window == ui.bar.window).unwrap_or(false);
    match msg {
        WM_PAINT => paint(window),
        WM_ERASEBKGND => return 1,
        WM_MOUSEACTIVATE if is_bar => return MA_NOACTIVATE as LRESULT,
        WM_MOUSEMOVE => {
            if let Some(grab) = with(|ui| ui.drag).flatten() {
                let p = cursor();
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                unsafe { SetWindowPos(window, null_mut(), p.x - grab.x, p.y - grab.y, 0, 0, flags) };
                return 0;
            }
            let effect = with(|ui| {
                let surface = ui.surface(window);
                let pos = ui.logical(surface, point(lparam));
                ui.app.pointer(surface, Some(pos))
            });
            // Ask to be told when the pointer leaves, so nothing stays highlighted.
            let size = size_of::<TRACKMOUSEEVENT>() as u32;
            let mut track =
                TRACKMOUSEEVENT { cbSize: size, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
            unsafe { TrackMouseEvent(&mut track) };
            apply(effect.unwrap_or(Effect::None));
        }
        WM_MOUSELEAVE => {
            let effect = with(|ui| {
                let surface = ui.surface(window);
                ui.app.pointer(surface, None)
            });
            apply(effect.unwrap_or(Effect::None));
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let effect = with(|ui| {
                let surface = ui.surface(window);
                let pos = ui.logical(surface, point(lparam));
                if surface == Surface::Bar && ui.app.is_bar_handle(pos) {
                    ui.drag = Some(point(lparam));
                    return Effect::None;
                }
                ui.app.click(surface, pos)
            });
            if with(|ui| ui.drag.is_some()) == Some(true) {
                unsafe { SetCapture(window) };
            }
            apply(effect.unwrap_or(Effect::None));
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if with(|ui| ui.drag.take()).flatten().is_some() {
                unsafe {
                    ReleaseCapture();
                    let mut r = zeroed();
                    GetWindowRect(window, &mut r);
                    // Nudge back if it was dropped off-screen, then remember the spot.
                    place_bar(Some(POINT { x: r.left, y: r.top }));
                    GetWindowRect(window, &mut r);
                    lock().engine.config.bar = Some((r.left, r.top));
                }
                with(|ui| ui.app.save());
            }
        }
        WM_MOUSEWHEEL if !is_bar => {
            let mut p = point(lparam);
            unsafe { ScreenToClient(window, &mut p) };
            let up = (wparam >> 16) as i16 > 0;
            let effect = with(|ui| {
                let pos = ui.logical(Surface::Panel, p);
                ui.app.wheel(pos, up)
            });
            apply(effect.unwrap_or(Effect::None));
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(wparam as u32) {
                apply(with(|ui| ui.app.text(c)).unwrap_or(Effect::None));
            }
        }
        WM_SETFOCUS | WM_KILLFOCUS if !is_bar => {
            with(|ui| ui.app.panel_focus(msg == WM_SETFOCUS));
        }
        WM_TIMER => {
            let visible = unsafe { IsWindowVisible(window) != 0 };
            if visible || lock().engine.targets().iter().any(|t| unsafe { IsWindow(hwnd(*t)) == 0 }) {
                refresh_windows();
            }
        }
        WM_CLOSE if !is_bar => show_panel(false),
        WM_DPICHANGED => {
            let surface = if is_bar { Surface::Bar } else { Surface::Panel };
            rescale(surface, (wparam & 0xFFFF) as u32);
            let r = unsafe { &*(lparam as *const RECT) };
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            unsafe { SetWindowPos(window, null_mut(), r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
            apply(Effect::Redraw);
        }
        WM_DISPLAYCHANGE if is_bar => {
            let mut r = unsafe { zeroed() };
            unsafe { GetWindowRect(window, &mut r) };
            place_bar(Some(POINT { x: r.left, y: r.top }));
        }
        STATE_CHANGED => {
            with(|ui| ui.app.save());
            apply(Effect::Redraw);
        }
        FOCUS_CHANGED => {
            // Games that make themselves topmost would otherwise end up over the bar.
            if let Some(bar) = with(|ui| ui.bar.window) {
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                unsafe { SetWindowPos(bar, HWND_TOPMOST, 0, 0, 0, 0, flags) };
            }
        }
        SHOW_PANEL => show_panel(true),
        // Logging off, or the installer closing us for an update.
        WM_ENDSESSION if wparam != 0 => apply(Effect::Quit),
        _ => return unsafe { DefWindowProcW(window, msg, wparam, lparam) },
    }
    0
}
