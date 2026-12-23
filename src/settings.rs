//! One table describes every setting. The struct, the save file, the presets and the menu rows all come from it.

use std::{env, fs, io, path::PathBuf};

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
    ($($page:ident { $($name:ident, $label:literal, $kind:expr, $default:expr, $help:literal;)* })*) => {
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
        snowing, "SNOWING", Toggle, 1, "Snow falls while this is on. Off lets the last flakes land and keeps the piles.";
        amount, "AMOUNT", Slider(0.0, 4000.0, 50.0, ""), 700, "How much snow is in the air: flakes on a 1920 x 1080 screen. Bigger screens get more.";
        speed, "SPEED", Slider(10.0, 600.0, 5.0, " PX/S"), 75, "How fast the average flake falls.";
        speed_var, "SPEED MIX", Slider(0.0, 100.0, 5.0, "%"), 40, "How much faster or slower flakes are than each other.";
        style, "FALL STYLE", Choice(&["DRIFT", "FLUTTER", "SPIRAL", "STRAIGHT", "BLIZZARD"]), 0, "The path flakes take on their way down.";
        sway, "SWAY WIDTH", Slider(0.0, 300.0, 5.0, "%"), 100, "How far flakes swing from side to side.";
        sway_speed, "SWAY SPEED", Slider(10.0, 300.0, 5.0, "%"), 100, "How quickly flakes swing from side to side.";
        turbulence, "TURBULENCE", Slider(0.0, 100.0, 5.0, "%"), 25, "Swirling air that makes nearby flakes wander together.";
        front, "IN FRONT", Slider(0.0, 100.0, 1.0, "%"), 12, "Share of flakes that drift in front of windows.";
        behind, "BEHIND", Slider(0.0, 100.0, 1.0, "%"), 20, "Share that slips behind windows and lands at the bottom. The rest lands on windows.";
    }
    Look {
        shape, "SHAPE", Choice(&["SOFT", "ROUND", "CRYSTAL", "MIX"]), 3, "Flake shape when pixel snow is off. MIX turns the big ones into crystals.";
        size_min, "SMALLEST", Slider(1.0, 64.0, 1.0, " PX"), 3, "Size of the smallest flakes.";
        size_max, "BIGGEST", Slider(1.0, 96.0, 1.0, " PX"), 11, "Size of the biggest flakes.";
        opacity, "OPACITY", Slider(5.0, 100.0, 5.0, "%"), 95, "How solid flakes look, pixel snow included.";
        depth, "DEPTH", Slider(0.0, 100.0, 5.0, "%"), 55, "Makes small flakes fainter and slower, as if they were far away.";
        spin, "SPIN", Slider(0.0, 300.0, 5.0, "%"), 100, "How fast crystals turn.";
        twinkle, "TWINKLE", Slider(0.0, 100.0, 5.0, "%"), 0, "Makes flakes glint as they fall, pixel snow included.";
        color_a, "COLOR A", Color, 0xFFFFFF, "Each flake gets a random mix of color A and color B.";
        color_b, "COLOR B", Color, 0xD6E8FF, "Each flake gets a random mix of color A and color B.";
    }
    Pixels {
        pixels, "PIXEL SNOW", Choice(&["OFF", "8-BIT", "24-BIT"]), 0, "8-BIT: flat pixels from a 256-color palette. 24-BIT: each pixel gets its own shade. OFF: smooth.";
        straight, "FALL STRAIGHT", Toggle, 1, "Clumps fall straight down. Off lets sway, swirls, wind and music move them sideways.";
        px_size, "PIXEL SIZE", Slider(1.0, 8.0, 1.0, " PX"), 4, "Size of one pixel, in flakes and in piles.";
        clump_min, "SMALLEST", Slider(1.0, 14.0, 1.0, " WIDE"), 2, "Pixels across the smallest clumps.";
        clump_max, "BIGGEST", Slider(1.0, 14.0, 1.0, " WIDE"), 6, "Pixels across the biggest clumps.";
        rough, "ROUGHNESS", Slider(0.0, 100.0, 5.0, "%"), 55, "0 grows neat round clumps, 100 grows wild uneven ones.";
        shade, "SHADING", Slider(0.0, 100.0, 5.0, "%"), 60, "How much each pixel varies between the two colors below.";
        px_light, "LIGHT COLOR", Color, 0xFFFFFF, "Color of the lit side of a clump.";
        px_dark, "SHADE COLOR", Color, 0x8DB6EE, "Color of the shaded side of a clump.";
        shape_motion, "SHAPE MOTION", Slider(0.0, 100.0, 5.0, "%"), 100, "How much a clump's shape decides its fall: wide ones sink slowly, dense ones drop.";
        px_spin, "SPIN", Slider(0.0, 100.0, 5.0, "%"), 0, "Lets clumps turn. 0 keeps their pixels upright.";
    }
    Wind {
        wind, "STEADY WIND", Slider(-400.0, 400.0, 5.0, " PX/S"), 10, "Constant wind. Below zero blows left, above zero blows right.";
        gusts, "GUSTS", Toggle, 1, "Now and then a gust bends the snowfall.";
        gust_power, "GUST POWER", Slider(0.0, 800.0, 10.0, " PX/S"), 260, "How hard gusts blow.";
        gust_every, "GUST EVERY", Slider(3.0, 120.0, 1.0, " S"), 20, "Average time between gusts.";
        gust_blow, "BLOW PILES", Slider(0.0, 100.0, 5.0, "%"), 40, "How much loose snow a gust lifts off the piles.";
        music, "MUSIC WIND", Toggle, 1, "The wind moves to the beat of whatever this PC is playing. Nothing is recorded.";
        music_power, "MUSIC POWER", Slider(0.0, 300.0, 5.0, "%"), 100, "How hard the beat moves the snow.";
        music_move, "ON THE BEAT", Choice(&["SWAY", "PUSH", "BOUNCE"]), 0, "SWAY swaps sides, PUSH blows one way, BOUNCE makes flakes hop.";
    }
    Piles {
        pile_windows, "ON WINDOWS", Toggle, 1, "Snow piles up on top of open windows.";
        pile_ground, "AT BOTTOM", Toggle, 1, "Snow piles up at the bottom of the screen.";
        floor, "BOTTOM IS", Choice(&["TASKBAR", "SCREEN EDGE"]), 0, "Rest on the taskbar, or build from the last row of pixels and cover it.";
        build, "BUILD-UP", Slider(0.0, 500.0, 5.0, "%"), 100, "How quickly landed snow adds up.";
        max_window, "WINDOW DEPTH", Slider(0.0, 200.0, 2.0, " PX"), 26, "Deepest pile on a window.";
        max_ground, "BOTTOM DEPTH", Slider(0.0, 400.0, 2.0, " PX"), 56, "Deepest pile at the bottom of the screen.";
        steep, "STEEPNESS", Slider(5.0, 80.0, 1.0, " DEG"), 45, "Slope at which piles start to slide.";
        melt, "MELTING", Slider(0.0, 60.0, 0.5, " PX/MIN"), 1, "How fast piles melt away. 0 keeps them forever.";
        shake, "SHAKE LOOSE", Slider(0.0, 300.0, 5.0, "%"), 100, "How easily snow falls off a window you drag. 0 glues it on.";
        pile_top, "TOP COLOR", Color, 0xFFFFFF, "Color of fresh snow on the surface of a pile.";
        pile_deep, "DEEP COLOR", Color, 0xBFD6F3, "Color of the snow deep inside a pile.";
    }
    Mouse {
        mouse, "MOUSE PLAY", Toggle, 1, "The cursor pushes flakes around.";
        mouse_size, "REACH", Slider(10.0, 300.0, 5.0, " PX"), 70, "How close flakes must be to feel the cursor.";
        mouse_push, "PUSH", Slider(0.0, 300.0, 5.0, "%"), 100, "How hard the cursor pushes flakes.";
        mouse_sweep, "SWEEP PILES", Toggle, 1, "Moving the cursor through a pile plows the snow along.";
    }
    Screen {
        fps, "FRAME RATE", Choice(&["60", "120", "MAX"]), 1, "Lower is lighter on the PC. MAX uses everything the monitor can show.";
        monitors, "MONITORS", Choice(&["ALL", "MAIN ONLY"]), 0, "Which screens it snows on.";
        maximized, "IF MAXIMIZED", Choice(&["LIGHT SNOW", "FULL SNOW", "HIDE"]), 0, "What happens on a screen where a window is maximized.";
        fullscreen, "PAUSE IN GAMES", Toggle, 1, "Hides the snow while a game or video fills the screen.";
        capture, "HIDE ON SHARE", Toggle, 0, "Keeps the snow out of screen sharing, screenshots and recordings. You still see it.";
        menu_size, "MENU SIZE", Choice(&["1X", "2X", "3X", "4X"]), 1, "How big this menu is.";
    }
}

/// One-click looks: what differs from the defaults.
pub const PRESETS: &[(&str, &[(&str, f32)])] = &[
    ("CLASSIC", &[]),
    ("CALM", &[("amount", 260.0), ("speed", 38.0), ("sway", 140.0), ("sway_speed", 60.0), ("wind", 0.0), ("gusts", 0.0), ("turbulence", 10.0)]),
    ("FLUFFY", &[("amount", 320.0), ("speed", 55.0), ("style", 1.0), ("shape", 0.0), ("size_min", 8.0), ("size_max", 24.0), ("opacity", 85.0), ("build", 60.0), ("max_window", 40.0), ("max_ground", 90.0), ("steep", 60.0)]),
    ("BLIZZARD", &[("amount", 2600.0), ("speed", 150.0), ("style", 4.0), ("size_max", 8.0), ("wind", 160.0), ("gust_power", 520.0), ("gust_every", 7.0), ("turbulence", 60.0), ("build", 40.0), ("max_window", 44.0), ("max_ground", 110.0)]),
    ("8-BIT", &[("pixels", 1.0), ("amount", 320.0), ("build", 60.0)]),
    ("8-BIT STORM", &[("pixels", 1.0), ("straight", 0.0), ("amount", 1100.0), ("speed", 120.0), ("style", 4.0), ("sway", 0.0), ("turbulence", 0.0), ("music_move", 1.0), ("clump_max", 5.0), ("wind", 120.0), ("gust_power", 300.0), ("gust_every", 9.0), ("build", 25.0), ("max_window", 42.0), ("max_ground", 96.0)]),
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
        fs::read_to_string(path(name)).ok().map(|t| Settings::from_text(&t))
    }

    /// Writes a new file and swaps it in, so a crash half way never leaves a broken one.
    pub fn save(&self, name: &str) -> io::Result<()> {
        let path = path(name);
        fs::create_dir_all(path.parent().unwrap())?;
        let new = path.with_extension("new");
        fs::write(&new, self.to_text())?;
        fs::rename(new, path)
    }
}

fn path(name: &str) -> PathBuf {
    let base = env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(env::temp_dir);
    base.join("Snow Window").join(name).with_extension("ini")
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
}
