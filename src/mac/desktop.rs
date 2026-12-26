//! Finds the monitors and the open windows, and keeps up with windows as they move. Needs no permission from the user.
//! All places are in px of the main monitor, counted from its top left corner.

use crate::settings::Settings;
use crate::snow::{Rect, Win, on};
use crate::stage::{MAX_WINS, SHARED};
use dispatch2::run_on_main;
use objc2_app_kit::NSScreen;
use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect};
use objc2_core_graphics::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CStr, c_void};
use std::ptr::NonNull;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct Monitor {
    pub area: Rect,
    /// Without the menu bar and the Dock
    pub work: Rect,
    /// What a window in full screen fills: all but the strip beside the camera, on Macs that have one
    full: Rect,
    pub main: bool,
    pub hz: f32,
}

fn rect(r: CGRect, scale: f32) -> Rect {
    let [l, t, w, h] = [r.origin.x, r.origin.y, r.size.width, r.size.height].map(|v| v as f32 * scale);
    Rect { l, t, r: l + w, b: t + h }
}

pub fn monitors() -> Vec<Monitor> {
    let scale = scale();
    run_on_main(|mtm| {
        let screens = NSScreen::screens(mtm);
        let high = screens.iter().next().map_or(0.0, |s| s.frame().size.height);
        // AppKit counts upwards from the bottom of the main monitor, which is always the first.
        let turned = |r: CGRect| rect(CGRect::new(CGPoint::new(r.origin.x, high - r.origin.y - r.size.height), r.size), scale);
        let monitor = |(i, s): (usize, objc2::rc::Retained<NSScreen>)| {
            let area = turned(s.frame());
            let full = Rect { t: area.t + s.safeAreaInsets().top as f32 * scale, ..area };
            Monitor { area, work: turned(s.visibleFrame()), full, main: i == 0, hz: s.maximumFramesPerSecond().max(1) as f32 }
        };
        screens.iter().enumerate().map(monitor).collect()
    })
}

/// How many px the main monitor has for each point: 2 on Retina displays.
pub fn scale() -> f32 {
    let mode = CGDisplayCopyDisplayMode(CGMainDisplayID());
    let (px, points) = (CGDisplayMode::pixel_width(mode.as_deref()), CGDisplayMode::width(mode.as_deref()));
    let scale = if points == 0 { 1.0 } else { px as f32 / points as f32 };
    SCALE.set(scale);
    scale
}

// What `scale` said last. Asking macOS again for every cursor and every window would cost more than all the snow.
thread_local!(static SCALE: Cell<f32> = const { Cell::new(1.0) });

pub fn cursor() -> [f32; 2] {
    let at = CGEvent::location(CGEvent::new(None).as_deref());
    [at.x, at.y].map(|v| v as f32 * SCALE.get())
}

/// When the user last went to another space. app.rs keeps it up to date.
pub static MOVED: Mutex<Option<Instant>> = Mutex::new(None);
/// How far apart the news of that and of the windows that left with it can come
const SOON: Duration = Duration::from_millis(1000);

/// A window that left the list
struct Gone {
    wid: u32,
    when: Instant,
    /// It is only on another space.
    elsewhere: bool,
}

thread_local!(static GONE: RefCell<HashMap<isize, Gone>> = RefCell::default());

/// Closed, minimized or hidden, as opposed to being on another space.
pub fn dropped(id: isize) -> bool {
    GONE.with_borrow_mut(|all| {
        let Some(g) = all.get_mut(&id) else { return true };
        // Closed windows are nowhere to be found. The others are, but macOS does not say why they are out of sight.
        if describe(g.wid).is_none() {
            return true;
        }
        g.elsewhere |= MOVED.lock().unwrap().is_some_and(|t| t.max(g.when) - t.min(g.when) < SOON);
        !g.elsewhere && g.when.elapsed() > SOON
    })
}

type Facts = CFDictionary<CFString, CFType>;

fn facts(all: Option<CFRetained<CFArray>>) -> Option<CFRetained<CFArray<Facts>>> {
    // Both functions that are asked for lists promise dictionaries of this kind.
    all.map(|all| unsafe { CFRetained::cast_unchecked(all) })
}

fn describe(wid: u32) -> Option<CFRetained<Facts>> {
    // The list holds the bare numbers where other lists hold pointers.
    let mut one = [wid as usize as *const c_void];
    let ask = unsafe { CFArray::new(None, one.as_mut_ptr(), 1, std::ptr::null()) }?;
    facts(unsafe { CGWindowListCreateDescriptionFromArray(Some(&ask)) })?.iter().next()
}

/// Extra facts about a window, kept in step with `Desktop::wins`.
struct Known {
    wid: u32,
    pid: i32,
    /// Always in front of normal windows
    topmost: bool,
    /// The monitor it is on, if this is the Dock
    dock: Option<Rect>,
}

/// In full screen, the Dock only comes when the mouse calls it. macOS does not tell when it slides off again, so snow on it would be left hanging in the air.
/// shortcut: a window pulled down behind the Dock from the very top of the screen counts as full screen too, ask for the kind of space if that ever matters.
fn visiting(all: &[(Rect, Known)], scale: f32) -> bool {
    let fills = |m: Rect| all.iter().any(|(r, k)| !k.topmost && r.meets(&m) && r.t < m.t + 40.0 * scale && r.b >= m.b);
    all.iter().find_map(|(_, k)| k.dock).is_some_and(fills)
}

#[derive(Default)]
pub struct Desktop {
    /// Front to back
    pub wins: Vec<Win>,
    known: Vec<Known>,
    /// The last number given to a window
    last: isize,
    /// When `follow` last looked, and when it last saw a window move
    looked: Option<Instant>,
    moving: Option<Instant>,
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
    /// Lists all windows again.
    pub fn scan(&mut self) {
        self.looked = Some(Instant::now());
        let (old, old_known) = (std::mem::take(&mut self.wins), std::mem::take(&mut self.known));
        let new = list();
        let visiting = visiting(&new, SCALE.get());
        GONE.with_borrow_mut(|gone| {
            let mut left: Vec<(Win, Known)> = old.into_iter().zip(old_known).collect();
            // First those that stayed, so that what is left over really left.
            let mut ids: Vec<Option<isize>> = new.iter().map(|(_, k)| left.iter().position(|(_, o)| o.wid == k.wid).map(|i| left.swap_remove(i).0.id)).collect();
            for ((rect, k), id) in new.iter().zip(&mut ids).filter(|(_, id)| id.is_none()) {
                let back = gone.iter().find(|(_, g)| g.wid == k.wid).map(|(&id, _)| id);
                // Another tab of the same window is a window of its own, which takes the place of the last one.
                let tab = || left.iter().position(|(w, o)| o.pid == k.pid && w.rect == *rect).map(|i| left.swap_remove(i).0.id);
                *id = back.inspect(|id| _ = gone.remove(id)).or_else(tab);
            }
            // Nobody has to find out why the Dock left: its snow falls at once.
            gone.extend(left.into_iter().filter(|(_, k)| k.dock.is_none()).map(|(w, k)| (w.id, Gone { wid: k.wid, when: Instant::now(), elsewhere: false })));
            for ((rect, k), id) in new.into_iter().zip(ids) {
                let id = id.unwrap_or_else(|| {
                    self.last += 1;
                    self.last
                });
                self.wins.push(Win { id, rect, ledge: k.dock.is_none() || !visiting, solid: k.dock.is_some(), pile: None });
                self.known.push(k);
            }
        });
    }

    /// Reads where the known windows are now. Returns whether any moved, and whether the list is out of date.
    pub fn follow(&mut self) -> (bool, bool) {
        // Asking macOS is slow, so every frame gets a new answer only while a window moves or could be dragged.
        let recent = |t: Option<Instant>, ms| t.is_some_and(|t| t.elapsed() < Duration::from_millis(ms));
        let held = CGEventSource::button_state(CGEventSourceStateID::CombinedSessionState, CGMouseButton::Left);
        if !held && !recent(self.moving, 500) && recent(self.looked, 90) {
            return (false, false);
        }
        self.looked = Some(Instant::now());
        let now = list();
        if now.len() != self.known.len() || now.iter().zip(&self.known).any(|((_, new), old)| new.wid != old.wid) {
            return (false, true);
        }
        let mut moved = false;
        for (w, (rect, _)) in self.wins.iter_mut().zip(now) {
            moved |= w.rect != rect;
            w.rect = rect;
        }
        if moved {
            self.moving = self.looked;
        }
        (moved, false)
    }

    pub fn view(&self, m: &Monitor, cfg: &Settings) -> View {
        self.look(m, cfg, watching)
    }

    fn look(&self, m: &Monitor, cfg: &Settings, watching: fn() -> bool) -> View {
        let mut v = View { full: false, covered: false, wins: vec![] };
        for (i, w) in self.wins.iter().enumerate().filter(|(_, w)| w.rect.meets(&m.area)) {
            // Whatever floats in front of a whole screen is a see-through layer, or there would be nothing to float in front of.
            if self.known[i].topmost && w.rect.covers(&m.work) {
                continue;
            }
            // A normal window in front of a game means the user is not just playing. A call that always stays on top does not.
            v.full |= w.rect.covers(&m.full) && v.wins.iter().all(|&f| self.known[f].topmost) && watching();
            v.covered = w.rect.covers(&m.work);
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

/// Is something keeping the display on? Videos and games do, but not the many other apps that are used in full screen on a Mac.
fn watching() -> bool {
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPMCopyAssertionsStatus(out: *mut *mut CFDictionary<CFString, CFNumber>) -> i32;
    }
    let mut all = std::ptr::null_mut();
    unsafe { IOPMCopyAssertionsStatus(&mut all) };
    let Some(all) = NonNull::new(all).map(|all| unsafe { CFRetained::from_raw(all) }) else { return false };
    all.get(&CFString::from_static_str("PreventUserIdleDisplaySleep")).and_then(|n| n.as_i32()).unwrap_or(0) > 0
}

/// Where the Dock is, if snow is to lie on it. macOS has no official way to ask; without an answer the snow falls past it.
fn dock() -> Option<CGRect> {
    if on(SHARED.cfg.lock().unwrap().floor) {
        return None;
    }
    unsafe {
        let ask = |name: &CStr| NonNull::new(libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()));
        let place: extern "C" fn(&mut CGRect) = std::mem::transmute(ask(c"CoreDockGetRect")?);
        let hides: extern "C" fn() -> u8 = std::mem::transmute(ask(c"CoreDockGetAutoHideEnabled")?);
        let mut r = CGRect::ZERO;
        place(&mut r);
        // At the bottom of the screen, the first two points are a gap above it.
        if r.size.width > r.size.height {
            r.origin.y += 2.0;
            r.size.height -= 2.0;
        }
        (hides() == 0 && r.size.width > 0.0).then_some(r)
    }
}

/// Every window the user would call an open window, and the Dock, front to back.
fn list() -> Vec<(Rect, Known)> {
    let scale = SCALE.get();
    let what = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(all) = facts(CGWindowListCopyWindowInfo(what, 0)) else { return vec![] };
    let front = CGWindowLevelForKey(CGWindowLevelKey::DockWindowLevelKey);
    let mut dock = dock();
    let one = |d: CFRetained<Facts>| {
        let number = |key: &CFString| d.get(key)?.downcast_ref::<CFNumber>()?.as_f64();
        unsafe {
            let level = number(kCGWindowLayer)? as i32;
            let mut r = CGRect::ZERO;
            CGRectMakeWithDictionaryRepresentation(d.get(kCGWindowBounds)?.downcast_ref::<CFDictionary>(), &mut r);
            let whole = rect(r, scale);
            if level == front {
                // The Dock is a see-through window over a whole monitor. In full screen it is not there.
                r = dock.take_if(|d| rect(r, 1.0).covers(&rect(*d, 1.0)))?;
            } else if !(0..front - 1).contains(&level) || number(kCGWindowAlpha)? == 0.0 {
                // The snow itself, and all that lies in front of it, such as menus
                return None;
            }
            let big = r.size.width >= 40.0 && r.size.height >= 20.0;
            big.then_some((rect(r, scale), Known { wid: number(kCGWindowNumber)? as u32, pid: number(kCGWindowOwnerPID)? as i32, topmost: level > 0, dock: (level == front).then_some(whole) }))
        }
    };
    all.iter().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_windows_mean_for_the_snow() {
        let r = |l, t, r, b| Rect { l, t, r, b };
        let m = Monitor { area: r(0.0, 0.0, 1440.0, 900.0), work: r(0.0, 37.0, 1440.0, 830.0), full: r(0.0, 32.0, 1440.0, 900.0), main: true, hz: 60.0 };
        // Its place, and whether it is always on top
        let see = |maximized: f32, watching, all: &[(Rect, bool)]| {
            let mut d = Desktop::default();
            for &(rect, topmost) in all {
                d.wins.push(Win { id: 1, rect, ledge: true, solid: false, pile: None });
                d.known.push(Known { wid: 1, pid: 1, topmost, dock: None });
            }
            let v = d.look(&m, &Settings { maximized, ..Default::default() }, watching);
            (v.full, v.covered, v.wins.len())
        };
        let video: fn() -> bool = || true;
        let text: fn() -> bool = || false;
        let small = r(300.0, 200.0, 900.0, 700.0);
        let (whole, plain, call) = ((m.full, false), (small, false), (small, true));
        let big = (m.work, false);
        assert_eq!(see(0.0, video, &[whole, plain]), (true, true, 1), "a video hides the snow");
        assert_eq!(see(0.0, text, &[whole, plain]), (false, true, 1), "another app in full screen does not");
        assert_eq!(see(0.0, video, &[call, whole]), (true, true, 2), "a call that stays on top changes nothing");
        assert_eq!(see(0.0, video, &[plain, whole]), (false, true, 2), "a normal window in front means nobody is watching");
        assert_eq!(see(0.0, video, &[big, plain]), (false, true, 1), "a maximized window is no video");
        assert_eq!(see(1.0, video, &[plain, big, plain]), (false, false, 1), "full snow over a maximized window");
        assert_eq!(see(0.0, video, &[(m.area, true), plain]), (false, false, 1), "a layer over everything is nothing");

        let visits = |rect| {
            let known = |topmost, dock| Known { wid: 1, pid: 1, topmost, dock };
            visiting(&[(r(28.0, 849.0, 1412.0, 900.0), known(true, Some(m.area))), (rect, known(false, None))], 1.0)
        };
        assert!(visits(m.area) && visits(m.full), "the Dock visits an app in full screen");
        assert!(visits(r(0.0, 0.0, 715.0, 900.0)), "or two that share the screen");
        assert!(!visits(m.work) && !visits(small) && !visits(r(300.0, 200.0, 900.0, 950.0)), "it stays on the desktop, whatever is open there");
    }
}
