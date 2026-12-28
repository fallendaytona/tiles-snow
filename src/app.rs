//! The part around the snow: the menu window, the icon next to the clock, starting and stopping.

use crate::art::{self, H, W};
use crate::panel::{Act, Key, Panel};
use crate::settings::{self, Settings};
use crate::stage::{self, SHARED};
use std::cell::RefCell;
use std::io;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Instant, SystemTime};
use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::core::{PWSTR, h};
use windows::Win32::{
    Storage::Packaging::Appx::GetCurrentPackageFullName,
    Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
    Foundation::*,
    Graphics::Gdi::*,
    System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Ole::CF_UNICODETEXT, Power::*, ProcessStatus::*, Registry::*, RemoteDesktop::*, SystemServices::GUID_CONSOLE_DISPLAY_STATE, Threading::*},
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
    /// The zoom was changed with the mouse button down and follows when it is up
    due: bool,
    /// Has the window been given its place yet?
    placed: bool,
    wheel: f32,
    icon: HICON,
    /// When the readout was last worked out, the frames drawn by then and the processor time used
    seen: (Instant, u32, u64),
    /// What the settings file holds, as far as we know
    saved: Settings,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

/// Windows can call `proc` again from inside a call made below. Such a message finds the app busy and gets default handling.
/// The text on the clipboard, if there is any.
fn clipboard_text() -> Option<String> {
    unsafe {
        OpenClipboard(None).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|mem| {
            let p = GlobalLock(HGLOBAL(mem.0)) as *const u16;
            if p.is_null() {
                return None;
            }
            // Stops at the zero that ends the text, and at a sane length if there is none.
            let len = (0..1 << 16).take_while(|&i| *p.add(i) != 0).count();
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            _ = GlobalUnlock(HGLOBAL(mem.0));
            Some(text)
        });
        _ = CloseClipboard();
        text
    }
}

fn app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

impl App {
    /// Hands changed settings to the snow thread, plans saving them, and repaints.
    fn publish(&mut self) {
        let new = &self.panel.cfg;
        let mut live = SHARED.cfg.lock().unwrap();
        if *live != *new {
            let resized = live.menu_zoom != new.menu_zoom;
            *live = new.clone();
            drop(live);
            SHARED.version.fetch_add(1, Relaxed);
            unsafe { SetTimer(self.hwnd, SAVE, 800, None) };
            if resized {
                // Not under a cursor that holds the slider: it would run away from it.
                if unsafe { GetCapture() } == self.hwnd {
                    self.due = true;
                } else {
                    self.place();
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

    /// The zoom that was asked for, or else the biggest at which the whole menu fits on `monitor`.
    fn zoom_on(&self, monitor: HMONITOR) -> f32 {
        let (_, scale, fits) = room(monitor);
        (self.panel.cfg.menu_zoom / 100.0 * scale).min(fits)
    }

    /// The least size of the window, which holds the smallest menu
    fn smallest(&self) -> (i32, i32) {
        let edge = border(self.hwnd);
        ((W as f32 * self.zoom).ceil() as i32 + 2 * edge, (H as f32 * self.zoom).ceil() as i32 + edge)
    }

    /// Works out the zoom and sees to it that the window is big enough for it. The first time, the window goes back to where
    /// it was left, or else into the middle of the monitor with the cursor. Returns how to show it then.
    fn place(&mut self) -> SHOW_WINDOW_CMD {
        let mut show = SW_SHOW;
        unsafe {
            if !std::mem::replace(&mut self.placed, true) {
                if let Some((r, max)) = remembered() {
                    let at = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, showCmd: SW_HIDE.0 as u32, rcNormalPosition: r, ..Default::default() };
                    _ = SetWindowPlacement(self.hwnd, &at);
                    if max {
                        show = SW_SHOWMAXIMIZED;
                    }
                } else {
                    let mut at = POINT::default();
                    _ = GetCursorPos(&mut at);
                    let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
                    let work = room(monitor).0;
                    // Onto that monitor first: its scaling says how thick the borders are.
                    _ = SetWindowPos(self.hwnd, None, work.left, work.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    self.zoom = self.zoom_on(monitor);
                    let (w, h) = self.smallest();
                    _ = SetWindowPos(self.hwnd, None, (work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
            let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            self.zoom = self.zoom_on(monitor);
            let ((w, h), mut r) = (self.smallest(), RECT::default());
            _ = GetWindowRect(self.hwnd, &mut r);
            if !IsZoomed(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() && (r.right - r.left < w || r.bottom - r.top < h) {
                let (work, w, h) = (room(monitor).0, w.max(r.right - r.left), h.max(r.bottom - r.top));
                let (x, y) = (r.left.min(work.right - w).max(work.left), r.top.min(work.bottom - h).max(work.top));
                _ = SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            _ = InvalidateRect(self.hwnd, None, false);
        }
        show
    }

    /// Notes where the window is, for the next time the app runs.
    fn remember(&self) {
        let mut at = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if !self.placed || unsafe { GetWindowPlacement(self.hwnd, &mut at) }.is_err() {
            return;
        }
        let max = unsafe { IsZoomed(self.hwnd).as_bool() || IsIconic(self.hwnd).as_bool() && at.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0 };
        let (r, file) = (at.rcNormalPosition, settings::path("window"));
        // Nothing is lost if this fails: the menu then opens in the middle of the screen.
        _ = std::fs::create_dir_all(file.parent().unwrap());
        _ = std::fs::write(file, format!("{} {} {} {} {}\n", r.left, r.top, r.right, r.bottom, max as u8));
    }

    /// Arranges the menu for the window as it is now. Returns the size of its picture and the size that is shown at.
    fn view(&mut self) -> ((i32, i32), (i32, i32)) {
        let mut r = RECT::default();
        _ = unsafe { GetClientRect(self.hwnd, &mut r) };
        // At whole multiples Windows repeats the pixels itself, and the picture may reach a little past the window.
        let (zoom, whole) = (self.zoom, self.zoom.fract() == 0.0);
        let side = |px: i32| if whole { (px as f32 / zoom).ceil() as i32 } else { (px as f32 / zoom).round() as i32 };
        self.panel.zoomed = unsafe { IsZoomed(self.hwnd) }.as_bool();
        self.panel.fit(side(r.right), side(r.bottom));
        let picture = self.panel.size();
        (picture, if whole { (picture.0 * zoom as i32, picture.1 * zoom as i32) } else { (r.right.max(1), r.bottom.max(1)) })
    }

    /// The menu px at a px of the window
    fn spot(&mut self, x: i32, y: i32) -> (f32, f32) {
        let (picture, shown) = self.view();
        (x as f32 * picture.0 as f32 / shown.0 as f32, y as f32 * picture.1 as f32 / shown.1 as f32)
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
        for (to, from) in icon.szTip.iter_mut().zip("Tiles Snow".encode_utf16()) {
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
const NAME: PCWSTR = w!("Tiles Snow");
/// The name up to 1.6.2
const OLD: PCWSTR = w!("Snow Window");

/// Installed from the Store? Such an app may not write the registry entry and has a startup task in its package instead.
fn packaged() -> bool {
    let mut len = 0;
    unsafe { GetCurrentPackageFullName(&mut len, PWSTR::null()) != APPMODEL_ERROR_NO_PACKAGE }
}

/// The startup task named in packaging/AppxManifest.xml
fn task() -> windows::core::Result<StartupTask> {
    StartupTask::GetAsync(h!("TilesSnowStartup"))?.get()
}

/// None without an entry, otherwise whether it is allowed to do its work.
fn autostart() -> Option<bool> {
    if packaged() {
        let state = task().and_then(|t| t.State()).ok()?;
        return match state {
            StartupTaskState::Disabled => None,
            state => Some(state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy),
        };
    }
    entry(NAME)
}

/// The same for the registry entry of this name
fn entry(name: PCWSTR) -> Option<bool> {
    let (mut note, mut size) = ([0u8; 64], 64);
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, RUN, name, RRF_RT_REG_SZ, None, None, None).is_err() {
            return None;
        }
        _ = RegGetValueW(HKEY_CURRENT_USER, ALLOWED, name, RRF_RT_REG_BINARY, None, Some(note.as_mut_ptr().cast()), Some(&mut size));
    }
    // Without a note it is allowed. An odd number at the start of the note means it is not.
    Some(note[0] & 1 == 0)
}

fn set_autostart(on: bool) -> io::Result<()> {
    if packaged() {
        let task = task()?;
        if !on {
            task.Disable()?;
        } else if task.RequestEnableAsync()?.get()? != StartupTaskState::Enabled {
            // Switched off in Task Manager, only the user can switch it on again, over there.
            return Err(io::Error::other("see Startup apps in Task Manager"));
        }
        return Ok(());
    }
    let done = if on {
        let line: Vec<u16> = format!("\"{}\" --quiet\0", std::env::current_exe()?.display()).encode_utf16().collect();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(line.as_ptr().cast()), size_of_val(&line[..]) as u32) }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) }
    };
    if done.is_ok() { Ok(()) } else { Err(io::Error::from_raw_os_error(done.0 as i32)) }
}

/// Where the window was left, and whether maximized
fn remembered() -> Option<(RECT, bool)> {
    let text = std::fs::read_to_string(settings::path("window")).ok()?;
    let n: Vec<i32> = text.split_whitespace().map_while(|n| n.parse().ok()).collect();
    let [left, top, right, bottom, max] = n[..] else { return None };
    Some((RECT { left, top, right, bottom }, max != 0))
}

/// How thick the border is by which Windows resizes a window
fn border(h: HWND) -> i32 {
    unsafe {
        let dpi = GetDpiForWindow(h);
        GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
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

fn open_menu(h: HWND) {
    let show = app(|a| {
        let show = a.place();
        a.panel.autostart = autostart() == Some(true);
        a.seen = (Instant::now(), SHARED.frames.load(Relaxed), cpu_time());
        show
    });
    unsafe {
        _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { show.unwrap_or(SW_SHOW) });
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
        Some(Act::Minimize) => _ = unsafe { ShowWindow(h, SW_MINIMIZE) },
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
                let ((pw, ph), (w, h)) = a.view();
                let picture = a.panel.draw();
                // Windows repeats pixels well. Between whole multiples that would make some wider than others.
                let (pixels, wide, high) = if a.zoom.fract() == 0.0 {
                    (picture, pw, ph)
                } else {
                    art::resize(picture, (pw as usize, ph as usize), w as usize, h as usize, &mut a.resized);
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
        // Windows takes a border off every side, to resize by. At the top it takes a title bar as well, which the menu draws itself.
        WM_NCCALCSIZE if w.0 != 0 => {
            let area = l.0 as *mut NCCALCSIZE_PARAMS;
            let top = (*area).rgrc[0].top;
            DefWindowProcW(h, msg, w, l);
            // Maximized, the borders lie beyond the screen's edges.
            (*area).rgrc[0].top = if IsZoomed(h).as_bool() { top + border(h) } else { top };
        }
        WM_NCHITTEST => {
            // The borders at the sides and the bottom are still Windows' own.
            let hit = DefWindowProcW(h, msg, w, l);
            if hit.0 != HTCLIENT as isize {
                return hit;
            }
            let ((x, y), edge) = (inside(), border(h));
            if y < edge && !IsZoomed(h).as_bool() {
                let mut r = RECT::default();
                _ = GetClientRect(h, &mut r);
                return LRESULT(if x < 2 * edge { HTTOPLEFT } else if x >= r.right - 2 * edge { HTTOPRIGHT } else { HTTOP } as isize);
            }
            let part = app(|a| {
                let (x, y) = a.spot(x, y);
                if a.panel.maximizes(x, y) { HTMAXBUTTON } else if a.panel.drags(x, y) { HTCAPTION } else { HTCLIENT }
            });
            return LRESULT(part.unwrap_or(HTCLIENT) as isize);
        }
        // Windows counts the maximize button as part of its frame, so that it can offer its layouts there.
        WM_NCMOUSEMOVE => {
            let (x, y) = inside();
            if w.0 == HTMAXBUTTON as usize {
                let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: h, dwHoverTime: 0 };
                _ = TrackMouseEvent(&mut track);
            }
            app(|a| {
                let (x, y) = a.spot(x, y);
                if a.panel.point(x, y) {
                    a.publish();
                }
            });
            return DefWindowProcW(h, msg, w, l);
        }
        WM_NCMOUSELEAVE => {
            app(|a| a.panel.leave());
            _ = InvalidateRect(h, None, false);
            return DefWindowProcW(h, msg, w, l);
        }
        // Left to itself, Windows would draw its own old button here.
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if w.0 == HTMAXBUTTON as usize => {}
        WM_NCLBUTTONUP if w.0 == HTMAXBUTTON as usize => _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }),
        WM_GETMINMAXINFO => {
            if let Some(least) = app(|a| a.smallest()) {
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: least.0, y: least.1 };
            }
        }
        WM_SIZE => {
            _ = InvalidateRect(h, None, false);
            // Painted at once, so that the menu keeps up with the edge being dragged. Not while the app is busy and could not.
            if app(|_| ()).is_some() {
                _ = UpdateWindow(h);
            }
        }
        WM_EXITSIZEMOVE => _ = app(|a| a.remember()),
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            _ = TrackMouseEvent(&mut track);
            app(|a| {
                let (x, y) = a.spot(lx, ly);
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
            let act = app(|a| {
                let (x, y) = a.spot(lx, ly);
                a.panel.press(x, y)
            });
            finish(h, act.flatten());
        }
        WM_LBUTTONUP => _ = ReleaseCapture(),
        WM_CAPTURECHANGED => {
            app(|a| {
                a.panel.release();
                if std::mem::take(&mut a.due) {
                    a.place();
                }
                a.publish();
            });
        }
        WM_RBUTTONDOWN => {
            app(|a| {
                let (x, y) = a.spot(lx, ly);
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
                    let (x, y) = a.spot(x, y);
                    a.panel.wheel(x, y, turns);
                    a.publish();
                }
            });
        }
        WM_KEYDOWN if w.0 as u16 == VK_V.0 && GetKeyState(VK_CONTROL.0 as i32) < 0 => {
            if let Some(text) = clipboard_text() {
                app(|a| a.panel.paste(&text));
                _ = InvalidateRect(h, None, false);
            }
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
        // On a monitor with another scaling Windows says where the window belongs.
        WM_DPICHANGED => {
            app(|a| a.zoom = a.zoom_on(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)));
            let r = *(l.0 as *const RECT);
            _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        WM_CLOSE => {
            _ = KillTimer(h, READOUT);
            app(|a| a.remember());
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
        WM_ENDSESSION if w.0 != 0 => {
            app(|a| {
                a.save();
                a.remember();
            });
        }
        WM_DESTROY => {
            app(|a| {
                a.tray(NIM_DELETE);
                a.save();
                a.remember();
            });
            PostQuitMessage(0);
        }
        // Explorer restarted and forgot all icons.
        _ if msg == RegisterWindowMessageW(w!("TaskbarCreated")) => _ = app(|a| a.tray(NIM_ADD)),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    LRESULT(0)
}

pub fn run() -> Result<()> {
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

        // Not as a Store app: Windows would move the folder into storage that is deleted on uninstall.
        if !packaged() && let Some(base) = std::env::var_os("APPDATA") {
            settings::adopt(base.as_ref());
        }
        if !packaged() && let Some(allowed) = entry(OLD) && (!allowed || set_autostart(true).is_ok()) {
            _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, OLD);
            _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, ALLOWED, OLD);
        }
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
            lpfnWndProc: Some(proc),
            hInstance: me.into(),
            hIcon: icon(SM_CXICON),
            hIconSm: icon(SM_CXSMICON),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class);
        let h = CreateWindowExW(WS_EX_APPWINDOW, CLASS, w!("Tiles Snow"), WS_OVERLAPPEDWINDOW, 0, 0, W, H, None, None, me, None)?;
        let new = App { hwnd: h, saved: cfg.clone(), panel: Panel::open(cfg), zoom: 1.0, resized: Vec::new(), due: false, placed: false, wheel: 0.0, icon: class.hIconSm, seen: (Instant::now(), 0, 0) };
        new.tray(NIM_ADD);
        APP.set(Some(new));
        // A dark rim round the dark book
        let dark = BOOL(1);
        _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), size_of::<BOOL>() as u32);
        // Only now can the window say how its frame is to be.
        _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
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

#[cfg(test)]
mod tests {
    /// Started from a folder, the program must keep using the registry entry.
    #[test]
    fn the_plain_program_is_not_a_store_app() {
        assert!(!super::packaged());
    }
}
