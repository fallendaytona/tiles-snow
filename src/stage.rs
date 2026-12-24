//! The snow thread: watches the desktop, runs the physics and draws each monitor when it wants a frame.

use crate::audio::Ears;
use crate::desktop::{self, Desktop, Monitor};
use crate::gfx::{Frame, Gfx, MAX_PILES, MAX_WINS, Overlay};
use crate::settings::Settings;
use crate::snow::{INSET, Music, Rect, TICK, World, on};
use crate::sprites::{rgb, snap};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::{Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*};
use windows::core::{PCWSTR, Result, w};

/// What the menu and the snow thread tell each other.
#[derive(Default)]
pub struct Shared {
    pub cfg: Mutex<Settings>,
    /// Goes up with every change to `cfg` or `seed`
    pub version: AtomicU32,
    /// Picks the set of random clumps
    pub seed: AtomicU32,
    pub clear: AtomicBool,
    /// The user hid the snow
    pub paused: AtomicBool,
    /// Nobody can see the screen: bit 0 while Windows is locked, bit 1 while the displays are off
    pub away: AtomicU32,
    pub quit: AtomicBool,
    /// Set when monitors were added, removed or resized, or the taskbar moved
    pub layout: AtomicBool,
    /// Frames drawn so far, for the menu's readout
    pub frames: AtomicU32,
}

pub static SHARED: LazyLock<Shared> = LazyLock::new(Shared::default);

const CLASS: PCWSTR = w!("SnowWindowOverlay");

unsafe extern "system" fn overlay_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST { LRESULT(HTTRANSPARENT as isize) } else { unsafe { DefWindowProcW(h, msg, w, l) } }
}

pub fn run() {
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(overlay_proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
    }
    let cfg = SHARED.cfg.lock().unwrap().clone();
    let mut world = World::new(&cfg, SHARED.seed.load(Relaxed) as u64, desktop::scale());
    while !SHARED.quit.load(Relaxed) {
        // A driver update or reset throws away everything on the graphics card. Wait a moment, then build it again.
        if show(&mut world, cfg.clone()).is_err() {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

fn show(world: &mut World, mut cfg: Settings) -> Result<()> {
    let mut gfx = Gfx::new()?;
    let mut desk = Desktop::default();
    let mut monitors: Vec<Monitor> = vec![];
    let mut overlays: Vec<Overlay> = vec![];
    // Which overlays show something that changed
    let mut due: Vec<bool> = vec![];
    let mut fresh: Vec<bool> = vec![];
    let mut frame: Box<Frame> = Box::new(unsafe { std::mem::zeroed() });
    let (mut flakes, mut depths, mut sent) = (vec![], vec![], vec![]);
    let (mut version, mut seed) = (None, None);
    // When the last physics step was, how many times `play` runs before the next one, and how often it did
    let (mut last, mut steps, mut played) = (Instant::now(), 1, 1);
    let mut scanned: Option<Instant> = None;
    let mut dragged = last;
    // What `follow` said just before the last frame was drawn
    let mut followed = None;
    let mut ears: Option<Ears> = None;
    SHARED.layout.store(true, Relaxed);

    loop {
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        if SHARED.quit.load(Relaxed) {
            return Ok(());
        }
        let v = SHARED.version.load(Relaxed);
        if version != Some(v) {
            version = Some(v);
            let new = SHARED.cfg.lock().unwrap().clone();
            let new_seed = SHARED.seed.load(Relaxed);
            let shape = |s: &Settings| if on(s.pixels) { [s.pixels, s.px_size, s.clump_min, s.clump_max, s.rough, s.shade, s.px_light, s.px_dark] } else { [0.0; 8] };
            let redraw = seed != Some(new_seed) || shape(&new) != shape(&cfg);
            seed = Some(new_seed);
            if (new.monitors, new.floor, new.capture) != (cfg.monitors, cfg.floor, cfg.capture) {
                SHARED.layout.store(true, Relaxed);
            }
            cfg = new;
            world.apply(&cfg, new_seed as u64, redraw);
            if redraw {
                gfx.set_sprites(world.sprites())?;
            }
            scanned = None;
        }
        if SHARED.clear.swap(false, Relaxed) {
            world.clear_piles();
        }
        if SHARED.layout.swap(false, Relaxed) {
            let scale = desktop::scale();
            if scale != world.scale() {
                world.rescale(&cfg, scale);
            }
            monitors = desktop::monitors();
            monitors.retain(|m| m.main || !on(cfg.monitors));
            let floor = |m: &Monitor| if on(cfg.floor) { m.area.b } else { m.work.b };
            overlays.clear();
            for m in &monitors {
                let o = gfx.overlay(CLASS, Rect { b: floor(m), ..m.area })?;
                // Fails on Windows versions from before 2020, where the snow simply stays visible in captures.
                _ = unsafe { SetWindowDisplayAffinity(o.hwnd, if on(cfg.capture) { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
                overlays.push(o);
            }
            world.set_screens(&monitors.iter().map(|m| (m.area, floor(m))).collect::<Vec<_>>());
            world.screens.iter_mut().for_each(|s| s.hidden = true);
            due = vec![true; overlays.len()];
            fresh = vec![true; overlays.len()];
            scanned = None;
        }

        let now = Instant::now();
        // While no snow can be seen, there is nothing to watch or work out.
        let off = SHARED.paused.load(Relaxed) || SHARED.away.load(Relaxed) != 0;
        if off && world.screens.iter().all(|s| s.hidden) {
            ears = None;
            last = now;
            unsafe { MsgWaitForMultipleObjectsEx(None, 250, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
            continue;
        }
        let (moved, stale) = followed.take().unwrap_or_else(|| desk.follow());
        if moved {
            dragged = now;
            due.fill(true);
        }
        if stale || scanned.is_none_or(|t| now - t > Duration::from_millis(250)) {
            scanned = Some(now);
            if desktop::scale() != world.scale() {
                SHARED.layout.store(true, Relaxed);
            }
            desk.scan();
            world.attach(&mut desk.wins);
            for ((m, s), o) in monitors.iter().zip(&mut world.screens).zip(&overlays) {
                let v = desk.view(m, &cfg);
                let hide = off || v.full && on(cfg.fullscreen) || v.covered && cfg.maximized as u8 == 2;
                (s.wins, s.covered) = (v.wins, v.covered);
                if hide != s.hidden || stale && !hide {
                    s.hidden = hide;
                    // Hidden windows cost the compositor nothing, so games get the screen to themselves.
                    let how = if hide { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
                    _ = unsafe { SetWindowPos(o.hwnd, HWND_TOPMOST, 0, 0, 0, 0, how | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
                }
            }
            if stale {
                due.fill(true);
            }
        }

        let seen = world.screens.iter().any(|s| !s.hidden);
        if !world.dances(&cfg) {
            ears = None;
        } else if ears.is_none() {
            ears = Ears::new().ok();
        }
        let wanted: Vec<usize> = (0..overlays.len()).filter(|&i| due[i] && !world.screens[i].hidden).collect();
        let ready: Vec<HANDLE> = wanted.iter().map(|&i| overlays[i].ready).collect();
        let next = if played < steps { played as f32 / steps as f32 * TICK } else { TICK };
        let ms = if !seen { 250 } else { ((next - last.elapsed().as_secs_f32()).max(0.0) * 1000.0) as u32 + 1 };
        // Windows takes 63 at most. The limit also spares the program a panic message that names a folder of the PC it was built on.
        let woke = unsafe { MsgWaitForMultipleObjectsEx(Some(&ready[..ready.len().min(63)]), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        if woke == WAIT_FAILED {
            // Never expected, but without this the loop would run at full speed.
            return Err(windows::core::Error::from_win32());
        }
        // Worked out after the wait, so a frame never has to show a moment the physics has not reached.
        let mut late = last.elapsed().as_secs_f32();
        if !seen || late > 0.25 {
            (last, late) = (Instant::now(), 0.0);
        }
        if !seen {
            continue;
        }
        loop {
            let mut cursor = POINT::default();
            _ = unsafe { GetCursorPos(&mut cursor) };
            let cursor = [cursor.x as f32, cursor.y as f32];
            let part = TICK / steps as f32;
            if played == steps {
                if late < TICK {
                    break;
                }
                late -= TICK;
                last += Duration::from_secs_f32(TICK);
                let music = ears.as_mut().map_or(Music::default(), Ears::step);
                world.tick(&cfg, &mut desk.wins, &desktop::dropped, cursor, music);
                (steps, played) = (world.steps(), 0);
                continue;
            }
            if late < played as f32 * part {
                break;
            }
            world.play(&cfg, &desk.wins, cursor, part);
            played += 1;
            world.depths(&mut depths);
            // In most steps nothing lands and nothing slides.
            if depths != sent {
                gfx.set_depths(&depths)?;
                sent.clone_from(&depths);
            }
            fresh.fill(true);
            for (i, d) in due.iter_mut().enumerate() {
                *d |= world.busy(i) || world.melted();
            }
        }
        let Some(&i) = wanted.get((woke.0 - WAIT_OBJECT_0.0) as usize) else { continue };
        if gfx.hold(&mut overlays[i])? {
            continue;
        }

        if std::mem::take(&mut fresh[i]) {
            world.flakes(&cfg, i, &mut flakes);
            gfx.set_flakes(&mut overlays[i], &flakes)?;
        }
        // Windows are read again right before drawing, so piles stick to the ones being dragged.
        followed = Some(desk.follow());
        let since = last.elapsed().as_secs_f32() / TICK;
        let glide = [since.min(1.0), (since * steps as f32 - (played as f32 - 1.0)).clamp(0.0, 1.0)];
        let piles = compose(world, &desk, &cfg, i, glide, &mut frame);
        // Piles stick closest to a window being dragged when every refresh is used.
        let wait = if now - dragged < Duration::from_millis(150) { 1 } else { refreshes(monitors[i].hz, &cfg) };
        gfx.draw(&mut overlays[i], &frame, piles, wait)?;
        due[i] = world.busy(i);
        SHARED.frames.fetch_add(1, Relaxed);
    }
}

/// For how many refreshes a monitor shows each picture, so that it comes closest to the frame rate that was set.
fn refreshes(hz: f32, cfg: &Settings) -> u32 {
    let rate = [60.0, 120.0, f32::MAX][cfg.fps as usize];
    (hz / rate).round().max(1.0) as u32
}

/// Fills in what the shaders need to know about this frame. Returns how many piles to draw.
/// `glide` tells how far it is between the last two steps, for the flakes and for all else.
fn compose(world: &World, desk: &Desktop, cfg: &Settings, i: usize, glide: [f32; 2], f: &mut Frame) -> u32 {
    let s = &world.screens[i];
    let (left, top) = (s.rect.l, s.rect.t);
    let color = |c: f32| {
        let [r, g, b] = if cfg.pixels == 1.0 { snap(rgb(c)) } else { rgb(c) };
        [r, g, b, 1.0]
    };
    f.to_ndc = [2.0 / s.rect.width(), -2.0 / (s.floor - top)];
    [f.glide, f.fine] = glide;
    f.cell = s.ground.cell;
    f.px = world.pixel(cfg);
    f.win_count = s.wins.len() as u32;
    f.pixels = cfg.pixels as u32;
    f.shade = cfg.shade / 100.0;
    f.fade = cfg.px_size * 0.05;
    f.top_color = color(cfg.pile_top);
    f.deep_color = color(cfg.pile_deep);
    let mut n = 0;
    let mut add = |p: &crate::pile::Pile, x: f32, y: f32, in_front: usize| {
        if p.high > 0.0 {
            f.pile[n] = [x - left, y - top, p.high, in_front as f32];
            f.span[n] = [p.offset, p.len() as u32, (p.seed * 9999.0) as u32, 0];
            n += 1;
        }
    };
    // Back to front, so the snow of a nearer window covers the snow behind it.
    for (z, &k) in s.wins.iter().enumerate().take(MAX_WINS).rev() {
        let (r, pile) = (desk.wins[k].rect, desk.wins[k].pile);
        f.win[z] = [r.l - left, r.t - top, r.r - left, r.b - top];
        if let Some(p) = pile.and_then(|p| world.piles.get(p)) {
            add(&p.pile, r.l + INSET, r.t, z);
        }
    }
    add(&s.ground, left, s.floor, 0);
    for p in world.pieces(glide[1]).take(MAX_PILES - n) {
        let in_front = s.wins.partition_point(|&k| k < p.z);
        f.pile[n] = [p.pos[0] - left, p.pos[1] - top, p.high, in_front as f32];
        f.span[n] = [p.offset, p.len, (p.seed * 9999.0) as u32, 1];
        n += 1;
    }
    n as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::PRESETS;
    use crate::snow::Win;
    use std::f32::consts::{PI, TAU};

    /// Draws the snow over a made-up desktop with plain windows on it. BGRA.
    fn shoot(gfx: &mut Gfx, world: &mut World, desk: &Desktop, cfg: &Settings) -> Vec<u8> {
        let mut frame: Box<Frame> = Box::new(unsafe { std::mem::zeroed() });
        let (mut flakes, mut depths) = (vec![], vec![]);
        world.depths(&mut depths);
        world.flakes(cfg, 0, &mut flakes);
        gfx.set_sprites(world.sprites()).unwrap();
        gfx.set_depths(&depths).unwrap();
        let piles = compose(world, desk, cfg, 0, [1.0; 2], &mut frame);
        let (r, floor) = (world.screens[0].rect, world.screens[0].floor);
        let snow = gfx.picture(Rect { b: floor, ..r }, &flakes, &frame, piles);
        let wide = r.width() as usize;
        let mut all = vec![0u8; wide * r.b as usize * 4];
        for (i, px) in all.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = ((i % wide) as f32, (i / wide) as f32);
            let face = |w: &Win| {
                let dark = (w.id == 2) as u8 as f32;
                let body = if y < w.rect.t + 32.0 { [70.0, 58.0, 52.0] } else { [245.0 - 200.0 * dark, 243.0 - 200.0 * dark, 242.0 - 205.0 * dark] };
                w.rect.has(x, y).then_some(body)
            };
            let sky = [110.0 - y * 0.06, 72.0 - y * 0.033, 40.0 - y * 0.02];
            let back = if y >= floor { [44.0, 34.0, 30.0] } else { desk.wins.iter().find_map(face).unwrap_or(sky) };
            let s = snow.get(i * 4..i * 4 + 4).unwrap_or(&[0; 4]);
            for c in 0..3 {
                px[c] = (s[c] as f32 + back[c] * (1.0 - s[3] as f32 / 255.0)) as u8;
            }
            px[3] = 255;
        }
        all
    }

    fn win(id: isize, l: f32, t: f32, r: f32, b: f32) -> Win {
        Win { id, rect: Rect { l, t, r, b }, ledge: true, pile: None }
    }

    /// Rust and the shaders each write down how a frame is laid out. If the two drift apart, this picture falls apart.
    #[test]
    fn a_picture_shows_piles_and_flakes() {
        let cfg = Settings { amount: 900.0, build: 100.0, max_window: 40.0, max_ground: 40.0, gusts: 0.0, music: 0.0, ..Default::default() };
        let (mut world, mut desk) = (World::new(&cfg, 3, 1.0), Desktop::default());
        world.set_screens(&[(Rect { l: 0.0, t: 0.0, r: 600.0, b: 400.0 }, 380.0)]);
        desk.wins = vec![win(2, 100.0, 200.0, 500.0, 330.0)];
        world.screens[0].wins = vec![0];
        (0..(90.0 / TICK) as usize).for_each(|_| world.whole(&cfg, &mut desk.wins, &|_| true, &|_| [-900.0; 2], Music::default()));
        let all = shoot(&mut Gfx::new().unwrap(), &mut world, &desk, &cfg);
        let white = |y: usize, x: std::ops::Range<usize>| x.clone().filter(|x| all[(y * 600 + x) * 4 + 1] > 190).count() as f32 / x.len() as f32;
        assert!(white(197, 120..480) > 0.95, "on the window: {}", white(197, 120..480));
        assert!(white(376, 5..595) > 0.95, "at the bottom: {}", white(376, 5..595));
        let sky: f32 = (20..160).map(|y| white(y, 0..600)).sum::<f32>() / 140.0;
        assert!(sky > 0.001 && sky < 0.2, "in the air: {sky}");
    }

    #[test]
    fn every_monitor_comes_close_to_the_frame_rate_that_was_set() {
        for hz in [60.0, 75.0, 100.0, 144.0, 165.0, 240.0, 280.0, 360.0, 480.0, 540.0, 1000.0] {
            let [low, mid, max] = [0.0, 1.0, 2.0].map(|fps| hz / refreshes(hz, &Settings { fps, ..Default::default() }) as f32);
            assert!((50.0..=75.0).contains(&low), "60 became {low} at {hz} Hz");
            assert!((100.0..=165.0).contains(&mid) || mid == hz && hz < 100.0, "120 became {mid} at {hz} Hz");
            assert_eq!(max, hz);
        }
    }

    /// Renders every preset for a person to look at: SNOW_PICTURES=folder cargo test -- --ignored pictures
    #[test]
    #[ignore = "writes pictures"]
    fn pictures() {
        let mut gfx = Gfx::new().unwrap();
        for (name, changes) in PRESETS {
            let cfg = Settings { gusts: 0.0, music: 0.0, ..Settings::preset(changes) };
            let mut world = World::new(&cfg, 3, 1.0);
            world.set_screens(&[(Rect { l: 0.0, t: 0.0, r: 1920.0, b: 1080.0 }, 1032.0)]);
            let mut desk = Desktop::default();
            desk.wins = vec![win(1, 930.0, 450.0, 1700.0, 930.0), win(2, 240.0, 285.0, 1140.0, 810.0)];
            world.screens[0].wins = vec![0, 1];
            for _ in 0..(150.0 / TICK) as usize {
                world.whole(&cfg, &mut desk.wins, &|_| true, &|_| [-900.0; 2], Music::default());
            }
            Gfx::save(name, 1920, &shoot(&mut gfx, &mut world, &desk, &cfg));
        }
    }

    /// The same for piles in motion: each file shows one scene as a stack of moments. Also tells how rough the snow got at worst.
    #[test]
    #[ignore = "writes pictures"]
    fn films() {
        type Path = fn(f32) -> [f32; 2];
        let (still, away): (Path, Path) = (|_| [0.0; 2], |_| [-900.0; 2]);
        let drag: Path = |t| [200.0 * (1.0 - (t.min(0.4) / 0.4 * PI).cos()), 0.0];
        let flick: Path = |t| [0.0, -60.0 * (1.0 - (t.min(0.15) / 0.15 * PI).cos())];
        let plow: Path = |t| [250.0 + 500.0 * (t.min(0.7) / 0.7), 385.0];
        // A hand that scrubs to and fro, then leaves
        let scrub: Path = |t| if t < 2.0 { [500.0 + 330.0 * (t * 0.8 * TAU).sin(), 380.0 + 14.0 * (t * 2.3 * TAU).sin()] } else { [500.0, 380.0 - 900.0 * (t - 2.0)] };
        let circles: Path = |t| if t < 2.0 { [500.0 + 60.0 * (t * 1.5 * TAU).cos(), 372.0 + 34.0 * (t * 1.5 * TAU).sin()] } else { [560.0, 372.0 - 900.0 * (t - 2.0)] };
        // What the window and the cursor do after `t` seconds, the part of the screen to show, and when
        let short: &[f32] = &[0.0, 0.1, 0.2, 0.3, 0.45, 0.7, 1.2, 3.0];
        let long: &[f32] = &[0.0, 0.15, 0.3, 0.5, 0.8, 1.2, 1.7, 2.0, 2.3, 4.0];
        let scenes = [
            ("drag", drag, away, 130..260, short),
            ("flick", flick, away, 10..230, short),
            ("plow", still, plow, 310..412, short),
            ("scrub", still, scrub, 320..412, long),
            ("circles", still, circles, 310..412, long),
            ("close", still, away, 170..412, short),
        ];
        let looks = [("smooth", 0.0, 2.0), ("8bit-1px", 1.0, 1.0), ("8bit-2px", 1.0, 2.0), ("8bit-4px", 1.0, 4.0), ("24bit", 2.0, 1.0)];
        let wanted = |what: &str, name: &str| std::env::var(what).is_ok_and(|v| !v.split(',').any(|v| v == name));
        std::thread::scope(|threads| {
            for (look, pixels, px_size) in looks.into_iter().filter(|l| !wanted("LOOKS", l.0)) {
                let scenes = &scenes;
                threads.spawn(move || {
                    let mut gfx = Gfx::new().unwrap();
                    let cfg = Settings { pixels, px_size, amount: 320.0, build: 60.0, gusts: 0.0, wind: 0.0, music: 0.0, ..Default::default() };
                    for (name, path, cursor, rows, at) in scenes.iter().filter(|s| !wanted("SCENES", s.0)) {
                        let mut world = World::new(&cfg, 3, 1.0);
                        world.set_screens(&[(Rect { l: 0.0, t: 0.0, r: 1000.0, b: 420.0 }, 410.0)]);
                        let mut desk = Desktop::default();
                        desk.wins = vec![win(2, 200.0, 200.0, 620.0, 330.0)];
                        world.screens[0].wins = vec![0];
                        let fast = Settings { amount: 3000.0, speed: 400.0, build: 1600.0 / px_size.powi(2) * 0.25, ..cfg.clone() };
                        for (cfg, seconds) in [(&fast, 60.0), (&cfg, 30.0)] {
                            for _ in 0..(seconds / TICK) as usize {
                                world.whole(cfg, &mut desk.wins, &|_| true, &|_| [-900.0; 2], Music::default());
                            }
                        }
                        let (home, mut strip, mut next) = (desk.wins[0].rect, vec![], 0);
                        let (mut spike, mut jump, mut rough) = (0.0f32, 0.0f32, vec![]);
                        let line = |w: &World| (0..1000).map(|x| w.screens[0].ground.at(x as f32)).collect::<Vec<_>>();
                        let mut old = line(&world);
                        for k in 0..=(at.last().unwrap() / TICK) as usize + 1 {
                            let t = k as f32 * TICK;
                            if next < at.len() && t >= at[next] - 0.001 {
                                let all = shoot(&mut gfx, &mut world, &desk, &cfg);
                                strip.extend_from_slice(&all[rows.start * 4000..rows.end * 4000]);
                                strip.extend([90u8; 4000 * 2]);
                                next += 1;
                            }
                            if *name == "close" {
                                desk.wins.clear();
                                world.screens[0].wins.clear();
                            }
                            for w in &mut desk.wins {
                                let [x, y] = path(t + TICK);
                                w.rect = Rect { l: home.l + x, t: home.t + y, r: home.r + x, b: home.b + y };
                            }
                            world.tick(&cfg, &mut desk.wins, &|_| true, cursor(t), Music::default());
                            let n = world.steps();
                            for k in 0..n {
                                let part = TICK / n as f32;
                                world.play(&cfg, &desk.wins, cursor(t + k as f32 * part), part);
                                world.depths(&mut vec![]);
                                let now = line(&world);
                                spike = (10..990).map(|x| (now[x] - now[x - 6]).min(now[x] - now[x + 6])).fold(spike, f32::max);
                                jump = now.iter().zip(&old).map(|(a, b)| (a - b).abs() * 4.0 / (4 / n) as f32).fold(jump, f32::max) ;
                                rough.push((10..990).map(|x| (now[x - 6] - 2.0 * now[x] + now[x + 6]).abs()).sum::<f32>() / 980.0);
                                old = now;
                            }
                        }
                        println!("{name:8} {look:9} spike {spike:5.1} px, roughness {:.2}, most in one step {:.1} px", rough.iter().sum::<f32>() / rough.len() as f32, jump / 4.0);
                        Gfx::save(&format!("{name}-{look}"), 1000, &strip);
                    }
                });
            }
        });
    }
}
