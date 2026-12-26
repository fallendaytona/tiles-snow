//! Finds the monitors and the open windows, and keeps up with windows as they move.

use crate::settings::Settings;
use crate::snow::{Rect, Win};
use crate::stage::MAX_WINS;
use std::ffi::c_void;
use windows::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};
use windows::core::PCWSTR;

pub struct Monitor {
    pub area: Rect,
    /// Without the taskbar
    pub work: Rect,
    pub main: bool,
    pub hz: f32,
}

fn rect(r: RECT) -> Rect {
    Rect { l: r.left as f32, t: r.top as f32, r: r.right as f32, b: r.bottom as f32 }
}

fn hwnd(id: isize) -> HWND {
    HWND(id as *mut c_void)
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        unsafe {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(m, (&raw mut info).cast()).as_bool() {
                let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
                _ = EnumDisplaySettingsW(PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode);
                let i = info.monitorInfo;
                (*(out.0 as *mut Vec<Monitor>)).push(Monitor {
                    area: rect(i.rcMonitor),
                    work: rect(i.rcWork),
                    main: i.dwFlags & MONITORINFOF_PRIMARY != 0,
                    // 0 and 1 mean "whatever the hardware does"
                    hz: if mode.dmDisplayFrequency > 1 { mode.dmDisplayFrequency as f32 } else { 60.0 },
                });
            }
        }
        true.into()
    }
    let mut all: Vec<Monitor> = vec![];
    unsafe { _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut all as isize)) };
    all
}

/// The scaling chosen in Windows for the main monitor: 1.5 stands for 150%.
pub fn scale() -> f32 {
    let (mut dpi, mut _y) = (96, 96);
    // The main monitor always holds the point 0, 0.
    unsafe { _ = GetDpiForMonitor(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), MDT_EFFECTIVE_DPI, &mut dpi, &mut _y) };
    dpi as f32 / 96.0
}

pub fn cursor() -> [f32; 2] {
    let mut at = POINT::default();
    _ = unsafe { GetCursorPos(&mut at) };
    [at.x as f32, at.y as f32]
}

/// Closed, minimized or hidden, as opposed to being on another virtual desktop.
pub fn dropped(id: isize) -> bool {
    let h = hwnd(id);
    unsafe { !IsWindow(h).as_bool() || IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() }
}

/// Extra facts about a window, kept in step with `Desktop::wins`.
struct Known {
    /// From the window's own rectangle to its visible edge. Windows 10 and 11 add an invisible border.
    trim: Rect,
    zoomed: bool,
    caption: bool,
    topmost: bool,
    /// A menu or tooltip: hides the snow behind it but collects none
    popup: bool,
}

#[derive(Default)]
pub struct Desktop {
    /// Front to back
    pub wins: Vec<Win>,
    known: Vec<Known>,
    front: isize,
}

/// What the open windows mean for the snow on one monitor.
pub struct View {
    /// A game or video fills it
    pub full: bool,
    /// A maximized window fills it
    pub covered: bool,
    /// The windows that can be seen there, front to back
    pub wins: Vec<usize>,
}

impl Desktop {
    /// Lists all windows again. Takes well under a millisecond, but is only needed when windows come, go or swap order.
    pub fn scan(&mut self) {
        unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
            let d = unsafe { &mut *(out.0 as *mut Desktop) };
            if let Some((w, k)) = inspect(h) {
                d.wins.push(w);
                d.known.push(k);
            }
            true.into()
        }
        self.wins.clear();
        self.known.clear();
        unsafe {
            self.front = GetForegroundWindow().0 as isize;
            _ = EnumWindows(Some(each), LPARAM(&raw mut *self as isize));
        }
    }

    /// Reads where the known windows are now. Cheap enough for every frame.
    /// Returns whether any moved, and whether the list is out of date.
    pub fn follow(&mut self) -> (bool, bool) {
        let mut moved = false;
        let mut stale = unsafe { GetForegroundWindow().0 as isize } != self.front;
        for (w, k) in self.wins.iter_mut().zip(&self.known) {
            let (h, mut r) = (hwnd(w.id), RECT::default());
            unsafe {
                if GetWindowRect(h, &mut r).is_err() || IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() || IsZoomed(h).as_bool() != k.zoomed {
                    stale = true;
                    continue;
                }
            }
            let r = rect(r);
            let now = Rect { l: r.l + k.trim.l, t: r.t + k.trim.t, r: r.r + k.trim.r, b: r.b + k.trim.b };
            moved |= now != w.rect;
            w.rect = now;
        }
        (moved, stale)
    }

    pub fn view(&self, m: &Monitor, cfg: &Settings) -> View {
        let mut v = View { full: false, covered: false, wins: vec![] };
        for (i, w) in self.wins.iter().enumerate().filter(|(_, w)| w.rect.meets(&m.area)) {
            let k = &self.known[i];
            // Helpers as big as the screen are see-through layers, such as the one behind Alt+Tab.
            if k.popup && w.rect.covers(&m.work) {
                continue;
            }
            let full = w.rect.covers(&m.area) && !(k.zoomed && k.caption);
            // A normal window in front of a game means the user is not just playing. A call or clock that always stays on top does not.
            v.full |= full && v.wins.iter().all(|&f| self.known[f].topmost);
            v.covered = full || k.zoomed && w.rect.covers(&m.work);
            if v.covered && cfg.maximized as u8 == 1 {
                // Full snow: treat the maximized window like the wallpaper.
                v.covered = false;
                break;
            }
            v.wins.push(i);
            if v.covered || v.wins.len() == MAX_WINS {
                break;
            }
        }
        v
    }
}

/// Decides whether a top-level window is one the user would call an open window.
fn inspect(h: HWND) -> Option<(Win, Known)> {
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return None;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        let has = |s: WINDOW_EX_STYLE| ex & s != WINDOW_EX_STYLE(0);
        let mut name = [0u16; 64];
        let n = GetClassNameW(h, &mut name) as usize;
        let name = String::from_utf16_lossy(&name[..n]);
        let helper = has(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) && !has(WS_EX_APPWINDOW);
        let popup = helper && has(WS_EX_TOPMOST) || name == "#32768";
        // Click-through windows are overlays like this one. Helpers that are not on top are widgets on the desktop.
        if has(WS_EX_TRANSPARENT) || helper && !popup {
            return None;
        }
        // Faded out completely
        let (mut alpha, mut flags) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        if has(WS_EX_LAYERED) && GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut flags)).is_ok() && flags.contains(LWA_ALPHA) && alpha == 0 {
            return None;
        }
        // Cloaked: on another virtual desktop, or a suspended store app.
        let mut cloaked = 0u32;
        _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        if cloaked != 0 {
            return None;
        }
        const NOT_WINDOWS: [&str; 6] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow"];
        if NOT_WINDOWS.contains(&name.as_str()) {
            return None;
        }
        let mut outer = RECT::default();
        GetWindowRect(h, &mut outer).ok()?;
        let mut seen = outer;
        _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), size_of::<RECT>() as u32);
        let (o, s) = (rect(outer), rect(seen));
        if s.width() < 40.0 || s.b - s.t < 20.0 {
            return None;
        }
        let zoomed = IsZoomed(h).as_bool();
        let caption = GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        let trim = Rect { l: s.l - o.l, t: s.t - o.t, r: s.r - o.r, b: s.b - o.b };
        Some((Win { id: h.0 as isize, rect: s, ledge: !zoomed && !popup, solid: false, pile: None }, Known { trim, zoomed, caption, topmost: has(WS_EX_TOPMOST), popup }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_windows_mean_for_the_snow() {
        let r = |l, t, r, b| Rect { l, t, r, b };
        let m = Monitor { area: r(0.0, 0.0, 1920.0, 1080.0), work: r(0.0, 0.0, 1920.0, 1040.0), main: true, hz: 60.0 };
        let small = r(300.0, 200.0, 900.0, 700.0);
        // Its place, then: maximized, title bar, always on top, menu
        let see = |maximized: f32, all: &[(Rect, [bool; 4])]| {
            let mut d = Desktop::default();
            for &(rect, [zoomed, caption, topmost, popup]) in all {
                d.wins.push(Win { id: 1, rect, ledge: true, solid: false, pile: None });
                d.known.push(Known { trim: r(0.0, 0.0, 0.0, 0.0), zoomed, caption, topmost, popup });
            }
            let v = d.view(&m, &Settings { maximized, ..Default::default() });
            (v.full, v.covered, v.wins.len())
        };
        let (game, plain, call) = ((m.area, [false; 4]), (small, [false, true, false, false]), (small, [false, true, true, false]));
        let big = (r(0.0, 0.0, 1920.0, 1040.0), [true, true, false, false]);
        assert_eq!(see(0.0, &[game, plain]), (true, true, 1), "a game hides the snow");
        assert_eq!(see(0.0, &[call, game]), (true, true, 2), "and so it does behind a call that stays on top");
        assert_eq!(see(0.0, &[plain, game]), (false, true, 2), "a normal window in front means nobody is playing");
        assert_eq!(see(0.0, &[big, plain]), (false, true, 1), "a maximized window is no game");
        assert_eq!(see(1.0, &[plain, big, plain]), (false, false, 1), "full snow over a maximized window");
        assert_eq!(see(0.0, &[(m.area, [false, false, true, true]), plain]), (false, false, 1), "the layer behind Alt+Tab is nothing");
    }
}
