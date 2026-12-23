//! The menu: a small picture drawn pixel by pixel, which main.rs blows up to window size.
//! There are no Windows calls in here, so tests can press every button.

use crate::settings::{DEFS, Kind, PRESETS, Page, Settings, index};
use font8x8::legacy::BASIC_LEGACY;
use std::time::{Duration, Instant};

/// Size in menu pixels. main.rs shows each one as a square of 1 to 4 screen pixels or more.
pub const W: i32 = 440;
pub const H: i32 = 280;
/// Everything above this line, except the close button, drags the window.
pub const TITLE: i32 = 15;
pub const SLOTS: usize = 5;

const NIGHT: u32 = 0x0D1330;
/// Raised things: buttons and the row under the cursor
const DUSK: u32 = 0x1D2858;
const DIM: u32 = 0x3A4A8A;
const MUTED: u32 = 0x93A6DC;
const ICE: u32 = 0x8DB6EE;
const TEXT: u32 = 0xDCE9FF;
const WHITE: u32 = 0xFFFFFF;
/// The one warm color marks what is selected, nothing else.
const LAMP: u32 = 0xFFD166;

const LEFT: i32 = 112;
const TOP: i32 = 20;
const ROW: i32 = 16;
const CONTROL: i32 = LEFT + 120;
const BAR: i32 = 104;
const CHANNEL: i32 = 80;

const RIGHT_ARROW: [u8; 8] = [0x04, 0x0C, 0x1C, 0x3C, 0x1C, 0x0C, 0x04, 0];
const LEFT_ARROW: [u8; 8] = [0x20, 0x30, 0x38, 0x3C, 0x38, 0x30, 0x20, 0];
const UP_ARROW: [u8; 8] = [0, 0x08, 0x1C, 0x3E, 0x7F, 0, 0, 0];
const DOWN_ARROW: [u8; 8] = [0, 0, 0x7F, 0x3E, 0x1C, 0x08, 0, 0];

const TABS: [(&str, Option<Page>, &str); 9] = [
    ("PRESETS", None, "One-click looks, and places to keep your own."),
    ("FALL", Some(Page::Fall), "How much snow falls, how fast, and along which path."),
    ("LOOK", Some(Page::Look), "Shape, size and color of the smooth flakes."),
    ("8-BIT", Some(Page::Pixels), "Flakes grown at random out of chunky pixels, in 8-bit or 24-bit color."),
    ("WIND", Some(Page::Wind), "Steady wind, gusts, and wind that follows your music."),
    ("PILES", Some(Page::Piles), "How snow settles on windows and at the bottom of the screen."),
    ("MOUSE", Some(Page::Mouse), "How the cursor plays with the snow."),
    ("SCREEN", Some(Page::Screen), "Where it snows, how smoothly, and when it gets out of the way."),
    ("SYSTEM", None, "Starting with Windows, cleaning up and quitting."),
];
const IDLE: &str = "Does nothing now: pixel snow falls straight down. Turn off FALL STRAIGHT in the 8-BIT tab first.";
const HELP: &str = "Point at anything to learn what it does. Type a number for an exact value. Right-click resets.";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Tab(usize),
    Close,
    /// One setting, by its place in `DEFS`
    Set(usize),
    /// Red, green or blue (16, 8 or 0) of a color setting
    Channel(usize, u32),
    Preset(usize),
    Load(usize),
    Save(usize),
    NewShapes,
    Autostart,
    Show,
    Clear,
    Reset,
    Quit,
}
use Item::*;

/// What main.rs has to do after a click or a key.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Close,
    NewShapes,
    Autostart(bool),
    Clear,
    Quit,
}

#[derive(Clone, Copy)]
pub enum Key {
    Up,
    Down,
    /// Left is -1 and right is 1. With Shift, ten times that.
    Side(f32),
    Home,
    End,
    /// To the next (1) or previous (-1) tab
    Page(isize),
    Enter,
    Reset,
    Char(char),
    Erase,
    Escape,
}

struct Spot {
    item: Item,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

pub struct Panel {
    pub cfg: Settings,
    pub shown: bool,
    pub autostart: bool,
    /// Frames per second, processor and memory use
    pub stats: [String; 3],
    tab: usize,
    focus: Option<Item>,
    hover: Option<Item>,
    held: Option<Item>,
    typed: String,
    /// Asked "sure?" about this button, and when
    armed: Option<(Item, Instant)>,
    looks: [Option<Settings>; SLOTS],
    /// Shown instead of the help until the cursor moves on
    note: Option<String>,
    px: Vec<u32>,
}

fn slot(i: usize) -> String {
    format!("slot{}", i + 1)
}

impl Panel {
    pub fn new(cfg: Settings, looks: [Option<Settings>; SLOTS]) -> Panel {
        Panel {
            cfg,
            shown: true,
            autostart: false,
            stats: Default::default(),
            tab: 0,
            focus: None,
            hover: None,
            held: None,
            typed: String::new(),
            armed: None,
            looks,
            note: None,
            px: vec![0; (W * H) as usize],
        }
    }

    pub fn open(cfg: Settings) -> Panel {
        Panel::new(cfg, std::array::from_fn(|i| Settings::load(&slot(i))))
    }

    /// Tells the user something in the help area.
    pub fn say(&mut self, text: String) {
        self.note = Some(text);
    }

    /// Everything on the current tab that reacts to the mouse. Drawing and clicking share this one list.
    fn spots(&self) -> Vec<Spot> {
        let mut all = vec![Spot { item: Close, x: W - 46, y: 0, w: 40, h: TITLE }];
        let mut add = |item, x, y, w, h| all.push(Spot { item, x, y, w, h });
        for i in 0..TABS.len() {
            add(Tab(i), 10, TOP + i as i32 * ROW - 4, 92, ROW);
        }
        let (wide, mut y) = (W - 2 * 8 - LEFT, TOP - 4);
        match self.tab {
            0 => {
                for i in 0..PRESETS.len() as i32 {
                    add(Preset(i as usize), LEFT + i % 2 * 160, TOP + 14 + i / 2 * 22, 152, 18);
                }
                for i in 0..SLOTS {
                    let y = TOP + 104 + i as i32 * 20;
                    add(Load(i), LEFT + 200, y, 52, 16);
                    add(Save(i), LEFT + 260, y, 52, 16);
                }
            }
            8 => {
                add(Autostart, LEFT - 6, y, wide + 6, ROW);
                add(Show, LEFT - 6, y + ROW, wide + 6, ROW);
                for (i, item) in [Clear, Reset, Quit].into_iter().enumerate() {
                    add(item, LEFT, TOP + 48 + i as i32 * 24, 152, 18);
                }
            }
            t => {
                for (i, d) in DEFS.iter().enumerate().filter(|(_, d)| Some(d.page) == TABS[t].1) {
                    if d.key == "straight" {
                        // Shares its row with a button.
                        add(Set(i), LEFT - 6, y, wide - 98, ROW);
                        add(NewShapes, LEFT + wide - 96, y + 1, 96, ROW - 2);
                        y += ROW;
                        continue;
                    }
                    add(Set(i), LEFT - 6, y, wide + 6, ROW);
                    y += ROW;
                    if let Kind::Color = d.kind {
                        for c in 0..3 {
                            add(Channel(i, 16 - 8 * c), LEFT + c as i32 * 106, y, 98, ROW);
                        }
                        y += ROW;
                    }
                }
            }
        }
        all
    }

    /// Settings that move snow sideways do nothing while clumps of pixels fall straight down.
    fn idle(&self, i: usize) -> bool {
        let bounce = self.cfg.music_move > 1.5;
        let sideways = match DEFS[i].key {
            "sway" | "sway_speed" | "turbulence" | "wind" | "gusts" | "gust_power" | "gust_every" | "gust_blow" => true,
            "music" | "music_power" => !bounce,
            _ => false,
        };
        sideways && self.cfg.pixels > 0.5 && self.cfg.straight > 0.5
    }

    fn enabled(&self, item: Item) -> bool {
        !matches!(item, Load(i) if self.looks[i].is_none())
    }

    /// Can the keyboard select it? A color is changed through its three channels.
    fn selectable(&self, item: Item) -> bool {
        let label = matches!(item, Set(i) if matches!(DEFS[i].kind, Kind::Color));
        !matches!(item, Tab(_) | Close) && !label && self.enabled(item)
    }

    fn at(&self, x: f32, y: f32) -> Option<Item> {
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        let hit = |s: &&Spot| x >= s.x && x < s.x + s.w && y >= s.y && y < s.y + s.h;
        self.spots().iter().find(hit).map(|s| s.item)
    }

    /// Changes the number behind an item. `f` gets the old number, the smallest, the largest and the step.
    fn edit(&mut self, item: Item, f: impl Fn(f32, f32, f32, f32) -> f32) {
        match item {
            Set(i) => {
                let v = self.cfg.get(i);
                let new = match &DEFS[i].kind {
                    Kind::Slider(lo, hi, step, _) => f(v, *lo, *hi, *step),
                    Kind::Toggle => f(v, 0.0, 1.0, 1.0),
                    // Goes round and round
                    Kind::Choice(names) => f(v, 0.0, names.len() as f32 - 1.0, 1.0).rem_euclid(names.len() as f32),
                    Kind::Color => return,
                };
                self.cfg.set(i, new);
            }
            Channel(i, shift) => {
                let c = self.cfg.get(i) as u32;
                let v = f((c >> shift & 255) as f32, 0.0, 255.0, 1.0).round().clamp(0.0, 255.0) as u32;
                self.cfg.set(i, (c & !(255 << shift) | v << shift) as f32);
            }
            _ => {}
        }
    }

    fn step(&mut self, item: Item, n: f32) {
        let n = if let Channel(..) = item { n * 5.0 } else { n };
        self.edit(item, |v, _, _, step| ((v / step).round() + n) * step);
    }

    fn reset(&mut self, item: Item) {
        if let Set(i) | Channel(i, _) = item {
            self.cfg.set(i, DEFS[i].default);
        }
    }

    /// Moves a slider's handle to the cursor.
    fn slide(&mut self, item: Item, x: f32) {
        let (from, wide) = match item {
            Channel(_, shift) => (LEFT + (2 - shift as i32 / 8) * 106 + 12, CHANNEL),
            _ => (CONTROL, BAR),
        };
        let t = ((x - from as f32) / wide as f32).clamp(0.0, 1.0);
        self.edit(item, |_, lo, hi, step| ((lo + t * (hi - lo)) / step).round() * step);
    }

    fn is_slider(item: Item) -> bool {
        matches!(item, Channel(..)) || matches!(item, Set(i) if matches!(DEFS[i].kind, Kind::Slider(..)))
    }

    /// The mouse moved. Returns whether the picture changed.
    pub fn point(&mut self, x: f32, y: f32) -> bool {
        if let Some(item) = self.held.filter(|i| Self::is_slider(*i)) {
            self.slide(item, x);
            return true;
        }
        let now = self.at(x, y);
        if now == self.hover {
            return false;
        }
        self.hover = now;
        self.note = None;
        true
    }

    pub fn leave(&mut self) {
        self.hover = None;
    }

    pub fn press(&mut self, x: f32, y: f32) -> Option<Act> {
        self.commit();
        let item = self.at(x, y)?;
        self.held = Some(item);
        self.hover = Some(item);
        if self.selectable(item) {
            self.focus = Some(item);
        }
        match item {
            Set(i) => match &DEFS[i].kind {
                // Clicking the name only selects the row.
                Kind::Slider(..) if x < CONTROL as f32 - 4.0 || x > (CONTROL + BAR + 4) as f32 => self.held = None,
                Kind::Slider(..) => self.slide(item, x),
                Kind::Choice(_) if x < CONTROL as f32 - 4.0 => {}
                Kind::Choice(_) => self.step(item, if x < (CONTROL + 16) as f32 { -1.0 } else { 1.0 }),
                _ => return self.activate(item),
            },
            Channel(..) => self.slide(item, x),
            _ => return self.activate(item),
        }
        None
    }

    pub fn release(&mut self) {
        self.held = None;
    }

    pub fn wheel(&mut self, x: f32, y: f32, notches: f32) {
        if let Some(item) = self.at(x, y) {
            self.commit();
            self.step(item, notches);
        }
    }

    pub fn right_click(&mut self, x: f32, y: f32) {
        self.typed.clear();
        if let Some(item) = self.at(x, y) {
            self.reset(item);
        }
    }

    /// Buttons that throw something away ask once more. True when this press is the second one.
    fn sure(&mut self, item: Item) -> bool {
        let sure = self.asking(item);
        self.armed = (!sure).then(|| (item, Instant::now()));
        sure
    }

    fn asking(&self, item: Item) -> bool {
        self.armed.is_some_and(|(i, t)| i == item && t.elapsed() < Duration::from_secs(4))
    }

    fn activate(&mut self, item: Item) -> Option<Act> {
        match item {
            Tab(i) => self.turn_to(i),
            Close => return Some(Act::Close),
            Set(_) if Self::is_slider(item) => {}
            Set(_) => self.edit(item, |v, _, hi, _| if hi == 1.0 { 1.0 - v } else { v + 1.0 }),
            Preset(i) => self.cfg.adopt(&Settings::preset(PRESETS[i].1)),
            Load(i) => {
                if let Some(look) = &self.looks[i] {
                    self.cfg.adopt(look);
                }
            }
            Save(i) => {
                if self.looks[i].is_none() || self.sure(item) {
                    let saved = self.cfg.save(&slot(i));
                    self.note = Some(match saved {
                        Ok(()) => format!("Saved in slot {}.", i + 1),
                        Err(e) => format!("Could not save this look: {e}"),
                    });
                    self.looks[i] = Settings::load(&slot(i));
                }
            }
            NewShapes => return Some(Act::NewShapes),
            Autostart => return Some(Act::Autostart(!self.autostart)),
            Show => self.shown = !self.shown,
            Clear => return Some(Act::Clear),
            Reset => {
                if self.sure(item) {
                    self.cfg = Settings::default();
                }
            }
            Quit => return Some(Act::Quit),
            Channel(..) => {}
        }
        None
    }

    fn turn_to(&mut self, tab: usize) {
        self.tab = tab;
        self.focus = None;
        self.armed = None;
        self.note = None;
    }

    /// Takes over a number typed on the keyboard.
    fn commit(&mut self) {
        let typed = std::mem::take(&mut self.typed);
        let Some(item) = self.focus.filter(|_| !typed.is_empty()) else { return };
        if let (Channel(i, _), 6, Ok(c)) = (item, typed.len(), u32::from_str_radix(&typed, 16)) {
            self.cfg.set(i, c as f32);
        } else if let Ok(v) = typed.parse::<f32>() {
            self.edit(item, |_, lo, hi, _| v.clamp(lo, hi));
        }
    }

    pub fn key(&mut self, key: Key) -> Option<Act> {
        self.note = None;
        let stops: Vec<Item> = self.spots().iter().map(|s| s.item).filter(|&i| self.selectable(i)).collect();
        let place = stops.iter().position(|&i| Some(i) == self.focus);
        let next = |by: isize| {
            let n = stops.len() as isize;
            let to = place.map_or(if by > 0 { 0 } else { n - 1 }, |p| (p as isize + by).rem_euclid(n));
            Some(stops[to as usize])
        };
        match (key, self.focus) {
            (Key::Escape, _) if !self.typed.is_empty() => self.typed.clear(),
            (Key::Escape, _) => return Some(Act::Close),
            (Key::Char(c), Some(item)) if Self::is_slider(item) => {
                let hex = matches!(item, Channel(..)) && c.is_ascii_hexdigit();
                if self.typed.len() < 7 && (hex || c.is_ascii_digit() || c == '.' || c == '-' && self.typed.is_empty()) {
                    self.typed.push(c.to_ascii_uppercase());
                }
            }
            (Key::Erase, _) if !self.typed.is_empty() => _ = self.typed.pop(),
            (Key::Enter, _) if !self.typed.is_empty() => self.commit(),
            (Key::Erase | Key::Reset, Some(item)) => {
                self.typed.clear();
                self.reset(item);
            }
            (Key::Up | Key::Down, _) => {
                self.commit();
                self.focus = next(if let Key::Up = key { -1 } else { 1 });
            }
            (Key::Page(by), _) => {
                self.commit();
                self.turn_to((self.tab as isize + by).rem_euclid(TABS.len() as isize) as usize);
            }
            (Key::Side(n), Some(item @ (Set(_) | Channel(..)))) => {
                self.commit();
                self.step(item, n);
            }
            (Key::Side(n), _) => self.focus = next(n.signum() as isize),
            (Key::Home, Some(item)) => self.edit(item, |_, lo, _, _| lo),
            (Key::End, Some(item)) => self.edit(item, |_, _, hi, _| hi),
            (Key::Enter, Some(item)) => return self.activate(item),
            _ => {}
        }
        None
    }

    // Drawing ------------------------------------------------------------------------------------

    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for y in y.max(0)..(y + h).min(H) {
            self.px[(y * W + x.max(0)) as usize..(y * W + (x + w).min(W)) as usize].fill(c);
        }
    }

    fn frame(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        self.fill(x, y, w, 1, c);
        self.fill(x, y + h - 1, w, 1, c);
        self.fill(x, y, 1, h, c);
        self.fill(x + w - 1, y, 1, h, c);
    }

    fn glyph(&mut self, x: i32, y: i32, rows: &[u8; 8], c: u32) {
        for (i, row) in rows.iter().enumerate() {
            for bit in (0..8).filter(|b| row >> b & 1 == 1) {
                self.px[((y + i as i32) * W + x + bit) as usize] = c;
            }
        }
    }

    fn text(&mut self, x: i32, y: i32, s: &str, c: u32) {
        for (i, ch) in s.chars().enumerate() {
            self.glyph(x + i as i32 * 8, y, BASIC_LEGACY.get(ch as usize).unwrap_or(&BASIC_LEGACY['?' as usize]), c);
        }
    }

    /// A row of blocks, filled from `a` to `b` (each 0 to 1), with a handle at `at`.
    fn bar(&mut self, x: i32, y: i32, w: i32, [a, b, at]: [f32; 3], fill: u32, handle: u32) {
        let [a, b, at] = [a, b, at].map(|t| (t * w as f32).round() as i32);
        for px in (0..w).filter(|p| p % 8 != 7) {
            for py in 0..8 {
                let c = if (a..b).contains(&px) { fill } else if (px + py) % 2 == 0 { DIM } else { continue };
                self.px[((y + py) * W + x + px) as usize] = c;
            }
        }
        self.fill(x + at.clamp(1, w - 2) - 2, y - 2, 5, 12, NIGHT);
        self.fill(x + at.clamp(1, w - 2) - 1, y - 1, 3, 10, handle);
    }

    fn button(&mut self, s: &Spot, label: &str, on: bool) {
        let (hot, down) = (self.hover == Some(s.item), self.held == Some(s.item));
        let asking = self.asking(s.item);
        let label = if asking { "SURE?" } else { label };
        let (back, line, ink) = if !self.enabled(s.item) {
            (NIGHT, DIM, DIM)
        } else if asking {
            (LAMP, LAMP, NIGHT)
        } else if on || down {
            (ICE, ICE, NIGHT)
        } else if hot {
            (DUSK, WHITE, WHITE)
        } else {
            (DUSK, ICE, TEXT)
        };
        self.fill(s.x, s.y, s.w, s.h, back);
        self.frame(s.x, s.y, s.w, s.h, line);
        if self.focus == Some(s.item) {
            self.frame(s.x - 2, s.y - 2, s.w + 4, s.h + 4, LAMP);
        }
        self.text(s.x + (s.w - label.len() as i32 * 8) / 2, s.y + (s.h - 7) / 2, label, ink);
    }

    fn switch(&mut self, y: i32, on: bool) {
        for (label, x, w, lit) in [("ON", CONTROL, 24, on), ("OFF", CONTROL + 26, 32, !on)] {
            if lit {
                self.fill(x, y - 2, w, 12, if on { ICE } else { MUTED });
            }
            self.text(x + 4, y, label, if lit { NIGHT } else { MUTED });
        }
    }

    fn row(&mut self, s: &Spot, label: &str, changed: bool) -> i32 {
        let focused = self.focus == Some(s.item);
        if focused || self.hover == Some(s.item) {
            self.fill(s.x, s.y, s.w, s.h, DUSK);
        }
        if changed {
            self.fill(LEFT - 5, s.y + 7, 2, 2, MUTED);
        }
        self.text(LEFT, s.y + 4, label, if focused { LAMP } else { TEXT });
        s.y + 4
    }

    fn setting(&mut self, s: &Spot, i: usize) {
        let (d, v) = (&DEFS[i], self.cfg.get(i));
        let y = self.row(s, d.label, v != d.default);
        match &d.kind {
            Kind::Slider(lo, hi, _, unit) => {
                let part = |v: f32| (v - lo) / (hi - lo);
                // Bars that go below zero grow from the middle.
                let zero = part(lo.max(0.0).min(*hi));
                let ends = [part(v).min(zero), part(v).max(zero), part(v)];
                let held = self.held == Some(s.item);
                if *lo < 0.0 {
                    self.fill(CONTROL + (zero * BAR as f32) as i32, y - 3, 1, 14, MUTED);
                }
                self.bar(CONTROL, y, BAR, ends, ICE, if held { LAMP } else { WHITE });
                let typing = self.focus == Some(s.item) && !self.typed.is_empty();
                let value = if typing { format!("{}_", self.typed) } else { format!("{v}{unit}") };
                self.text(CONTROL + BAR + 8, y, &value, if typing { LAMP } else { WHITE });
            }
            Kind::Toggle => self.switch(y, v > 0.5),
            Kind::Choice(names) => {
                let name = names[v as usize];
                self.glyph(CONTROL, y, &LEFT_ARROW, ICE);
                self.text(CONTROL + 12 + (88 - name.len() as i32 * 8) / 2, y, name, WHITE);
                self.glyph(CONTROL + 104, y, &RIGHT_ARROW, ICE);
                self.text(CONTROL + BAR + 16, y, &format!("{}/{}", v as usize + 1, names.len()), MUTED);
            }
            Kind::Color => {
                self.fill(CONTROL, y - 2, 40, 12, v as u32);
                self.frame(CONTROL, y - 2, 40, 12, ICE);
                self.text(CONTROL + 48, y, &format!("{:06X}", v as u32), WHITE);
            }
        }
        if self.idle(i) {
            for y in s.y..s.y + s.h {
                for c in &mut self.px[(y * W + s.x) as usize..(y * W + s.x + s.w) as usize] {
                    *c = (*c >> 1 & 0x7F7F7F) + (NIGHT >> 1 & 0x7F7F7F);
                }
            }
        }
    }

    fn channel(&mut self, s: &Spot, i: usize, shift: u32) {
        let v = self.cfg.get(i) as u32 >> shift & 255;
        let (focused, y) = (self.focus == Some(s.item), s.y + 3);
        let (name, tint) = [("B", 0x6C9BFF), ("G", 0x6FD28A), ("R", 0xF2777A)][shift as usize / 8];
        let handle = if focused || self.held == Some(s.item) { LAMP } else { WHITE };
        self.text(s.x, y, name, if focused { LAMP } else { MUTED });
        self.bar(s.x + 12, y, CHANNEL, [0.0, v as f32 / 255.0, v as f32 / 255.0], tint, handle);
        if focused && !self.typed.is_empty() {
            let typed = format!("{}_", self.typed);
            self.fill(CONTROL + 48, s.y - ROW, 72, ROW, DUSK);
            self.text(CONTROL + 48, s.y - ROW + 4, &typed, LAMP);
        }
    }

    fn help(&self) -> &str {
        let of = |item: Item| match item {
            Tab(i) => TABS[i].2,
            Close => "Closes this menu. It keeps snowing; the menu is next to the clock.",
            Set(i) if self.idle(i) => IDLE,
            Set(i) | Channel(i, _) => DEFS[i].help,
            Preset(_) => "Switches everything but the SCREEN and SYSTEM tabs to this look.",
            Load(_) => "Brings this saved look back.",
            Save(_) => "Keeps the snow as it is now in this slot.",
            NewShapes => "Grows a new set of random clumps.",
            Autostart => "Starts the snow, without this menu, when you sign in to Windows.",
            Show => "Off hides all snow and uses almost nothing. The piles are still there when it comes back.",
            Clear => "Removes all snow that is lying around.",
            Reset => "Puts every setting back to how it came. Your saved looks stay.",
            Quit => "Stops the snow and closes the app.",
        };
        self.note.as_deref().or(self.hover.or(self.focus).map(of)).unwrap_or(HELP)
    }

    /// Paints the whole menu. The result is W x H pixels of 0x00RRGGBB.
    pub fn draw(&mut self) -> &[u32] {
        self.fill(0, 0, W, H, NIGHT);
        self.frame(4, 4, W - 8, H - 8, ICE);
        self.frame(7, 7, W - 14, H - 14, ICE);
        self.fill(W / 2 - 40, 2, 80, 8, NIGHT);
        self.text(W / 2 - 28, 2, "S N O W", WHITE);

        let mut x = 24;
        for (icon, label) in [(None, "TAB PAGE"), (Some([UP_ARROW, DOWN_ARROW]), "PICK"), (Some([LEFT_ARROW, RIGHT_ARROW]), "CHANGE"), (None, "DEL RESET"), (None, "ESC CLOSE")] {
            let wide = label.len() as i32 * 8 + if icon.is_some() { 20 } else { 0 };
            self.fill(x - 5, H - 9, wide + 9, 7, NIGHT);
            if let Some([a, b]) = icon {
                self.glyph(x, H - 10, &a, MUTED);
                self.glyph(x + 8, H - 10, &b, MUTED);
            }
            self.text(x + wide - label.len() as i32 * 8, H - 10, label, MUTED);
            x += wide + 16;
        }

        self.fill(8, 236, W - 16, 1, DIM);
        for (i, line) in wrap(self.help()).iter().take(2).enumerate() {
            self.text(16, 243 + i as i32 * 11, line, TEXT);
        }
        for (i, (name, value)) in ["FPS", "CPU", "RAM"].into_iter().zip(self.stats.clone()).enumerate() {
            let y = 194 + i as i32 * 12;
            self.text(16, y, name, MUTED);
            self.text(100 - value.len() as i32 * 8, y, &value, TEXT);
        }

        for s in &self.spots() {
            match s.item {
                Tab(i) => {
                    let (now, hot) = (self.tab == i, self.hover == Some(s.item));
                    if hot && !now {
                        self.fill(s.x, s.y, s.w, s.h, DUSK);
                    }
                    if now {
                        self.glyph(14, s.y + 4, &RIGHT_ARROW, LAMP);
                    }
                    self.text(28, s.y + 4, TABS[i].0, if now { WHITE } else if hot { TEXT } else { MUTED });
                }
                Close => {
                    let hot = self.hover == Some(Close);
                    self.fill(W - 42, 2, 32, 8, if hot { ICE } else { NIGHT });
                    self.text(W - 38, 2, "[X]", if hot { NIGHT } else { WHITE });
                }
                Set(i) => self.setting(s, i),
                Channel(i, shift) => self.channel(s, i, shift),
                Preset(i) => {
                    let mut look = self.cfg.clone();
                    look.adopt(&Settings::preset(PRESETS[i].1));
                    self.button(s, PRESETS[i].0, look == self.cfg);
                }
                Load(i) => {
                    let what = self.looks[i].as_ref().map(summary);
                    self.text(LEFT, s.y + 4, &format!("{}", i + 1), MUTED);
                    self.text(LEFT + 16, s.y + 4, what.as_deref().unwrap_or("EMPTY"), if what.is_some() { TEXT } else { MUTED });
                    self.button(s, "LOAD", false);
                }
                Save(_) => self.button(s, "SAVE", false),
                NewShapes => self.button(s, "NEW SHAPES", false),
                Autostart => {
                    let y = self.row(s, "AUTOSTART", false);
                    self.switch(y, self.autostart);
                }
                Show => {
                    let y = self.row(s, "SHOW SNOW", false);
                    self.switch(y, self.shown);
                }
                Clear => self.button(s, "CLEAR PILES", false),
                Reset => self.button(s, "RESET ALL", false),
                Quit => self.button(s, "QUIT", false),
            }
        }
        if self.tab == 0 {
            self.text(LEFT, TOP, "ONE-CLICK LOOKS", MUTED);
            self.text(LEFT, TOP + 90, "YOUR LOOKS", MUTED);
        }
        &self.px
    }
}

/// Breaks help text into lines that fit the menu.
fn wrap(text: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split(' ') {
        if lines.last().unwrap().len() + word.len() > (W as usize - 32) / 8 {
            lines.push(String::new());
        }
        *lines.last_mut().unwrap() += &format!("{word} ");
    }
    lines
}

/// Tells saved looks apart without asking the user for names.
fn summary(s: &Settings) -> String {
    let i = index("style").unwrap();
    let Kind::Choice(names) = &DEFS[i].kind else { unreachable!() };
    format!("{}{} {}", ["", "8-BIT ", "24-BIT "][s.pixels as usize], names[s.style as usize], s.amount)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> Panel {
        Panel::new(Settings::default(), Default::default())
    }

    fn click(p: &mut Panel, item: Item, dx: i32) -> Option<Act> {
        let spots = p.spots();
        let s = spots.iter().find(|s| s.item == item).unwrap_or_else(|| panic!("{item:?} is not on this tab"));
        let (x, y) = (s.x + dx.min(s.w - 1), s.y + s.h / 2);
        assert_eq!(p.at(x as f32, y as f32), Some(item), "something else is on top of {item:?}");
        let act = p.press(x as f32, y as f32);
        p.release();
        act
    }

    fn set(key: &str) -> Item {
        Set(index(key).unwrap())
    }

    #[test]
    fn every_setting_can_be_changed_and_reset_with_mouse_and_keyboard() {
        let mut p = panel();
        let mut seen = 0;
        for t in 0..TABS.len() {
            assert_eq!(click(&mut p, Tab(t), 20), None);
            let items: Vec<Item> = p.spots().iter().map(|s| s.item).filter(|i| matches!(i, Set(_) | Channel(..))).collect();
            for item in items {
                let (Set(i) | Channel(i, _)) = item else { unreachable!() };
                seen += matches!(item, Set(_)) as usize;
                if !p.selectable(item) {
                    continue;
                }
                let before = p.cfg.clone();
                // The far end of the bar, or the right arrow, or anywhere on a switch
                click(&mut p, item, if let Channel(..) = item { 40 } else { CONTROL - LEFT + 6 + BAR });
                if p.cfg == before {
                    click(&mut p, item, CONTROL - LEFT + 8);
                }
                assert_ne!(p.cfg, before, "a click does not change {}", DEFS[i].key);
                p.key(Key::Reset);
                assert_eq!(p.cfg, before, "Delete does not reset {}", DEFS[i].key);
                let moved = [1.0, -1.0].into_iter().any(|n| {
                    p.key(Key::Side(n));
                    p.cfg != before
                });
                assert!(moved, "arrow keys do not change {}", DEFS[i].key);
                let s = p.spots().into_iter().find(|s| s.item == item).unwrap();
                p.right_click((s.x + 9) as f32, (s.y + 8) as f32);
                assert_eq!(p.cfg, before, "right-click does not reset {}", DEFS[i].key);
            }
        }
        assert_eq!(seen, DEFS.len(), "a setting is missing from the menu");
    }

    #[test]
    fn everything_fits_and_nothing_overlaps() {
        for t in 0..TABS.len() {
            let mut p = panel();
            p.tab = t;
            let spots = p.spots();
            for (i, a) in spots.iter().enumerate() {
                assert!(a.x >= 8 && a.x + a.w <= W && a.y >= 0 && a.y + a.h <= 236, "{:?} sticks out", a.item);
                for b in &spots[i + 1..] {
                    let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                    assert!(apart, "{:?} overlaps {:?}", a.item, b.item);
                }
            }
            p.draw();
        }
        let help = DEFS.iter().map(|d| d.help).chain(TABS.iter().map(|t| t.2)).chain([HELP, IDLE]);
        help.for_each(|h| assert!(h.is_ascii() && wrap(h).len() <= 2, "does not fit in two lines: {h}"));
        for d in DEFS {
            assert!(d.label.len() <= 14, "{} is too long", d.label);
            if let Kind::Slider(lo, hi, step, unit) = d.kind {
                let longest = [lo, hi, lo + step].map(|v| format!("{v}{unit}").len()).into_iter().max().unwrap();
                assert!(longest <= 10, "{} has values {longest} letters long", d.key);
                assert!((lo / step).fract() == 0.0 && (hi / step).fract() == 0.0, "{} ends between two steps", d.key);
            }
        }
    }

    #[test]
    fn typed_numbers_and_colors() {
        let mut p = panel();
        p.turn_to(1);
        let kind = |p: &mut Panel, s: &str| s.chars().for_each(|c| _ = p.key(Key::Char(c)));
        click(&mut p, set("amount"), 10);
        kind(&mut p, "1x23z4");
        p.key(Key::Enter);
        assert_eq!(p.cfg.amount, 1234.0);
        kind(&mut p, "999999");
        p.key(Key::Enter);
        assert_eq!(p.cfg.amount, 4000.0);
        kind(&mut p, "5");
        assert_eq!(p.key(Key::Escape), None);
        assert_eq!(p.cfg.amount, 4000.0);
        assert_eq!(p.key(Key::Escape), Some(Act::Close));
        p.turn_to(2);
        click(&mut p, Channel(index("color_a").unwrap(), 8), 50);
        kind(&mut p, "ff8001");
        p.key(Key::Enter);
        assert_eq!(p.cfg.color_a, 0xFF8001 as f32);
        kind(&mut p, "7");
        p.key(Key::Enter);
        assert_eq!(p.cfg.color_a, 0xFF0701 as f32);
    }

    #[test]
    fn presets_and_dangerous_buttons() {
        let mut p = panel();
        p.cfg.fps = 2.0;
        assert_eq!(click(&mut p, Preset(4), 5), None);
        assert_eq!((p.cfg.pixels, p.cfg.fps), (1.0, 2.0));
        assert_eq!(click(&mut p, Load(0), 5), None);
        assert_eq!(p.cfg.pixels, 1.0, "an empty slot must do nothing");
        p.turn_to(8);
        click(&mut p, Reset, 5);
        assert_eq!(p.cfg.pixels, 1.0, "reset must ask first");
        click(&mut p, Show, 5);
        assert!(!p.shown);
        click(&mut p, Reset, 5);
        assert_eq!(p.cfg, Settings::default());
        assert_eq!(click(&mut p, Clear, 5), Some(Act::Clear));
        assert_eq!(click(&mut p, Autostart, 5), Some(Act::Autostart(true)));
        assert_eq!(click(&mut p, Quit, 5), Some(Act::Quit));
    }

    /// Draws every tab for a person to look at: SNOW_PICTURES=folder cargo test -- --ignored tabs
    #[test]
    #[ignore = "writes pictures"]
    fn tabs() {
        let out = std::env::var("SNOW_PICTURES").expect("set SNOW_PICTURES to a folder");
        let mut p = panel();
        p.stats = ["120", "0.2%", "46 MB"].map(String::from);
        p.looks[0] = Some(Settings::preset(PRESETS[5].1));
        p.looks[1] = Some(Settings::preset(PRESETS[1].1));
        for t in 0..TABS.len() {
            p.turn_to(t);
            // Also shows the WIND tab as it looks when most of it does nothing
            p.cfg.pixels = (t == 3 || t == 4) as u8 as f32;
            let (item, x) = p.spots().iter().filter(|s| p.selectable(s.item)).map(|s| (s.item, s)).nth(1).map(|(i, s)| (i, [s.x + 4, s.y + 6])).unwrap();
            p.focus = Some(item);
            p.point(x[0] as f32, (x[1] + 2 * ROW) as f32);
            let all: Vec<u8> = p.draw().iter().flat_map(|c| (c | 0xFF00_0000).to_le_bytes()).collect();
            std::fs::write(format!("{out}/tab{t}.bgra"), all).unwrap();
        }
    }
}
