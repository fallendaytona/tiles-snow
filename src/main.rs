//! Snow Window: snow falls over the desktop and piles up on open windows.
//! This file is the part around the snow: the menu window, the icon next to the clock, starting and stopping.
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]

mod art;
mod audio;
mod desktop;
mod gfx;
mod panel;
mod pile;
mod settings;
mod snow;
mod sprites;
mod stage;

use art::{H, W};
use panel::{Act, Key, Panel};
use settings::Settings;
use stage::SHARED;
use std::cell::RefCell;
use std::io;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Instant, SystemTime};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Power::*, ProcessStatus::*, Registry::*, RemoteDesktop::*, SystemServices::GUID_CONSOLE_DISPLAY_STATE, Threading::*},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
use windows::core::{PCWSTR, Result, w};

const CLASS: PCWSTR = w!("SnowWindowMenu");
/// Sent by a second copy of the app, which then leaves
const OPEN: u32 = WM_APP;
/// Sent by the icon next to the clock
const TRAY: u32 = WM_APP + 1;
const WM_MOUSELEAVE: u32 = 0x2A3;
/// The icon was chosen with the keyboard
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const READOUT: usize = 1;
const SAVE: usize = 2;
const SLIM: usize = 3;

struct App {
    hwnd: HWND,
    panel: Panel,
    /// Screen pixels per menu pixel
    zoom: f32,
    /// The menu at a size that is no whole multiple of its own
    resized: Vec<u32>,
    /// A side or corner is being dragged: what, where the cursor and the window were then, and the zoom
    drag: Option<((i32, bool), POINT, RECT, f32)>,
    /// The size was changed with the mouse button down and follows when it is up
    due: bool,
    wheel: f32,
    icon: HICON,
    /// When the readout was last worked out, the frames drawn by then and the processor time used
    seen: (Instant, u32, u64),
    /// What the settings file holds, as far as we know
    saved: Settings,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

/// Windows can call `proc` again from inside a call made below. Such a message finds the app busy and gets default handling.
fn app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

impl App {
    /// Hands changed settings to the snow thread, plans saving them, and repaints.
    fn publish(&mut self) {
        let new = &self.panel.cfg;
        let mut live = SHARED.cfg.lock().unwrap();
        if *live != *new {
            let resized = live.menu_scale != new.menu_scale;
            *live = new.clone();
            drop(live);
            SHARED.version.fetch_add(1, Relaxed);
            unsafe { SetTimer(self.hwnd, SAVE, 800, None) };
            if resized {
                // Not under a cursor that holds the slider: it would run away from it.
                if unsafe { GetCapture() } == self.hwnd {
                    self.due = true;
                } else {
                    self.zoom = self.place(false);
                }
            }
        }
        SHARED.paused.store(!self.panel.shown, Relaxed);
        _ = unsafe { InvalidateRect(self.hwnd, None, false) };
    }

    fn save(&mut self) {
        _ = unsafe { KillTimer(self.hwnd, SAVE) };
        // Above all, the factory settings must not replace a file that could not be read.
        if self.panel.cfg == self.saved {
            return;
        }
        match self.panel.cfg.save("settings") {
            Ok(()) => self.saved = self.panel.cfg.clone(),
            Err(e) => self.panel.fail("Could not save your settings", e),
        }
    }

    /// Sizes the menu for its monitor. `fresh` puts it in the middle of the one with the cursor.
    fn place(&self, fresh: bool) -> f32 {
        unsafe {
            let (mut at, mut r) = (POINT::default(), RECT::default());
            _ = GetCursorPos(&mut at);
            _ = GetWindowRect(self.hwnd, &mut r);
            let monitor = if fresh { MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST) } else { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) };
            let (work, scale, fits) = room(monitor);
            let (w, h) = size((self.panel.cfg.menu_scale / 100.0 * scale).min(fits));
            let (x, y) = if fresh { ((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2) } else { (r.left, r.top) };
            let (x, y) = (x.min(work.right - w).max(work.left), y.min(work.bottom - h).max(work.top));
            _ = SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            w as f32 / W as f32
        }
    }

    /// Takes hold of a side or corner, if the cursor is on one. `at` is its place in the window.
    fn take_hold(&mut self, at: (i32, i32)) -> bool {
        let (w, h) = size(self.zoom);
        let Some(grip) = panel::grip(at.0, at.1, w, h) else { return false };
        let (mut from, mut r) = (POINT::default(), RECT::default());
        unsafe {
            _ = GetCursorPos(&mut from);
            _ = GetWindowRect(self.hwnd, &mut r);
        }
        self.drag = Some((grip, from, r, self.zoom));
        true
    }

    /// Sizes the menu after the cursor, if a side or corner is being dragged.
    fn pull(&mut self) -> bool {
        let Some((grip, from, start, was)) = self.drag else { return false };
        unsafe {
            let mut at = POINT::default();
            _ = GetCursorPos(&mut at);
            let (_, scale, fits) = room(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST));
            let zoom = panel::dragged(was, grip, at.x - from.x, at.y - from.y).min(fits);
            // The setting holds the size in whole percent and keeps it within its limits.
            let key = settings::index("menu_scale").unwrap();
            self.panel.cfg.set(key, (zoom / scale * 100.0).round());
            let (w, h) = size((self.panel.cfg.menu_scale / 100.0 * scale).min(fits));
            // The side across from the dragged one stays where it is.
            let x = if grip.0 < 0 { start.right - w } else { start.left };
            _ = SetWindowPos(self.hwnd, None, x, start.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            self.zoom = w as f32 / W as f32;
            _ = InvalidateRect(self.hwnd, None, false);
        }
        true
    }

    fn readout(&mut self) {
        let (now, frames, busy) = (Instant::now(), SHARED.frames.load(Relaxed), cpu_time());
        let (then, old_frames, old_busy) = std::mem::replace(&mut self.seen, (now, frames, busy));
        let secs = (now - then).as_secs_f64();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let mut mem = PROCESS_MEMORY_COUNTERS::default();
        _ = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut mem, size_of_val(&mem) as u32) };
        if secs > 0.2 {
            self.panel.stats = [
                format!("{:.0}", frames.wrapping_sub(old_frames) as f64 / secs),
                format!("{:.1}%", (busy - old_busy) as f64 / 1e7 / secs / cores * 100.0),
                format!("{} MB", mem.WorkingSetSize >> 20),
            ];
        }
    }

    /// Puts the icon next to the clock, or takes it away. Returns whether Windows did so.
    fn tray(&self, what: NOTIFY_ICON_MESSAGE) -> bool {
        let mut icon = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        for (to, from) in icon.szTip.iter_mut().zip("Snow Window".encode_utf16()) {
            *to = from;
        }
        icon.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        unsafe {
            let done = Shell_NotifyIconW(what, &icon).as_bool();
            if what != NIM_DELETE {
                _ = Shell_NotifyIconW(NIM_SETVERSION, &icon);
            }
            done
        }
    }
}

/// Processor time this app has used so far, in units of 100 ns.
fn cpu_time() -> u64 {
    let mut t = [FILETIME::default(); 4];
    let [a, b, kernel, user] = &mut t;
    _ = unsafe { GetProcessTimes(GetCurrentProcess(), a, b, kernel, user) };
    [t[2], t[3]].iter().map(|t| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64).sum()
}

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Where Task Manager notes which of these entries the user allows
const ALLOWED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const NAME: PCWSTR = w!("Snow Window");

/// None without an entry, otherwise whether it is allowed to do its work.
fn autostart() -> Option<bool> {
    let (mut note, mut size) = ([0u8; 64], 64);
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, None, None).is_err() {
            return None;
        }
        _ = RegGetValueW(HKEY_CURRENT_USER, ALLOWED, NAME, RRF_RT_REG_BINARY, None, Some(note.as_mut_ptr().cast()), Some(&mut size));
    }
    // Without a note it is allowed. An odd number at the start of the note means it is not.
    Some(note[0] & 1 == 0)
}

fn set_autostart(on: bool) -> io::Result<()> {
    let done = if on {
        let line: Vec<u16> = format!("\"{}\" --quiet\0", std::env::current_exe()?.display()).encode_utf16().collect();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(line.as_ptr().cast()), size_of_val(&line[..]) as u32) }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) }
    };
    if done.is_ok() { Ok(()) } else { Err(io::Error::from_raw_os_error(done.0 as i32)) }
}

/// The free part of a monitor, its scaling, and the biggest zoom at which the menu fits there.
fn room(monitor: HMONITOR) -> (RECT, f32, f32) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut _y) = (96, 96);
    unsafe {
        _ = GetMonitorInfoW(monitor, &mut info);
        _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut _y);
    }
    let work = info.rcWork;
    let fits = ((work.right - work.left) as f32 / W as f32).min((work.bottom - work.top) as f32 / H as f32);
    (work, dpi as f32 / 96.0, fits)
}

/// The size of the window at a zoom, in screen px
fn size(zoom: f32) -> (i32, i32) {
    ((W as f32 * zoom).round() as i32, (H as f32 * zoom).round() as i32)
}

fn open_menu(h: HWND) {
    let fresh = unsafe { !IsWindowVisible(h).as_bool() };
    // Restored first: a minimized window has no real position.
    _ = unsafe { ShowWindow(h, if fresh { SW_HIDE } else { SW_RESTORE }) };
    app(|a| {
        a.zoom = a.place(fresh);
        a.panel.autostart = autostart() == Some(true);
        a.seen = (Instant::now(), SHARED.frames.load(Relaxed), cpu_time());
    });
    unsafe {
        _ = ShowWindow(h, SW_SHOW);
        _ = SetForegroundWindow(h);
        SetTimer(h, READOUT, 1000, None);
    }
}

/// Carries out what a click or key in the menu asked for.
fn finish(h: HWND, act: Option<Act>) {
    app(|a| {
        match act {
            Some(Act::NewShapes) => {
                SHARED.seed.fetch_add(1, Relaxed);
                SHARED.version.fetch_add(1, Relaxed);
            }
            Some(Act::Clear) => SHARED.clear.store(true, Relaxed),
            Some(Act::Autostart(on)) => {
                // What is chosen here replaces what was chosen in Task Manager.
                _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, ALLOWED, NAME) };
                if let Err(e) = set_autostart(on) {
                    a.panel.fail("Windows did not allow that", e);
                }
                a.panel.autostart = autostart() == Some(true);
            }
            _ => {}
        }
        a.publish();
    });
    match act {
        Some(Act::Close) => _ = unsafe { SendMessageW(h, WM_CLOSE, None, None) },
        Some(Act::Quit) => _ = unsafe { DestroyWindow(h) },
        _ => {}
    }
}

/// The menu that opens from the icon next to the clock.
fn tray_menu(h: HWND) {
    let Some((pixels, shown)) = app(|a| (a.panel.cfg.pixels as u32, a.panel.shown)) else { return };
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        _ = AppendMenuW(menu, MF_STRING, 1, w!("Customize..."));
        _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        for (i, name) in [w!("Smooth snow"), w!("8-bit snow"), w!("24-bit snow")].into_iter().enumerate() {
            _ = AppendMenuW(menu, MF_STRING, 10 + i, name);
        }
        _ = CheckMenuRadioItem(menu, 10, 12, 10 + pixels, MF_BYCOMMAND.0);
        _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        _ = AppendMenuW(menu, if shown { MF_CHECKED } else { MF_STRING }, 3, w!("Show snow"));
        _ = AppendMenuW(menu, MF_STRING, 4, w!("Clear piles"));
        _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        _ = AppendMenuW(menu, MF_STRING, 5, w!("Quit"));
        _ = SetMenuDefaultItem(menu, 1, 0);
        let mut at = POINT::default();
        _ = GetCursorPos(&mut at);
        // Without these two extra steps the menu would stay open when the user clicks somewhere else.
        _ = SetForegroundWindow(h);
        let pick = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, h, None).0;
        _ = PostMessageW(h, WM_NULL, None, None);
        _ = DestroyMenu(menu);
        match pick {
            1 => open_menu(h),
            3 => _ = app(|a| a.panel.shown = !shown),
            10..=12 => _ = app(|a| a.panel.cfg.pixels = (pick - 10) as f32),
            _ => {}
        }
        finish(h, match pick { 4 => Some(Act::Clear), 5 => Some(Act::Quit), _ => None });
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let (lx, ly) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
    // Menu pixels, from window or screen pixels
    let spot = |a: &App, x: i32, y: i32| (x as f32 / a.zoom, y as f32 / a.zoom);
    let inside = || {
        let mut p = POINT { x: lx, y: ly };
        _ = ScreenToClient(h, &mut p);
        (p.x, p.y)
    };
    let shift = || GetKeyState(VK_SHIFT.0 as i32) < 0;
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            app(|a| {
                let (w, h) = size(a.zoom);
                let picture = a.panel.draw();
                // Windows repeats pixels well. Between whole multiples that would make some wider than others.
                let (pixels, wide, high) = if a.zoom.fract() == 0.0 {
                    (picture, W, H)
                } else {
                    art::resize(picture, w as usize, h as usize, &mut a.resized);
                    (&a.resized[..], w, h)
                };
                // A negative height means the first row is the top one.
                let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: wide, biHeight: -high, biPlanes: 1, biBitCount: 32, ..Default::default() };
                let info = BITMAPINFO { bmiHeader: head, ..Default::default() };
                SetStretchBltMode(dc, COLORONCOLOR);
                StretchDIBits(dc, 0, 0, w, h, 0, 0, wide, high, Some(pixels.as_ptr().cast()), &info, DIB_RGB_COLORS, SRCCOPY);
            });
            _ = EndPaint(h, &ps);
        }
        WM_ERASEBKGND => return LRESULT(1),
        // The top edge works like a title bar, all but the close button.
        WM_NCHITTEST => {
            let (x, y) = inside();
            let bar = app(|a| {
                let (x, y) = spot(a, x, y);
                a.panel.drags(x, y)
            });
            let bar = bar.unwrap_or(false);
            return LRESULT(if bar { HTCAPTION } else { HTCLIENT } as isize);
        }
        WM_SETCURSOR if l.0 as u32 & 0xFFFF == HTCLIENT => {
            let mut at = POINT::default();
            _ = GetCursorPos(&mut at);
            _ = ScreenToClient(h, &mut at);
            let grip = app(|a| {
                let (w, high) = size(a.zoom);
                panel::grip(at.x, at.y, w, high)
            });
            let Some(grip) = grip.flatten() else { return DefWindowProcW(h, msg, w, l) };
            let shape = match grip {
                (0, _) => IDC_SIZENS,
                (_, false) => IDC_SIZEWE,
                (1, true) => IDC_SIZENWSE,
                _ => IDC_SIZENESW,
            };
            SetCursor(LoadCursorW(None, shape).unwrap_or_default());
            return LRESULT(1);
        }
        WM_MOUSEMOVE => {
            if app(App::pull) == Some(true) {
                // Painted at once, or the growing window shows stale edges. Outside `app`, as painting needs it.
                _ = UpdateWindow(h);
                return LRESULT(0);
            }
            let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            _ = TrackMouseEvent(&mut track);
            app(|a| {
                let (x, y) = spot(a, lx, ly);
                if a.panel.point(x, y) {
                    a.publish();
                }
            });
        }
        WM_MOUSELEAVE => {
            app(|a| a.panel.leave());
            _ = InvalidateRect(h, None, false);
        }
        WM_LBUTTONDOWN => {
            SetCapture(h);
            if app(|a| a.take_hold((lx, ly))) == Some(true) {
                return LRESULT(0);
            }
            let act = app(|a| {
                let (x, y) = spot(a, lx, ly);
                a.panel.press(x, y)
            });
            finish(h, act.flatten());
        }
        WM_LBUTTONUP => _ = ReleaseCapture(),
        WM_CAPTURECHANGED => {
            app(|a| {
                a.panel.release();
                a.drag = None;
                if std::mem::take(&mut a.due) {
                    a.zoom = a.place(false);
                }
                a.publish();
            });
        }
        WM_RBUTTONDOWN => {
            app(|a| {
                let (x, y) = spot(a, lx, ly);
                a.panel.right_click(x, y);
                a.publish();
            });
        }
        WM_MOUSEWHEEL => {
            let (x, y) = inside();
            app(|a| {
                // Fine wheels send many small turns; they add up to whole steps.
                a.wheel += (w.0 >> 16) as i16 as f32 / WHEEL_DELTA as f32;
                let turns = a.wheel.trunc();
                a.wheel -= turns;
                if turns != 0.0 {
                    let (x, y) = spot(a, x, y);
                    a.panel.wheel(x, y, turns);
                    a.publish();
                }
            });
        }
        WM_KEYDOWN => {
            let far = if shift() { 10.0 } else { 1.0 };
            let key = match VIRTUAL_KEY(w.0 as u16) {
                VK_UP => Key::Up,
                VK_DOWN => Key::Down,
                VK_LEFT => Key::Side(-far),
                VK_RIGHT => Key::Side(far),
                VK_HOME => Key::Home,
                VK_END => Key::End,
                VK_TAB => Key::Page(if shift() { -1 } else { 1 }),
                VK_PRIOR => Key::Page(-1),
                VK_NEXT => Key::Page(1),
                VK_RETURN | VK_SPACE => Key::Enter,
                VK_DELETE => Key::Reset,
                VK_BACK => Key::Erase,
                VK_ESCAPE => Key::Escape,
                _ => return DefWindowProcW(h, msg, w, l),
            };
            finish(h, app(|a| a.panel.key(key)).flatten());
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(w.0 as u32).filter(|c| c.is_ascii_graphic()) {
                finish(h, app(|a| a.panel.key(Key::Char(c))).flatten());
            }
        }
        WM_TIMER if w.0 == SAVE => _ = app(App::save),
        WM_TIMER if w.0 == SLIM => {
            // Right after signing in, Explorer can be too busy to take the icon. Then this timer comes again.
            if app(|a| a.tray(NIM_MODIFY) || a.tray(NIM_ADD)) == Some(true) {
                _ = KillTimer(h, SLIM);
            }
            // Most memory by now is start-up code of the graphics driver that never runs again. Windows can have it back.
            _ = K32EmptyWorkingSet(GetCurrentProcess());
        }
        WM_TIMER => {
            app(App::readout);
            _ = InvalidateRect(h, None, false);
        }
        WM_DPICHANGED => _ = app(|a| a.zoom = a.place(false)),
        WM_CLOSE => {
            _ = KillTimer(h, READOUT);
            _ = ShowWindow(h, SW_HIDE);
            app(|a| {
                a.panel.rest();
                a.resized = Vec::new();
            });
            SetTimer(h, SLIM, 1000, None);
        }
        OPEN => open_menu(h),
        TRAY => match l.0 as u32 & 0xFFFF {
            WM_CONTEXTMENU => tray_menu(h),
            NIN_SELECT | NIN_KEYSELECT => open_menu(h),
            _ => {}
        },
        WM_DISPLAYCHANGE => SHARED.layout.store(true, Relaxed),
        WM_SETTINGCHANGE if w.0 == SPI_SETWORKAREA.0 as usize => SHARED.layout.store(true, Relaxed),
        WM_WTSSESSION_CHANGE => match w.0 as u32 {
            WTS_SESSION_LOCK => _ = SHARED.away.fetch_or(1, Relaxed),
            WTS_SESSION_UNLOCK => _ = SHARED.away.fetch_and(!1, Relaxed),
            _ => {}
        },
        WM_POWERBROADCAST if w.0 as u32 == PBT_POWERSETTINGCHANGE => {
            // Only the display state was asked for: 0 is off, 1 is on, 2 is dimmed.
            let off = (*(l.0 as *const POWERBROADCAST_SETTING)).Data[0] == 0;
            _ = if off { SHARED.away.fetch_or(2, Relaxed) } else { SHARED.away.fetch_and(!2, Relaxed) };
            return LRESULT(1);
        }
        WM_ENDSESSION if w.0 != 0 => _ = app(App::save),
        WM_DESTROY => {
            app(|a| {
                a.tray(NIM_DELETE);
                a.save();
            });
            PostQuitMessage(0);
        }
        // Explorer restarted and forgot all icons.
        _ if msg == RegisterWindowMessageW(w!("TaskbarCreated")) => _ = app(|a| a.tray(NIM_ADD)),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    LRESULT(0)
}

fn main() -> Result<()> {
    let quiet = std::env::args().any(|a| a == "--quiet");
    unsafe {
        // Held until the app ends, so there is never more than one.
        let _only = CreateMutexW(None, false, w!("Local\\SnowWindowApp"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let (false, Ok(other)) = (quiet, FindWindowW(CLASS, None)) {
                _ = AllowSetForegroundWindow(ASFW_ANY);
                PostMessageW(other, OPEN, None, None)?;
            }
            return Ok(());
        }
        _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let cfg = Settings::load("settings").unwrap_or_default();
        *SHARED.cfg.lock().unwrap() = cfg.clone();
        // New random clumps every time
        SHARED.seed.store(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |t| t.as_millis() as u32), Relaxed);
        if autostart().is_some() {
            // The app may have been moved since.
            _ = set_autostart(true);
        }

        let me = GetModuleHandleW(None)?;
        let icon = |size| LoadImageW(me, PCWSTR(1 as _), IMAGE_ICON, GetSystemMetrics(size), GetSystemMetrics(size), LR_DEFAULTCOLOR).map(|i| HICON(i.0)).unwrap_or_default();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(proc),
            hInstance: me.into(),
            hIcon: icon(SM_CXICON),
            hIconSm: icon(SM_CXSMICON),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class);
        let h = CreateWindowExW(WS_EX_APPWINDOW, CLASS, w!("Snow Window"), WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX, 0, 0, W, H, None, None, me, None)?;
        let new = App { hwnd: h, saved: cfg.clone(), panel: Panel::open(cfg), zoom: 1.0, resized: Vec::new(), drag: None, due: false, wheel: 0.0, icon: class.hIconSm, seen: (Instant::now(), 0, 0) };
        new.tray(NIM_ADD);
        APP.set(Some(new));
        _ = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION);
        _ = RegisterPowerSettingNotification(HANDLE(h.0), &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        if !quiet {
            open_menu(h);
        }

        let snow = std::thread::spawn(stage::run);
        SetTimer(h, SLIM, 3000, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        SHARED.quit.store(true, Relaxed);
        _ = snow.join();
    }
    Ok(())
}
