//! One table describes every setting. The struct, the save file, the presets and the menu rows all come from it.

use std::{env, fs, io, io::Write, path::{Path, PathBuf}, thread, time::Duration};

/// Picks what fits the system the app is built for.
macro_rules! here {
    ($windows:literal, $mac:literal) => {
        if cfg!(target_os = "macos") { $mac } else { $windows }
    };
}
pub(crate) use here;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Fall,
    Look,
    Pixels,
    Wind,
    Piles,
    Mouse,
    Screen,
}

pub enum Kind {
    /// min, max, step, unit
    Slider(f32, f32, f32, &'static str),
    Toggle,
    Choice(&'static [&'static str]),
    /// 0xRRGGBB. An f32 holds every 24-bit integer exactly.
    Color,
}
use Kind::*;

pub struct Def {
    pub key: &'static str,
    pub label: &'static str,
    pub page: Page,
    pub kind: Kind,
    pub default: f32,
    pub help: &'static str,
}

impl Def {
    /// Forces any number, including one from a hand-edited file, into the range this setting allows.
    pub fn clean(&self, v: f32) -> f32 {
        if !v.is_finite() {
            return self.default;
        }
        match &self.kind {
            Slider(min, max, ..) => v.clamp(*min, *max),
            Toggle => (v > 0.5) as u8 as f32,
            Choice(names) => v.round().clamp(0.0, names.len() as f32 - 1.0),
            Color => v.round().clamp(0.0, 0xFFFFFF as f32),
        }
    }
}

macro_rules! settings {
    ($($page:ident { $($name:ident, $label:literal, $kind:expr, $default:expr, $help:expr;)* })*) => {
        #[derive(Clone, PartialEq, Debug)]
        pub struct Settings { $($(pub $name: f32,)*)* }

        pub const DEFS: &[Def] = &[$($(Def {
            key: stringify!($name), label: $label, page: Page::$page, kind: $kind, default: $default as f32, help: $help,
        },)*)*];

        impl Default for Settings {
            fn default() -> Self { Settings { $($($name: $default as f32,)*)* } }
        }

        impl Settings {
            pub fn get(&self, i: usize) -> f32 { [$($(self.$name,)*)*][i] }

            pub fn set(&mut self, i: usize, v: f32) {
                let v = DEFS[i].clean(v);
                if let Some(slot) = [$($(&mut self.$name,)*)*].into_iter().nth(i) { *slot = v }
            }
        }
    };
}

settings! {
    Fall {
        snowing, "Snowing", Toggle, 1, "Snow falls while this is on. Off lets the last flakes land and keeps the piles.";
        amount, "Amount", Slider(0.0, 4000.0, 50.0, ""), 700, "How much snow is in the air: flakes on a 1920 x 1080 screen. Bigger screens get more.";
        speed, "Speed", Slider(10.0, 600.0, 5.0, " px/s"), 75, "How fast the average flake falls.";
        speed_var, "Speed Mix", Slider(0.0, 100.0, 5.0, "%"), 40, "How much faster or slower flakes are than each other.";
        style, "Fall Style", Choice(&["Drift", "Flutter", "Spiral", "Straight", "Blizzard"]), 0, "The path flakes take on their way down.";
        sway, "Sway Width", Slider(0.0, 300.0, 5.0, "%"), 100, "How far flakes swing from side to side.";
        sway_speed, "Sway Speed", Slider(10.0, 300.0, 5.0, "%"), 100, "How quickly flakes swing from side to side.";
        turbulence, "Turbulence", Slider(0.0, 100.0, 5.0, "%"), 25, "Swirling air that makes nearby flakes wander together.";
        front, "In Front", Slider(0.0, 100.0, 1.0, "%"), 12, "Share of flakes that drift in front of windows.";
        behind, "Behind", Slider(0.0, 100.0, 1.0, "%"), 20, "Share that slips behind windows and lands at the bottom. The rest lands on windows.";
    }
    Look {
        shape, "Shape", Choice(&["Soft", "Round", "Crystal", "Mix"]), 3, "Flake shape when pixel snow is off. Mix turns the big ones into crystals.";
        size_min, "Smallest", Slider(1.0, 64.0, 1.0, " px"), 3, "Size of the smallest flakes.";
        size_max, "Biggest", Slider(1.0, 96.0, 1.0, " px"), 11, "Size of the biggest flakes.";
        opacity, "Opacity", Slider(5.0, 100.0, 5.0, "%"), 95, "How solid flakes look, pixel snow included.";
        depth, "Depth", Slider(0.0, 100.0, 5.0, "%"), 55, "Makes small flakes fainter and slower, as if they were far away.";
        spin, "Spin", Slider(0.0, 300.0, 5.0, "%"), 100, "How fast crystals turn.";
        twinkle, "Twinkle", Slider(0.0, 100.0, 5.0, "%"), 0, "Makes flakes glint as they fall, pixel snow included.";
        color_a, "Color A", Color, 0xFFFFFF, "Each flake gets a random mix of color A and color B.";
        color_b, "Color B", Color, 0xD6E8FF, "Each flake gets a random mix of color A and color B.";
    }
    Pixels {
        pixels, "Pixel Snow", Choice(&["Off", "8-bit", "24-bit"]), 0, "8-bit: flat pixels from a 256-color palette. 24-bit: each pixel gets its own shade. Off: smooth flakes.";
        straight, "Fall Straight", Toggle, 1, "Clumps fall straight down. Off lets sway, swirls, wind and music move them sideways.";
        px_size, "Pixel Size", Slider(1.0, 8.0, 1.0, " px"), 1, "Size of one pixel, in flakes and in piles.";
        clump_min, "Smallest", Slider(1.0, 14.0, 1.0, " pixels"), 2, "Pixels across the smallest clumps.";
        clump_max, "Biggest", Slider(1.0, 14.0, 1.0, " pixels"), 6, "Pixels across the biggest clumps.";
        rough, "Roughness", Slider(0.0, 100.0, 5.0, "%"), 55, "0 grows neat round clumps, 100 grows wild uneven ones.";
        shade, "Shading", Slider(0.0, 100.0, 5.0, "%"), 60, "How much each pixel varies between the two colors below.";
        px_light, "Light Color", Color, 0xFFFFFF, "Color of the lit side of a clump.";
        px_dark, "Shade Color", Color, 0x8DB6EE, "Color of the shaded side of a clump.";
        shape_motion, "Shape Motion", Slider(0.0, 100.0, 5.0, "%"), 100, "How much a clump's shape decides its fall: wide ones sink slowly, dense ones drop.";
        px_spin, "Spin", Slider(0.0, 100.0, 5.0, "%"), 0, "Lets clumps turn. 0 keeps their pixels upright.";
    }
    Wind {
        wind, "Steady Wind", Slider(-400.0, 400.0, 5.0, " px/s"), 10, "Constant wind. Below zero blows left, above zero blows right.";
        gusts, "Gusts", Toggle, 1, "Now and then a gust bends the snowfall.";
        gust_power, "Gust Power", Slider(0.0, 800.0, 10.0, " px/s"), 260, "How hard gusts blow.";
        gust_every, "Gust Every", Slider(3.0, 120.0, 1.0, " s"), 20, "Average time between gusts.";
        gust_blow, "Blow Piles", Slider(0.0, 100.0, 5.0, "%"), 40, "How much loose snow a gust lifts off the piles.";
        music, "Music Wind", Toggle, 1, here!("The wind moves to the beat of whatever this PC is playing. Nothing is recorded.", "The wind moves to the beat of whatever this Mac is playing. Nothing is recorded.");
        music_power, "Music Power", Slider(0.0, 300.0, 5.0, "%"), 100, "How hard the beat moves the snow.";
        music_move, "On the Beat", Choice(&["Sway", "Push", "Bounce"]), 0, "Sway swaps sides, Push blows one way, Bounce makes flakes hop.";
    }
    Piles {
        pile_windows, "On Windows", Toggle, 1, "Snow piles up on top of open windows.";
        pile_ground, "At Bottom", Toggle, 1, "Snow piles up at the bottom of the screen.";
        floor, "Bottom Is", Choice(&[here!("Taskbar", "Dock"), "Screen Edge"]), 0, here!("Rest on the taskbar, or build from the last row of pixels and cover it.", "Lie on the Dock and fall past its sides, or only build from the last row of pixels, behind the Dock.");
        build, "Build-up", Slider(0.0, 500.0, 5.0, "%"), 35, "How quickly landed snow adds up.";
        max_window, "Window Depth", Slider(0.0, 200.0, 2.0, " px"), 26, "Deepest pile on a window.";
        max_ground, "Bottom Depth", Slider(0.0, 400.0, 2.0, " px"), 56, "Deepest pile at the bottom of the screen.";
        steep, "Steepness", Slider(5.0, 80.0, 1.0, " deg"), 45, "Slope at which piles start to slide.";
        melt, "Melting", Slider(0.0, 60.0, 0.5, " px/min"), 1, "How fast piles melt away. 0 keeps them forever.";
        shake, "Shake Loose", Slider(0.0, 300.0, 5.0, "%"), 100, "How easily snow falls off a window you drag. 0 glues it on.";
        pile_top, "Top Color", Color, 0xFFFFFF, "Color of fresh snow on the surface of a pile.";
        pile_deep, "Deep Color", Color, 0xBFD6F3, "Color of the snow deep inside a pile.";
    }
    Mouse {
        mouse, "Mouse Play", Toggle, 1, "The cursor pushes flakes around.";
        mouse_size, "Reach", Slider(10.0, 300.0, 5.0, " px"), 70, "How close flakes must be to feel the cursor.";
        mouse_push, "Push", Slider(0.0, 300.0, 5.0, "%"), 100, "How hard the cursor pushes flakes.";
        mouse_sweep, "Sweep Piles", Toggle, 1, "Moving the cursor through a pile plows the snow along.";
    }
    Screen {
        fps, "Frame Rate", Choice(&["60", "120", "Max"]), 1, here!("Lower is lighter on the PC. Max uses everything the monitor can show.", "Lower is lighter on the Mac. Max uses everything the monitor can show.");
        monitors, "Monitors", Choice(&["All", "Main Only"]), 0, "Which screens it snows on.";
        maximized, "If Maximized", Choice(&["Light Snow", "Full Snow", "Hide"]), 0, "What happens on a screen where a window is maximized.";
        fullscreen, "Pause in Games", Toggle, 1, "Hides the snow while a game or video fills the screen.";
        capture, "Hide on Share", Toggle, 0, "Keeps the snow out of screen sharing, screenshots and recordings. You still see it.";
        menu_zoom, "Menu Zoom", Slider(60.0, 300.0, 5.0, "%"), 100, here!("How big the letters and buttons of this menu are. 100% follows Windows scaling.", "How big the letters and buttons of this menu are.");
    }
}

/// One-click looks: what differs from the defaults.
pub const PRESETS: &[(&str, &[(&str, f32)])] = &[
    ("Classic", &[]),
    ("Calm", &[("amount", 260.0), ("speed", 38.0), ("sway", 140.0), ("sway_speed", 60.0), ("wind", 0.0), ("gusts", 0.0), ("turbulence", 10.0)]),
    ("Fluffy", &[("amount", 320.0), ("speed", 55.0), ("style", 1.0), ("shape", 0.0), ("size_min", 8.0), ("size_max", 24.0), ("opacity", 85.0), ("build", 15.0), ("max_window", 40.0), ("max_ground", 90.0), ("steep", 60.0)]),
    ("Blizzard", &[("amount", 2600.0), ("speed", 150.0), ("style", 4.0), ("size_max", 8.0), ("wind", 160.0), ("gust_power", 520.0), ("gust_every", 7.0), ("turbulence", 60.0), ("build", 5.0), ("max_window", 44.0), ("max_ground", 110.0)]),
    ("8-Bit", &[("pixels", 1.0), ("amount", 320.0)]),
    ("8-Bit Storm", &[("pixels", 1.0), ("straight", 0.0), ("amount", 1100.0), ("speed", 120.0), ("style", 4.0), ("sway", 0.0), ("turbulence", 0.0), ("music_move", 1.0), ("clump_max", 5.0), ("wind", 120.0), ("gust_power", 300.0), ("gust_every", 9.0), ("build", 15.0), ("max_window", 42.0), ("max_ground", 96.0)]),
];

pub fn index(key: &str) -> Option<usize> {
    DEFS.iter().position(|d| d.key == key)
}

impl Settings {
    /// Takes over the look of `from` but keeps this PC's own choices: frame rate, monitors, capture, menu size.
    pub fn adopt(&mut self, from: &Settings) {
        for (i, _) in DEFS.iter().enumerate().filter(|(_, d)| d.page != Page::Screen) {
            self.set(i, from.get(i));
        }
    }

    pub fn preset(changes: &[(&str, f32)]) -> Settings {
        let mut s = Settings::default();
        for (key, v) in changes {
            s.set(index(key).expect("preset names a real setting"), *v);
        }
        s
    }

    pub fn to_text(&self) -> String {
        let line = |(i, d): (usize, &Def)| match d.kind {
            Color => format!("{} = #{:06X}\n", d.key, self.get(i) as u32),
            _ => format!("{} = {}\n", d.key, self.get(i)),
        };
        DEFS.iter().enumerate().map(line).collect()
    }

    /// Unknown names are skipped and bad values fall back to the default, so an old or damaged file still loads.
    pub fn from_text(text: &str) -> Settings {
        let mut s = Settings::default();
        for (key, v) in text.lines().filter_map(|l| l.split_once('=')) {
            // Up to 1.1 this was a 24-bit switch. The pixel size from back then is skipped: it is too fine to look 8-bit.
            let key = if key.trim() == "bit24" { "pixels" } else { key.trim() };
            let v = v.trim();
            let v = match v.strip_prefix('#') {
                Some(hex) => u32::from_str_radix(hex, 16).ok().map(|n| n as f32),
                None => v.parse().ok(),
            };
            if let (Some(i), Some(v)) = (index(key), v) {
                s.set(i, v);
            }
        }
        s
    }

    /// `name` is "settings" for the live settings or "slot1" and so on for a saved look.
    pub fn load(name: &str) -> Option<Settings> {
        let read = |_| match fs::read(path(name)) {
            // 32 means that another program holds the file, such as a virus scanner. It rarely takes long.
            Err(e) if e.raw_os_error() == Some(32) => {
                thread::sleep(Duration::from_millis(50));
                None
            }
            got => Some(got.ok()),
        };
        let text = (0..20).find_map(read)??;
        Some(Settings::from_text(&String::from_utf8_lossy(&text)))
    }

    /// Writes a new file and swaps it in, so a crash half way never leaves a broken one.
    pub fn save(&self, name: &str) -> io::Result<()> {
        let path = path(name);
        fs::create_dir_all(path.parent().unwrap())?;
        let new = path.with_extension("new");
        let mut file = fs::File::create(&new)?;
        file.write_all(self.to_text().as_bytes())?;
        // Without this the new name can reach the disk before the text, and a power cut in between leaves an empty file.
        file.sync_all()?;
        drop(file);
        fs::rename(new, path)
    }
}

/// Where a file of this app lies
pub fn path(name: &str) -> PathBuf {
    base().join("Tiles Snow").join(name).with_extension("ini")
}

/// Where this system keeps the folders of apps
pub fn base() -> PathBuf {
    let base = if cfg!(test) {
        // Tests must never touch the user's own files.
        Some(env::temp_dir().join("tiles-snow-test"))
    } else if cfg!(target_os = "macos") {
        env::home_dir().map(|h| h.join("Library/Application Support"))
    } else {
        env::var_os("APPDATA").map(PathBuf::from)
    };
    base.unwrap_or_else(env::temp_dir)
}

/// Up to 1.6.2 the program was called Snow Window. Its folder is taken over, unless the new one is already there.
pub fn adopt(base: &Path) {
    let (old, new) = (base.join("Snow Window"), base.join("Tiles Snow"));
    if new.exists() {
        return;
    }
    for _ in 0..20 {
        match fs::rename(&old, &new) {
            // Another program holds a file in it, such as a virus scanner. It rarely takes long.
            Err(e) if e.kind() != io::ErrorKind::NotFound => thread::sleep(Duration::from_millis(50)),
            _ => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trip_keeps_every_value() {
        let mut s = Settings::preset(PRESETS[3].1);
        s.color_b = 0x01FE7A as f32;
        s.melt = 2.5;
        assert_eq!(Settings::from_text(&s.to_text()), s);
    }

    #[test]
    fn files_keep_what_was_saved() {
        _ = fs::remove_dir_all(path("settings").parent().unwrap());
        let [a, b] = [1234.0, 55.0].map(|amount| Settings { amount, ..Default::default() });
        a.save("settings").unwrap();
        b.save("slot1").unwrap();
        assert_eq!((Settings::load("settings"), Settings::load("slot1"), Settings::load("slot2")), (Some(a), Some(b), None));
        // One letter that is not UTF-8 must not cost all the others.
        fs::write(path("settings"), b"# gem\xFCtlich\namount = 1234\n").unwrap();
        assert_eq!(Settings::load("settings").unwrap().amount, 1234.0);
        // Nor may a program that holds the file for a moment. Only Windows has such locks.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let held = fs::OpenOptions::new().read(true).share_mode(0).open(path("settings")).unwrap();
            let load = thread::spawn(|| Settings::load("settings"));
            thread::sleep(Duration::from_millis(150));
            drop(held);
            assert_eq!(load.join().unwrap().unwrap().amount, 1234.0);
        }
    }

    #[test]
    fn damaged_file_is_safe() {
        let s = Settings::from_text("amount = 99999999\nspeed = NaN\nstyle = 77\npx_size = -3\ncolor_a = #GG\nnope = 1\n===\npixels = 9");
        let d = Settings::default();
        assert_eq!((s.amount, s.speed, s.style, s.px_size, s.color_a), (4000.0, d.speed, 4.0, 1.0, d.color_a));
        assert_eq!(s.pixels, 2.0);
    }

    #[test]
    fn a_24_bit_file_from_before_becomes_8_bit() {
        let s = Settings::from_text("amount = 320\nbit24 = 1\npixel = 1\nclump_max = 5\n");
        assert_eq!(s, Settings { amount: 320.0, pixels: 1.0, clump_max: 5.0, ..Default::default() });
        assert_eq!(Settings::from_text("bit24 = 0"), Settings::default());
    }

    #[test]
    fn defaults_and_presets_are_in_range() {
        let looks = PRESETS.iter().map(|p| Settings::preset(p.1)).chain([Settings::default()]);
        for s in looks {
            for (i, d) in DEFS.iter().enumerate() {
                assert_eq!(s.get(i), d.clean(s.get(i)), "{}", d.key);
            }
        }
        for (_, changes) in PRESETS {
            for (key, v) in *changes {
                assert_eq!(DEFS[index(key).unwrap()].clean(*v), *v, "{key} is clamped");
            }
        }
    }

    #[test]
    fn presets_leave_this_pcs_choices_alone() {
        let mut s = Settings { fps: 2.0, capture: 1.0, ..Default::default() };
        s.adopt(&Settings::preset(PRESETS[4].1));
        assert_eq!((s.fps, s.capture, s.pixels), (2.0, 1.0, 1.0));
    }

    #[test]
    fn the_folder_of_the_old_name_is_taken_over_once() {
        let base = env::temp_dir().join("tiles-snow-adopt-test");
        _ = fs::remove_dir_all(&base);
        let (old, new) = (base.join("Snow Window"), base.join("Tiles Snow"));
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("slot1.ini"), "mine").unwrap();
        adopt(&base);
        assert_eq!(fs::read_to_string(new.join("slot1.ini")).unwrap(), "mine");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("slot1.ini"), "older").unwrap();
        adopt(&base);
        assert_eq!(fs::read_to_string(new.join("slot1.ini")).unwrap(), "mine");

        // Out of reach at first: a Mac minds the locked folder, Windows the open file.
        fs::remove_dir_all(&new).unwrap();
        let (open, free) = (fs::File::open(old.join("slot1.ini")).unwrap(), fs::metadata(&base).unwrap().permissions());
        let mut locked = free.clone();
        locked.set_readonly(true);
        fs::set_permissions(&base, locked).unwrap();
        thread::scope(|s| {
            s.spawn(|| {
                thread::sleep(Duration::from_millis(200));
                drop(open);
                fs::set_permissions(&base, free).unwrap();
            });
            adopt(&base);
        });
        assert_eq!(fs::read_to_string(new.join("slot1.ini")).unwrap(), "older");
        _ = fs::remove_dir_all(&base);
    }
}
