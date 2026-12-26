//! The part around the snow: the menu window, the icon in the menu bar, starting and stopping.

use super::desktop;
use crate::art::{self, H, W};
use crate::panel::{Act, Key, Panel};
use crate::settings::{self, Settings};
use crate::stage::{self, SHARED};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::*;
use objc2_foundation::*;
use objc2_quartz_core::kCAFilterNearest;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Instant, SystemTime};
use std::{fs, io, thread};

struct App {
    window: Retained<Window>,
    helper: Retained<Helper>,
    _icon: Retained<NSStatusItem>,
    panel: Panel,
    /// Screen pixels per menu pixel
    zoom: f32,
    /// The menu at a size that is no whole multiple of its own
    resized: Vec<u32>,
    /// The zoom was changed with the mouse button down and follows when it is up
    due: bool,
    /// Has the window been given its place yet?
    placed: bool,
    wheel: f64,
    /// Goes off once a second while the menu is open
    timer: Option<Retained<NSTimer>>,
    /// When the readout was last worked out, the frames drawn by then and the processor time used
    seen: (Instant, u32, f64),
    /// What the settings file holds, as far as we know
    saved: Settings,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

/// macOS can call back from inside a call made below. Such a call finds the app busy and does nothing.
fn app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

impl App {
    /// Hands changed settings to the snow thread and repaints.
    fn publish(&mut self) {
        let new = &self.panel.cfg;
        let mut live = SHARED.cfg.lock().unwrap();
        if *live != *new {
            let resized = live.menu_zoom != new.menu_zoom;
            *live = new.clone();
            drop(live);
            SHARED.version.fetch_add(1, Relaxed);
            if resized {
                // Not under a cursor that holds the slider: it would run away from it.
                if NSEvent::pressedMouseButtons() & 1 != 0 {
                    self.due = true;
                } else {
                    self.place();
                }
            }
        }
        SHARED.paused.store(!self.panel.shown, Relaxed);
        self.repaint();
    }

    fn repaint(&self) {
        if let Some(v) = self.window.contentView() {
            v.setNeedsDisplay(true);
        }
    }

    fn save(&mut self) {
        // Above all, the factory settings must not replace a file that could not be read.
        if self.panel.cfg == self.saved {
            return;
        }
        match self.panel.cfg.save("settings") {
            Ok(()) => self.saved = self.panel.cfg.clone(),
            Err(e) => self.panel.fail("Could not save your settings", e),
        }
    }

    /// Works out the zoom that was asked for, or else the biggest at which the whole menu fits on the screen, and sees to it that
    /// the window is big enough for it. The first time, the window goes back to where it was left, or else into the middle.
    fn place(&mut self) {
        let w = &self.window;
        let first = !std::mem::replace(&mut self.placed, true);
        let known = first && w.setFrameUsingName(ns_string!("menu"));
        let Some(screen) = w.screen().or_else(|| NSScreen::mainScreen(w.mtm())) else { return };
        let (room, scale) = (screen.visibleFrame(), screen.backingScaleFactor());
        let fits = (room.size.width / W as f64).min(room.size.height / H as f64);
        let zoom = (self.panel.cfg.menu_zoom as f64 / 100.0).min(fits);
        self.zoom = (zoom * scale) as f32;
        let least = NSSize::new((W as f64 * zoom).ceil(), (H as f64 * zoom).ceil());
        w.setContentMinSize(least);
        let mut r = w.frame();
        if r.size.width < least.width || r.size.height < least.height {
            // The upper left corner stays, unless the window would stick out.
            let top = r.origin.y + r.size.height;
            r.size = NSSize::new(r.size.width.max(least.width), r.size.height.max(least.height));
            r.origin.x = r.origin.x.min(room.origin.x + room.size.width - r.size.width).max(room.origin.x);
            r.origin.y = (top - r.size.height).max(room.origin.y);
            w.setFrame_display(r, false);
        }
        if first {
            if !known {
                w.center();
            }
            // From now on macOS remembers where the window was left.
            w.setFrameAutosaveName(ns_string!("menu"));
        }
        self.repaint();
    }

    /// Arranges the menu for the window as it is now. Returns the size of its picture and that of the window in px of the screen.
    fn view(&mut self) -> ((i32, i32), (i32, i32)) {
        let (size, scale) = (self.window.frame().size, self.window.backingScaleFactor());
        let shown = [size.width, size.height].map(|v| ((v * scale).round() as i32).max(1));
        self.panel.zoomed = self.window.isZoomed();
        let [w, h] = shown.map(|px| (px as f32 / self.zoom).round() as i32);
        self.panel.fit(w, h);
        (self.panel.size(), (shown[0], shown[1]))
    }

    /// The menu px under the cursor
    fn spot(&mut self, e: &NSEvent) -> (f32, f32) {
        let ((w, h), _) = self.view();
        let (at, size) = (e.locationInWindow(), self.window.frame().size);
        ((at.x / size.width * w as f64) as f32, ((1.0 - at.y / size.height) * h as f64) as f32)
    }

    fn paint(&mut self, view: &NSView) {
        let (picture, (w, h)) = self.view();
        let pixels = self.panel.draw();
        // macOS repeats pixels well. Between whole multiples that would make some wider than others.
        let zoom = w / picture.0;
        let image = if (picture.0 * zoom, picture.1 * zoom) == (w, h) {
            image(pixels, picture.0)
        } else {
            art::resize(pixels, (picture.0 as usize, picture.1 as usize), w as usize, h as usize, &mut self.resized);
            image(&self.resized, w)
        };
        if let Some(layer) = view.layer() {
            layer.setMagnificationFilter(unsafe { kCAFilterNearest });
            unsafe { layer.setContents(image.as_deref().map(AsRef::as_ref)) };
        }
    }

    /// Once a second while the menu is open
    fn readout(&mut self) {
        let (now, frames, (busy, memory)) = (Instant::now(), SHARED.frames.load(Relaxed), used());
        let (then, old_frames, old_busy) = std::mem::replace(&mut self.seen, (now, frames, busy));
        let secs = (now - then).as_secs_f64();
        let cores = thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        if secs > 0.2 {
            self.panel.stats = [
                format!("{:.0}", frames.wrapping_sub(old_frames) as f64 / secs),
                format!("{:.1}%", (busy - old_busy) / secs / cores * 100.0),
                format!("{} MB", memory >> 20),
            ];
        }
        self.save();
        self.repaint();
    }
}

/// A picture `wide` px wide out of 0x00RRGGBB
fn image(pixels: &[u32], wide: i32) -> Option<CFRetained<CGImage>> {
    let (wide, bytes) = (wide as usize, unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast(), size_of_val(pixels)) });
    let data = CGDataProvider::with_cf_data(Some(&CFData::from_bytes(bytes)));
    let colors = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
    let order = CGBitmapInfo(CGImageAlphaInfo::NoneSkipFirst.0 | CGImageByteOrderInfo::Order32Little.0);
    unsafe { CGImage::new(wide, pixels.len() / wide, 8, 32, wide * 4, colors.as_deref(), order, data.as_deref(), std::ptr::null(), false, CGColorRenderingIntent::RenderingIntentDefault) }
}

/// Seconds of processor time this app has used so far, and how many bytes of memory it uses now, the way Activity Monitor counts.
fn used() -> (f64, u64) {
    unsafe {
        let (mut time, mut more): (libc::rusage, libc::rusage_info_v2) = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut time);
        libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V2, (&raw mut more).cast());
        let secs = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
        (secs(time.ru_utime) + secs(time.ru_stime), more.ri_phys_footprint)
    }
}

/// From before the app was renamed. It stays, so that autostart and the place of the menu are kept.
const NAME: &str = "local.snow-window";

/// macOS starts whatever is described in this folder when the user logs in.
fn agent() -> io::Result<PathBuf> {
    let home = std::env::home_dir().ok_or(io::ErrorKind::NotFound)?;
    Ok(home.join("Library/LaunchAgents").join(NAME).with_added_extension("plist"))
}

fn autostart() -> bool {
    agent().is_ok_and(|a| a.exists())
}

fn set_autostart(on: bool) -> io::Result<()> {
    let agent = agent()?;
    if !on {
        return fs::remove_file(agent);
    }
    let me = std::env::current_exe()?.display().to_string().replace('&', "&amp;").replace('<', "&lt;");
    fs::create_dir_all(agent.parent().unwrap())?;
    fs::write(
        agent,
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key><string>{NAME}</string>
	<key>ProgramArguments</key><array><string>{me}</string><string>--quiet</string></array>
	<key>RunAtLoad</key><true/>
	<key>ProcessType</key><string>Interactive</string>
	<key>LimitLoadToSessionType</key><string>Aqua</string>
</dict>
</plist>
"#
        ),
    )
}

fn open_menu() {
    app(|a| {
        a.place();
        a.panel.autostart = autostart();
        a.seen = (Instant::now(), SHARED.frames.load(Relaxed), used().0);
        if a.timer.is_none() {
            a.timer = Some(unsafe { NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(1.0, &a.helper, sel!(second:), None, true) });
        }
        a.window.clone()
    })
    .inspect(|w| {
        #[allow(deprecated, reason = "the new way leaves the menu behind the app that is in front")]
        NSApplication::sharedApplication(w.mtm()).activateIgnoringOtherApps(true);
        w.makeKeyAndOrderFront(None);
    });
}

fn close_menu() {
    app(|a| {
        a.save();
        if let Some(t) = a.timer.take() {
            t.invalidate();
        }
        a.panel.rest();
        a.resized = Vec::new();
        a.window.clone()
    })
    .inspect(|w| {
        w.orderOut(None);
        if let Some(layer) = w.contentView().and_then(|v| v.layer()) {
            unsafe { layer.setContents(None) };
        }
    });
}

fn point(e: &NSEvent) {
    app(|a| {
        let (x, y) = a.spot(e);
        if a.panel.point(x, y) {
            a.publish();
        }
    });
}

/// Carries out what a click or key in the menu asked for.
fn finish(act: Option<Act>) {
    let window = app(|a| {
        match act {
            Some(Act::NewShapes) => {
                SHARED.seed.fetch_add(1, Relaxed);
                SHARED.version.fetch_add(1, Relaxed);
            }
            Some(Act::Clear) => SHARED.clear.store(true, Relaxed),
            Some(Act::Autostart(on)) => {
                if let Err(e) = set_autostart(on) {
                    a.panel.fail("macOS did not allow that", e);
                }
                a.panel.autostart = autostart();
            }
            _ => {}
        }
        a.publish();
        a.window.clone()
    });
    let Some(window) = window else { return };
    match act {
        Some(Act::Close) => close_menu(),
        Some(Act::Quit) => NSApplication::sharedApplication(window.mtm()).terminate(None),
        Some(Act::Minimize) => window.miniaturize(None),
        _ => {}
    }
}

define_class!(
    // A window without a frame cannot take the keyboard unless it says so.
    #[unsafe(super(NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Window;

    impl Window {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            true
        }
    }
);

define_class!(
    // The menu as macOS sees it. What is where, and what it does, is up to panel.rs.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Book;

    impl Book {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            app(|a| a.paint(self));
        }

        #[unsafe(method(viewDidChangeBackingProperties))]
        fn moved_to_another_screen(&self) {
            app(|a| if a.placed { a.place() });
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, e: &NSEvent) {
            point(e);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, e: &NSEvent) {
            point(e);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _: &NSEvent) {
            app(|a| {
                a.panel.leave();
                a.repaint();
            });
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, e: &NSEvent) {
            let Some((act, drags, maximizes, window)) = app(|a| {
                let (x, y) = a.spot(e);
                (a.panel.press(x, y), a.panel.drags(x, y), a.panel.maximizes(x, y), a.window.clone())
            }) else { return };
            if maximizes || drags && e.clickCount() == 2 {
                window.zoom(None);
            } else if drags {
                window.performWindowDragWithEvent(e);
            }
            finish(act);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _: &NSEvent) {
            app(|a| {
                a.panel.release();
                if std::mem::take(&mut a.due) {
                    a.place();
                }
                a.publish();
            });
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, e: &NSEvent) {
            app(|a| {
                let (x, y) = a.spot(e);
                a.panel.right_click(x, y);
                a.publish();
            });
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, e: &NSEvent) {
            app(|a| {
                // Trackpads send many small moves, in points; they add up to whole steps.
                a.wheel += e.scrollingDeltaY() / if e.hasPreciseScrollingDeltas() { 30.0 } else { 1.0 };
                let turns = a.wheel.trunc();
                a.wheel -= turns;
                if turns != 0.0 {
                    let (x, y) = a.spot(e);
                    a.panel.wheel(x, y, turns as f32);
                    a.publish();
                }
            });
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, e: &NSEvent) {
            let held = |k: NSEventModifierFlags| e.modifierFlags().contains(k);
            let letter = e.charactersIgnoringModifiers().and_then(|s| s.to_string().chars().next());
            if held(NSEventModifierFlags::Command) {
                return finish(match letter {
                    Some('w') => Some(Act::Close),
                    Some('m') => Some(Act::Minimize),
                    Some('q') => Some(Act::Quit),
                    _ => None,
                });
            }
            let shift = held(NSEventModifierFlags::Shift);
            let far = if shift { 10.0 } else { 1.0 };
            let key = match e.keyCode() {
                126 => Key::Up,
                125 => Key::Down,
                123 => Key::Side(-far),
                124 => Key::Side(far),
                115 => Key::Home,
                119 => Key::End,
                48 => Key::Page(if shift { -1 } else { 1 }),
                116 => Key::Page(-1),
                121 => Key::Page(1),
                // Return, Enter and the space bar
                36 | 76 | 49 => Key::Enter,
                117 => Key::Reset,
                51 => Key::Erase,
                53 => Key::Escape,
                _ => match letter.filter(char::is_ascii_graphic) {
                    Some(c) => Key::Char(c),
                    None => return,
                },
            };
            finish(app(|a| a.panel.key(key)).flatten());
        }
    }
);

define_class!(
    // Takes news from macOS and clicks in the menu bar.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Helper;

    unsafe impl NSObjectProtocol for Helper {}

    unsafe impl NSApplicationDelegate for Helper {
        // The app was started again while it runs.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _: &NSApplication, _: bool) -> bool {
            open_menu();
            false
        }

        // Monitors were added, removed or resized, or the Dock moved.
        #[unsafe(method(applicationDidChangeScreenParameters:))]
        fn screens_changed(&self, _: &NSNotification) {
            SHARED.layout.store(true, Relaxed);
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _: &NSNotification) {
            app(App::save);
            // Ends right here. The usual way would take things apart that the snow thread is still using.
            unsafe { libc::_exit(0) };
        }
    }

    unsafe impl NSMenuDelegate for Helper {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_opens(&self, menu: &NSMenu) {
            let Some((pixels, shown)) = app(|a| (a.panel.cfg.pixels as isize, a.panel.shown)) else { return };
            for item in menu.itemArray() {
                let on = item.tag() == 10 + pixels || item.tag() == 3 && shown;
                item.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
            }
        }
    }

    impl Helper {
        #[unsafe(method(pick:))]
        fn pick(&self, item: &NSMenuItem) {
            let tag = item.tag();
            match tag {
                1 => open_menu(),
                3 => _ = app(|a| a.panel.shown = !a.panel.shown),
                10..=12 => _ = app(|a| a.panel.cfg.pixels = (tag - 10) as f32),
                _ => {}
            }
            finish(match tag { 4 => Some(Act::Clear), 5 => Some(Act::Quit), _ => None });
            app(App::save);
        }

        #[unsafe(method(second:))]
        fn second(&self, _: &NSTimer) {
            app(App::readout);
        }

        #[unsafe(method(news:))]
        fn news(&self, n: &NSNotification) {
            // Bit 0 while the Mac is locked, bit 1 while the displays are off, bit 2 while another user is at work
            let away = |bit: u32, on: bool| _ = if on { SHARED.away.fetch_or(bit, Relaxed) } else { SHARED.away.fetch_and(!bit, Relaxed) };
            match n.name().to_string().as_str() {
                "com.apple.screenIsLocked" => away(1, true),
                "com.apple.screenIsUnlocked" => away(1, false),
                "NSWorkspaceScreensDidSleepNotification" => away(2, true),
                "NSWorkspaceScreensDidWakeNotification" => away(2, false),
                "NSWorkspaceSessionDidResignActiveNotification" => away(4, true),
                "NSWorkspaceSessionDidBecomeActiveNotification" => away(4, false),
                _ => *desktop::MOVED.lock().unwrap() = Some(Instant::now()),
            }
        }
    }
);

/// The icon in the menu bar and the menu behind it.
fn icon(mtm: MainThreadMarker, helper: &Helper) -> Retained<NSStatusItem> {
    let menu = NSMenu::new(mtm);
    for (tag, name) in [(1, "Customize\u{2026}"), (0, ""), (10, "Smooth snow"), (11, "8-bit snow"), (12, "24-bit snow"), (0, ""), (3, "Show snow"), (4, "Clear piles"), (0, ""), (5, "Quit")] {
        if tag == 0 {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            continue;
        }
        let item = unsafe { menu.addItemWithTitle_action_keyEquivalent(&NSString::from_str(name), Some(sel!(pick:)), ns_string!("")) };
        unsafe { item.setTarget(Some(helper)) };
        item.setTag(tag);
    }
    menu.setDelegate(Some(ProtocolObject::from_ref(helper)));
    let icon = NSStatusBar::systemStatusBar().statusItemWithLength(NSSquareStatusItemLength);
    if let Some(button) = icon.button(mtm) {
        button.setImage(NSImage::imageWithSystemSymbolName_accessibilityDescription(ns_string!("snowflake"), Some(ns_string!("Tiles Snow"))).as_deref());
    }
    icon.setMenu(Some(&menu));
    icon
}

pub fn run() {
    let quiet = std::env::args().any(|a| a == "--quiet");
    let mtm = MainThreadMarker::new().unwrap();
    settings::adopt(&settings::base());
    let cfg = Settings::load("settings").unwrap_or_default();
    *SHARED.cfg.lock().unwrap() = cfg.clone();
    // New random clumps every time
    SHARED.seed.store(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |t| t.as_millis() as u32), Relaxed);
    if autostart() {
        // The app may have been moved since.
        _ = set_autostart(true);
    }

    let me = NSApplication::sharedApplication(mtm);
    // Not in the Dock, only in the menu bar
    me.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let helper: Retained<Helper> = unsafe { msg_send![Helper::alloc(mtm), init] };
    me.setDelegate(Some(ProtocolObject::from_ref(&*helper)));
    let locks = NSDistributedNotificationCenter::defaultCenter();
    let work = NSWorkspace::sharedWorkspace().notificationCenter();
    unsafe {
        for name in [ns_string!("com.apple.screenIsLocked"), ns_string!("com.apple.screenIsUnlocked")] {
            locks.addObserver_selector_name_object(&helper, sel!(news:), Some(name), None);
        }
        for name in [
            NSWorkspaceScreensDidSleepNotification,
            NSWorkspaceScreensDidWakeNotification,
            NSWorkspaceSessionDidResignActiveNotification,
            NSWorkspaceSessionDidBecomeActiveNotification,
            NSWorkspaceActiveSpaceDidChangeNotification,
        ] {
            work.addObserver_selector_name_object(&helper, sel!(news:), Some(name), None);
        }
    }

    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::Resizable | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::Closable;
    let window: Retained<Window> = unsafe { msg_send![Window::alloc(mtm), initWithContentRect: NSRect::ZERO, styleMask: style, backing: NSBackingStoreType::Buffered, defer: true] };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(ns_string!("Tiles Snow"));
    window.setHasShadow(true);
    let book: Retained<Book> = unsafe { msg_send![Book::alloc(mtm), initWithFrame: NSRect::ZERO] };
    book.setWantsLayer(true);
    book.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::DuringViewResize);
    let what = NSTrackingAreaOptions::MouseMoved | NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
    let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, what, Some(&book), None) };
    book.addTrackingArea(&area);
    window.setContentView(Some(&book));
    window.makeFirstResponder(Some(&book));

    APP.set(Some(App {
        window,
        _icon: icon(mtm, &helper),
        helper,
        saved: cfg.clone(),
        panel: Panel::open(cfg),
        zoom: 1.0,
        resized: Vec::new(),
        due: false,
        placed: false,
        wheel: 0.0,
        timer: None,
        seen: (Instant::now(), 0, 0.0),
    }));
    if !quiet {
        open_menu();
    }
    thread::spawn(stage::run);
    me.run();
}
