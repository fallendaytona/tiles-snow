//! The menu: a book of snow spells, drawn pixel by pixel. This file knows what is where and what it does; art.rs knows how it looks.
//! It only draws into memory, so tests can press every button.

use crate::art::{self, Canvas, Font, GOLD, ICE, INK, NIGHT, PAPER, RUBRIC, RUBY, SEPIA, STONE, Shape, H, W, page_box};
use crate::lang::{self, NAMES, tr};
use crate::settings::{DEFS, Kind, PRESETS, Page, Settings, here, index, path};
use crate::sprites::{Rng, lerp};
use std::{
    io,
    time::{Duration, Instant},
};

/// Everything above this line that is no button drags the window.
const TITLE: i32 = 56;
pub const SLOTS: usize = 5;

/// Where the names of the settings start, and where the page ends
/// Wider than this, what stands on the page stays in its middle: a slider across a whole screen is hard to use.
const WIDEST: i32 = 860;
/// The first row of settings
const TOP: i32 = 137;
const ROW: i32 = 30;
/// The three small sliders of a color, and how far they are apart
const CHANNEL: i32 = 68;
const PITCH: i32 = 98;

const TABS: [(&str, Option<Page>, &str); 9] = [
    ("Presets", None, "One-click looks, and places to keep your own."),
    ("Fall", Some(Page::Fall), "How much snow falls, how fast, and along which path."),
    ("Look", Some(Page::Look), "Shape, size and color of the smooth flakes."),
    ("8-Bit", Some(Page::Pixels), "Flakes grown at random out of single pixels."),
    ("Wind", Some(Page::Wind), "Steady wind, gusts, and wind that follows your music."),
    ("Piles", Some(Page::Piles), "How snow settles on windows and at the bottom of the screen."),
    ("Mouse", Some(Page::Mouse), "How the cursor plays with the snow."),
    ("Screen", Some(Page::Screen), "Where it snows, how smoothly, and when it gets out of the way."),
    ("System", None, here!("Starting with Windows, cleaning up and quitting.", "Starting at login, cleaning up and quitting.")),
];
const IDLE: &str = "Does nothing while pixel snow falls straight. Turn off Fall Straight in the 8-Bit chapter.";
const HELP: &str = "Point at anything to learn what it does. Type a number for an exact value. Right-click resets.";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Tab(usize),
    Close,
    Minimize,
    /// Windows itself takes the clicks on this one, and offers its layouts when the cursor rests on it.
    Maximize,
    /// One setting, by its place in `DEFS`
    Set(usize),
    /// Red, green or blue (16, 8 or 0) of a color setting
    Channel(usize, u32),
    Preset(usize),
    Load(usize),
    Save(usize),
    Delete(usize),
    NewShapes,
    Autostart,
    Show,
    /// Cycles through the languages of the menu
    Language,
    Clear,
    Reset,
    Quit,
}
use Item::*;

/// What main.rs has to do after a click or a key.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Close,
    Minimize,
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
    /// The picture's size in menu px
    w: i32,
    h: i32,
    pub zoomed: bool,
    pub cfg: Settings,
    pub shown: bool,
    pub autostart: bool,
    /// Index into `lang::NAMES`
    lang: usize,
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
    /// Only there while the menu is open
    ink: Option<Box<Ink>>,
}

/// What it takes to draw the menu.
struct Ink {
    /// The empty book, and the picture that is shown
    book: Canvas,
    page: Canvas,
    title: Font,
    body: Font,
    bold: Font,
    head: Font,
    small: Font,
    slant: Font,
    icons: [Shape; 9],
}

fn slot(i: usize) -> String {
    format!("slot{}", i + 1)
}

impl Panel {
    pub fn new(cfg: Settings, looks: [Option<Settings>; SLOTS]) -> Panel {
        Panel {
            w: W,
            h: H,
            zoomed: false,
            cfg,
            shown: true,
            autostart: false,
            lang: lang::load(),
            stats: Default::default(),
            tab: 0,
            focus: None,
            hover: None,
            held: None,
            typed: String::new(),
            armed: None,
            looks,
            note: None,
            ink: None,
        }
    }

    pub fn open(cfg: Settings) -> Panel {
        Panel::new(cfg, std::array::from_fn(|i| Settings::load(&slot(i))))
    }

    /// Tells the user in the help area what went wrong. The system words it in the user's language, but the menu can only write English letters.
    pub fn fail(&mut self, what: &'static str, e: io::Error) {
        let what = tr(self.lang, what);
        let why = e.to_string();
        let code = e.raw_os_error().map_or(String::new(), |n| format!(" ({} error {n})", here!("Windows", "macOS")));
        self.note = Some(if why.is_ascii() { format!("{what}: {why}") } else { format!("{what}: {}{code}", e.kind()) });
    }

    /// Arranges the menu for a picture of this size, but never for less than `W` x `H`.
    pub fn fit(&mut self, w: i32, h: i32) {
        (self.w, self.h) = (w.max(W), h.max(H));
    }

    pub fn size(&self) -> (i32, i32) {
        (self.w, self.h)
    }

    /// The left and right edge of what stands on the page
    fn column(&self) -> (i32, i32) {
        let room = self.w - 294;
        let wide = room.min(WIDEST);
        let left = 246 + (room - wide) / 2;
        (left, left + wide)
    }

    /// Where sliders and switches start, and how wide they are. Their values stand to the right of them.
    fn control(&self) -> (i32, i32) {
        let (left, right) = self.column();
        (left + 158, right - left - 346)
    }

    /// Where the three sliders of a color start
    fn channels(&self) -> i32 {
        self.column().1 - 292
    }

    /// How much taller than its smallest the menu is
    fn down(&self) -> i32 {
        self.h - H
    }

    /// Everything on the current tab that reacts to the mouse. Drawing and clicking share this one list.
    fn spots(&self) -> Vec<Spot> {
        let button = |item, x| Spot { item, x: self.w - x, y: 20, w: 24, h: 24 };
        let mut all = vec![button(Close, 84), button(Maximize, 110), button(Minimize, 136)];
        let (left, right, channels) = (self.column().0, self.column().1, self.channels());
        let mut add = |item, x, y, w, h| all.push(Spot { item, x, y, w, h });
        for i in 0..TABS.len() {
            add(Tab(i), 24, 72 + i as i32 * 40, page_box(self.w, self.h)[0] - 24, 38);
        }
        let (x, wide, mut y) = (left - 18, right + 24 - left, TOP);
        // Three cards to a row, over the whole width
        let card = (right - left) / 3;
        match self.tab {
            0 => {
                for i in 0..PRESETS.len() as i32 {
                    add(Preset(i as usize), left - 14 + i % 3 * (card + 7), TOP + 3 + i / 3 * 86, card, 80);
                }
                for i in 0..SLOTS {
                    let y = TOP + 200 + i as i32 * 27;
                    add(Load(i), right - 316, y, 100, 21);
                    add(Save(i), right - 208, y, 100, 21);
                    add(Delete(i), right - 100, y, 100, 21);
                }
            }
            8 => {
                add(Autostart, x, y, wide, ROW);
                add(Show, x, y + ROW, wide, ROW);
                add(Language, x, y + 2 * ROW, wide, ROW);
                for (i, item) in [Clear, Reset, Quit].into_iter().enumerate() {
                    add(item, left - 6, TOP + 114 + i as i32 * 48, 170, 34);
                }
            }
            t => {
                for (i, d) in DEFS.iter().enumerate().filter(|(_, d)| Some(d.page) == TABS[t].1) {
                    match d.kind {
                        Kind::Color => {
                            add(Set(i), x, y, channels - 8 - x, ROW);
                            for c in 0..3 {
                                add(Channel(i, 16 - 8 * c), channels - 8 + c as i32 * PITCH, y, PITCH, ROW);
                            }
                        }
                        // Shares its row with a button.
                        _ if d.key == "straight" => {
                            add(Set(i), x, y, right - 134 - x, ROW);
                            add(NewShapes, right - 126, y + 4, 126, 22);
                        }
                        _ => add(Set(i), x, y, wide, ROW),
                    }
                    y += ROW;
                }
            }
        }
        all
    }

    /// Is this the button that Windows looks after?
    pub fn maximizes(&self, x: f32, y: f32) -> bool {
        self.at(x, y) == Some(Maximize)
    }

    /// Does dragging at this place move the window?
    pub fn drags(&self, x: f32, y: f32) -> bool {
        y < TITLE as f32 && self.at(x, y).is_none()
    }

    /// Lets go of everything that is only needed to draw.
    pub fn rest(&mut self) {
        self.ink = None;
        self.leave();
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
        !matches!(item, Load(i) | Delete(i) if self.looks[i].is_none())
    }

    /// Can the keyboard select it?
    fn selectable(&self, item: Item) -> bool {
        !matches!(item, Tab(_) | Close | Minimize | Maximize) && self.enabled(item)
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
            Channel(_, shift) => (self.channels() + 14 + (2 - shift as i32 / 8) * PITCH, CHANNEL),
            _ => self.control(),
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
        let (from, wide) = self.control();
        match item {
            Set(i) => match &DEFS[i].kind {
                // Clicking the name only selects the row.
                Kind::Slider(..) if x < from as f32 - 8.0 || x > (from + wide + 8) as f32 => self.held = None,
                Kind::Slider(..) => self.slide(item, x),
                Kind::Choice(_) if x < from as f32 - 8.0 => {}
                Kind::Choice(_) => self.step(item, if x < (from + 28) as f32 { -1.0 } else { 1.0 }),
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

    /// Can the present look be had back? Then it is a preset or a saved one.
    fn kept(&self) -> bool {
        let same = |look: &Settings| {
            let mut mine = self.cfg.clone();
            mine.adopt(look);
            mine == self.cfg
        };
        self.looks.iter().flatten().any(same) || PRESETS.iter().any(|p| same(&Settings::preset(p.1)))
    }

    fn asking(&self, item: Item) -> bool {
        self.armed.is_some_and(|(i, t)| i == item && t.elapsed() < Duration::from_secs(4))
    }

    fn activate(&mut self, item: Item) -> Option<Act> {
        match item {
            Tab(i) => self.turn_to(i),
            Close => return Some(Act::Close),
            Minimize => return Some(Act::Minimize),
            Set(_) if Self::is_slider(item) => {}
            Set(_) => self.edit(item, |v, _, hi, _| if hi == 1.0 { 1.0 - v } else { v + 1.0 }),
            Preset(i) if self.kept() || self.sure(item) => self.cfg.adopt(&Settings::preset(PRESETS[i].1)),
            Load(i) if self.enabled(item) && (self.kept() || self.sure(item)) => {
                if let Some(look) = &self.looks[i] {
                    self.cfg.adopt(look);
                }
            }
            Save(i) => {
                if self.looks[i].is_none() || self.sure(item) {
                    match self.cfg.save(&slot(i)) {
                        Ok(()) => self.note = Some(tr(self.lang, "Saved in slot {}.").replacen("{}", &(i + 1).to_string(), 1)),
                        Err(e) => self.fail("Could not save this look", e),
                    }
                    self.looks[i] = Settings::load(&slot(i));
                }
            }
            Delete(i) if self.enabled(item) && self.sure(item) => {
                match std::fs::remove_file(path(&slot(i))) {
                    Ok(()) => self.note = Some(tr(self.lang, "Slot {} is empty again.").replacen("{}", &(i + 1).to_string(), 1)),
                    Err(e) => self.fail("Could not delete this look", e),
                }
                self.looks[i] = Settings::load(&slot(i));
            }
            NewShapes => return Some(Act::NewShapes),
            Autostart => return Some(Act::Autostart(!self.autostart)),
            Show => self.shown = !self.shown,
            Language => {
                self.lang = (self.lang + 1) % NAMES.len();
                if let Err(e) = lang::save(self.lang) {
                    self.fail("Could not save the language", e);
                }
            }
            Clear => return Some(Act::Clear),
            Reset => {
                if self.sure(item) {
                    self.cfg = Settings::default();
                }
            }
            Quit => return Some(Act::Quit),
            Maximize | Preset(_) | Load(_) | Delete(_) | Channel(..) => {}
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
        let color = match item {
            Channel(i, _) | Set(i) if matches!(DEFS[i].kind, Kind::Color) => Some(i),
            _ => None,
        };
        if let (Some(i), 6, Ok(c)) = (color, typed.len(), u32::from_str_radix(&typed, 16)) {
            self.cfg.set(i, c as f32);
        } else if let Ok(v) = typed.parse::<f32>() {
            self.edit(item, |_, lo, hi, _| v.clamp(lo, hi));
        }
    }

    /// Text pasted into the menu. A color takes a hex code such as `#1E90FF`; anything else is ignored.
    pub fn paste(&mut self, text: &str) {
        let Some(Set(i) | Channel(i, _)) = self.focus else { return };
        let hex = text.trim().trim_start_matches('#');
        if !matches!(DEFS[i].kind, Kind::Color) || hex.len() != 6 {
            return;
        }
        if let Ok(c) = u32::from_str_radix(hex, 16) {
            self.typed.clear();
            self.cfg.set(i, c as f32);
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
            (Key::Char(c), Some(Set(i))) if matches!(DEFS[i].kind, Kind::Color) => {
                if self.typed.len() < 6 && c.is_ascii_hexdigit() {
                    self.typed.push(c.to_ascii_uppercase());
                }
            }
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

    /// What an item does, in a sentence or two.
    fn about(&self, item: Item) -> &'static str {
        tr(self.lang, self.english(item))
    }

    fn english(&self, item: Item) -> &'static str {
        match item {
            Tab(i) => TABS[i].2,
            Close => here!("Closes this menu. It keeps snowing; the menu is next to the clock.", "Closes this menu. It keeps snowing; the menu is in the menu bar."),
            Minimize => here!("Puts this menu away on the taskbar.", "Puts this menu away in the Dock."),
            Maximize => "Fills the screen with this menu, or gives it back its size.",
            Set(i) if self.idle(i) => IDLE,
            Set(i) | Channel(i, _) => DEFS[i].help,
            Preset(_) | Load(_) if self.asking(item) => "The snow as it is now is not saved anywhere. Press again to replace it, or save it below first.",
            Preset(_) => "Switches everything but the Screen and System chapters to this look.",
            Load(_) => "Brings this saved look back.",
            Save(_) => "Keeps the snow as it is now in this slot.",
            Delete(_) if self.asking(item) => "This saved look will be gone for good. Press again to delete it.",
            Delete(_) => "Throws this saved look away. It asks first.",
            NewShapes => "Grows a new set of random clumps.",
            Autostart => here!("Starts the snow, without this menu, when you sign in to Windows.", "Starts the snow, without this menu, when you log in to your Mac."),
            Show => "Off hides all snow and uses almost nothing. The piles are still there when it comes back.",
            Clear => "Removes all snow that is lying around.",
            Reset => "Puts every setting back to how it came. Saved looks stay.",
            Quit => "Stops the snow and closes the app.",
            Language => "Changes the words of this menu. Presets and saved looks keep their own settings.",
        }
    }

    /// Paints the whole menu. The result is `size()` pixels of 0x00RRGGBB.
    pub fn draw(&mut self) -> &[u32] {
        let mut ink = self.ink.take().unwrap_or_else(|| {
            let title = Font::new(32, true, false);
            let book = art::book(&title, self.w, self.h);
            let font = |size, bold, slant| Font::new(size, bold, slant);
            Box::new(Ink {
                page: book.clone(),
                book,
                title,
                body: font(17, false, false),
                bold: font(16, true, false),
                head: font(26, true, false),
                small: font(14, false, false),
                slant: font(16, false, true),
                icons: art::icons(),
            })
        });
        if (ink.book.w, ink.book.h) != (self.w, self.h) {
            ink.book = art::book(&ink.title, self.w, self.h);
            ink.page = ink.book.clone();
        }
        ink.page.pixels.copy_from_slice(&ink.book.pixels);
        self.paint(&mut ink);
        &self.ink.insert(ink).page.pixels
    }

    fn paint(&self, k: &mut Ink) {
        self.chapters(k);
        // The head of the page: the chapter's picture in a painted square, its name, and what it is about
        let (name, _, about) = TABS[self.tab];
        let (name, about) = (tr(self.lang, name), tr(self.lang, about));
        let ((left, right), down) = (self.column(), self.down());
        let (at, wide) = (left - 14, right - left + 14);
        k.page.fade(at, 77, 42, 42, &[NIGHT[0], NIGHT[1], NIGHT[3]]);
        k.page.edge(at - 1, 76, 44, 44, &GOLD);
        k.page.halo(at + 20, 97);
        k.page.icon(&k.icons[self.tab], at + 20, 97, Some(&GOLD));
        k.page.text(&k.head, left + 42, 98, name, INK);
        k.page.text(&k.slant, left + 42, 117, about, SEPIA);
        k.page.rule(at, 129, wide, SEPIA);
        // Fills the free space on the pages that have some
        let end = self.spots().iter().filter(|s| !matches!(s.item, Tab(_) | Close | Minimize | Maximize)).map(|s| s.y + s.h).max().unwrap_or(0);
        let r = ((462 + down - end) / 2).min(110);
        if self.tab == 8 {
            k.page.watermark(right - 90, 368 + down, 86);
        } else if r > 60 {
            k.page.watermark(right - 24 - r, 466 + down - r, r);
        }
        // And its foot: what the thing under the cursor does
        k.page.rule(at, 477 + down, wide, SEPIA);
        let help = self.note.as_deref().or(self.hover.or(self.focus).map(|i| self.about(i))).unwrap_or(tr(self.lang, HELP));
        for (i, line) in wrap(&k.slant, help, wide - 8).iter().take(2).enumerate() {
            k.page.text(&k.slant, at + 8, 498 + down + i as i32 * 19, line, INK);
        }

        for s in &self.spots() {
            let hot = self.hover == Some(s.item);
            match s.item {
                Tab(_) => {}
                Close | Minimize | Maximize => {
                    let (x, y, gold) = (s.x + 12, s.y + 12, GOLD[if hot { 0 } else { 1 }]);
                    let lit: &[u32; 5] = if s.item == Close { &RUBY } else { &ICE };
                    k.page.gem(x, y, 21, 21, if hot { lit } else { &NIGHT });
                    let gold = if hot && s.item != Close { NIGHT[4] } else { gold };
                    match s.item {
                        Close => (-4..=4).for_each(|d| [(d, d), (d, -d)].into_iter().for_each(|(i, j)| k.page.fill(x + i, y + j, 2, 1, gold))),
                        Minimize => k.page.fill(x - 4, y + 3, 10, 2, gold),
                        // Two sheets, one behind the other
                        _ if self.zoomed => {
                            k.page.frame(x - 2, y - 5, 8, 8, gold);
                            k.page.fill(x - 5, y - 2, 8, 8, NIGHT[2]);
                            k.page.frame(x - 5, y - 2, 8, 8, gold);
                        }
                        _ => {
                            k.page.frame(x - 4, y - 4, 10, 10, gold);
                            k.page.fill(x - 4, y - 3, 10, 1, gold);
                        }
                    }
                }
                Set(i) => self.setting(k, s, i),
                Channel(i, shift) => self.channel(k, s, i, shift),
                Preset(i) => self.card(k, s, i),
                Load(i) => {
                    let what = self.looks[i].as_ref().map(|look| summary(self.lang, look));
                    k.page.centered(&k.bold, left + 6, s.y + 17, ["I", "II", "III", "IV", "V"][i], RUBRIC);
                    k.page.text(if what.is_some() { &k.body } else { &k.slant }, left + 26, s.y + 17, what.as_deref().unwrap_or(tr(self.lang, "Empty")), if what.is_some() { INK } else { SEPIA });
                    self.button(k, s, tr(self.lang, "Load"));
                }
                Save(_) => self.button(k, s, tr(self.lang, "Save")),
                Delete(_) => self.button(k, s, tr(self.lang, "Delete")),
                NewShapes => self.button(k, s, tr(self.lang, "New Shapes")),
                Autostart | Show => {
                    let (label, on) = if s.item == Show { ("Show Snow", self.shown) } else { ("Autostart", self.autostart) };
                    self.row(k, s, tr(self.lang, label), false);
                    switch(k, self.control().0, s.y + ROW / 2, on, self.lang);
                }
                Language => {
                    self.row(k, s, tr(self.lang, "Language"), false);
                    k.page.text(&k.bold, self.control().0, s.y + ROW / 2 + 5, NAMES[self.lang], INK);
                }
                Clear | Reset | Quit => {
                    let label = match s.item { Clear => "Clear Piles", Reset => "Reset All", _ => "Quit" };
                    self.button(k, s, tr(self.lang, label));
                    k.page.text(&k.slant, s.x + s.w + 18, s.y + 22, self.about(s.item), SEPIA);
                }
            }
        }
        if self.tab == 0 {
            k.page.text(&k.bold, left - 6, TOP + 191, tr(self.lang, "Your own looks"), INK);
        }
    }

    /// The list of chapters on the cover, the readout below it and the keys.
    fn chapters(&self, k: &mut Ink) {
        let (page, down) = (page_box(self.w, self.h), self.down());
        for s in self.spots() {
            let Tab(i) = s.item else { continue };
            let (y, mid) = (s.y, s.y + s.h / 2);
            if self.tab == i {
                // A ribbon of the same paper, with a notch at its end
                for dy in 0..s.h - 4 {
                    let notch = 9 - (dy - (s.h - 5) / 2).abs() * 9 / ((s.h - 5) / 2);
                    let (l, r) = (s.x + 4 + notch, page[0] + 9);
                    k.page.fill(l, y + 2 + dy, r - l, 1, if dy < 2 { PAPER[0] } else if dy > s.h - 8 { PAPER[2] } else { PAPER[1] });
                    k.page.fill(l - 1, y + 2 + dy, 2, 1, GOLD[2]);
                }
                k.page.fill(s.x + 4, y + 1, page[0] - s.x - 4, 1, GOLD[2]);
                k.page.fill(s.x + 4, y + s.h - 2, page[0] - s.x - 4, 1, GOLD[3]);
                k.page.icon(&k.icons[i], s.x + 32, mid, None);
                k.page.text(&k.bold, s.x + 54, mid + 6, tr(self.lang, TABS[i].0), INK);
                continue;
            }
            let hot = self.hover == Some(s.item);
            if hot {
                k.page.tint([s.x + 6, y + 3, s.w - 12, s.h - 6], 0x6F7DD0, 0.35, 40);
            }
            k.page.icon(&k.icons[i], s.x + 32, mid, Some(&GOLD));
            k.page.text(&k.bold, s.x + 55, mid + 7, tr(self.lang, TABS[i].0), NIGHT[4]);
            k.page.text(&k.bold, s.x + 54, mid + 6, tr(self.lang, TABS[i].0), GOLD[if hot { 0 } else { 1 }]);
        }
        for (i, (name, value)) in ["FPS", "CPU", "RAM"].into_iter().zip(&self.stats).enumerate() {
            let y = 474 + down + i as i32 * 22;
            k.page.text(&k.small, 50, y, tr(self.lang, name), 0x97A3DC);
            k.page.text(&k.small, 176 - k.small.wide(value), y, value, 0xE9E2CF);
            if i < 2 {
                (50..176).step_by(3).for_each(|x| k.page.set(x, y + 7, 0x4C5796));
            }
        }
        let keys = [("Tab", "chapter"), ("^v", "choose"), ("<>", "change"), ("Del", "reset"), ("Esc", "close")];
        let cap = |k: &Ink, key: &str| if key.len() == 2 { 32 } else { k.small.wide(key) + 14 };
        let all: i32 = keys.iter().map(|(key, what)| cap(k, key) + 7 + k.small.wide(tr(self.lang, what))).sum::<i32>() + 26 * 4;
        let mut x = page[0] + (page[2] - all) / 2;
        for (key, what) in keys {
            let w = cap(k, key);
            k.page.fill(x, 557 + down, w, 19, NIGHT[3]);
            k.page.edge(x, 557 + down, w, 19, &[GOLD[2], GOLD[3], GOLD[3], GOLD[4], NIGHT[4]]);
            match key {
                "^v" | "<>" => {
                    for n in 0..5 {
                        // Two small triangles
                        for m in -n..=n {
                            let points = if key == "^v" { [(x + 10 + m, 564 + n), (x + 21 + m, 568 - n)] } else { [(x + 7 + n, 566 + m), (x + 24 - n, 566 + m)] };
                            points.iter().for_each(|&(x, y)| k.page.set(x, y + down, GOLD[1]));
                        }
                    }
                }
                _ => _ = k.page.text(&k.small, x + 7, 571 + down, key, GOLD[1]),
            }
            x = k.page.text(&k.small, x + w + 7, 571 + down, tr(self.lang, what), 0x97A3DC) + 26;
        }
    }

    /// The band under a row, its name, and a mark in front of it. A stone of gold means changed, a red one chosen.
    fn row(&self, k: &mut Ink, s: &Spot, label: &str, changed: bool) {
        let mine = |item: Option<Item>| match (item, s.item) {
            (Some(Channel(a, _)), Set(b)) => a == b,
            (item, me) => item == Some(me),
        };
        let focused = mine(self.focus);
        if focused || mine(self.hover) {
            k.page.tint([s.x, s.y + 1, self.column().1 + 6 - s.x, ROW - 2], 0xFFFFFF, 0.55, 14);
        }
        let (mid, left) = (s.y + ROW / 2, self.column().0);
        if focused {
            k.page.gem(left - 10, mid, 7, 7, &RUBY);
        } else if changed {
            k.page.gem(left - 10, mid, 5, 5, &GOLD);
        }
        k.page.text(&k.body, left, mid + 5, label, if focused { RUBRIC } else { INK });
    }

    fn setting(&self, k: &mut Ink, s: &Spot, i: usize) {
        let (d, v, mid) = (&DEFS[i], self.cfg.get(i), s.y + ROW / 2);
        let (at, wide) = self.control();
        let after = at + wide + 24;
        let (hot, held) = (self.hover == Some(s.item), self.held == Some(s.item));
        self.row(k, s, tr(self.lang, d.label), v != d.default);
        match &d.kind {
            Kind::Slider(lo, hi, _, unit) => {
                let part = |v: f32| (v - lo) / (hi - lo);
                // Bars that go below zero grow from the middle.
                let zero = part(lo.max(0.0).min(*hi));
                slider(k, [at, mid, wide], [part(v).min(zero), part(v).max(zero), part(v)], &ICE, hot || held);
                if *lo < 0.0 {
                    k.page.gem(at + (zero * wide as f32) as i32, mid + 9, 3, 3, &GOLD);
                }
                let typing = self.focus == Some(s.item) && !self.typed.is_empty();
                let value = if typing { format!("{}_", self.typed) } else { format!("{v}{}", tr(self.lang, *unit)) };
                k.page.text(&k.bold, after, mid + 5, &value, if typing { RUBRIC } else { INK });
            }
            Kind::Toggle => switch(k, at, mid, v > 0.5, self.lang),
            Kind::Choice(names) => {
                k.page.tint([at + 14, mid - 11, wide - 28, 23], PAPER[0], 0.8, 30);
                let point = art::arrow(13);
                let tones = if hot { &GOLD } else { &[GOLD[1], GOLD[2], GOLD[2], GOLD[3], GOLD[4]] };
                k.page.metal(&point, at + 4, mid - 6, [true, false], tones);
                k.page.metal(&point, at + wide - 11, mid - 6, [false; 2], tones);
                k.page.centered(&k.bold, at + wide / 2, mid + 5, tr(self.lang, names[v as usize]), INK);
                for n in 0..names.len() as i32 {
                    let now = n == v as i32;
                    k.page.gem(after + 6 + n * 15, mid, if now { 9 } else { 5 }, if now { 9 } else { 5 }, if now { &ICE } else { &STONE });
                }
            }
            Kind::Color => {
                let focused = matches!(self.focus, Some(Set(at) | Channel(at, _)) if at == i);
                let typing = focused && !self.typed.is_empty();
                k.page.fill(at + 2, mid - 9, 44, 18, v as u32);
                k.page.edge(at, mid - 11, 48, 22, &GOLD);
                let code = if typing { format!("{}_", self.typed) } else { format!("#{:06X}", v as u32) };
                k.page.text(&k.bold, at + 62, mid + 5, &code, if typing { RUBRIC } else { INK });
                if focused {
                    k.page.frame(at + 56, mid - 11, 92, 22, RUBRIC);
                }
            }
        }
        if self.idle(i) {
            // Mostly paper again
            for y in s.y..s.y + s.h {
                for at in (y * self.w + s.x) as usize..(y * self.w + s.x + s.w) as usize {
                    let half = |a: u32, b: u32| (a >> 1 & 0x7F7F7F) + (b >> 1 & 0x7F7F7F);
                    let faint = half(k.page.pixels[at], k.book.pixels[at]);
                    k.page.pixels[at] = half(faint, half(faint, k.book.pixels[at]));
                }
            }
        }
    }

    fn channel(&self, k: &mut Ink, s: &Spot, i: usize, shift: u32) {
        let v = (self.cfg.get(i) as u32 >> shift & 255) as f32 / 255.0;
        let (mid, focused) = (s.y + ROW / 2, self.focus == Some(s.item));
        let (name, tones) = [
            ("B", [0xE0E8FF, 0x9DB6FF, 0x5B7FE8, 0x3250A8, 0x18264F]),
            ("G", [0xE4FFE0, 0x9BE59A, 0x4FAE5C, 0x2D7340, 0x143821]),
            ("R", [0xFFE4DC, 0xFFA595, 0xDE5A4E, 0x97303A, 0x44141F]),
        ][shift as usize / 8];
        let x = self.channels() + (2 - shift as i32 / 8) * PITCH;
        k.page.text(&k.bold, x - 3, mid + 5, name, if focused { RUBRIC } else { SEPIA });
        slider(k, [x + 14, mid, CHANNEL], [0.0, v, v], &tones, focused || self.hover == Some(s.item) || self.held == Some(s.item));
    }

    fn button(&self, k: &mut Ink, s: &Spot, label: &'static str) {
        let (hot, down, asking) = (self.hover == Some(s.item), self.held == Some(s.item), self.asking(s.item));
        let label = if asking { tr(self.lang, "Sure?") } else { label };
        if !self.enabled(s.item) {
            k.page.frame(s.x + 2, s.y + 2, s.w - 4, s.h - 4, PAPER[3]);
            k.page.centered(&k.bold, s.x + s.w / 2, s.y + s.h / 2 + 5, label, PAPER[4]);
            return;
        }
        let back = match (asking, down, hot) {
            (true, ..) => [RUBY[2], RUBY[3], RUBY[3]],
            (_, true, _) => [NIGHT[4], NIGHT[3], NIGHT[2]],
            (_, _, true) => [0x4A56A6, 0x39428A, NIGHT[1]],
            _ => [NIGHT[0], NIGHT[1], NIGHT[3]],
        };
        k.page.fill(s.x + 2, s.y + s.h + 1, s.w - 2, 1, PAPER[3]);
        k.page.fade(s.x, s.y, s.w, s.h, &back);
        k.page.edge(s.x, s.y, s.w, s.h, &GOLD);
        if self.focus == Some(s.item) {
            k.page.frame(s.x - 3, s.y - 3, s.w + 6, s.h + 6, RUBRIC);
        }
        let (mid, y) = (s.x + s.w / 2, s.y + s.h / 2 + 5 + down as i32);
        k.page.centered(&k.bold, mid + 1, y + 1, label, NIGHT[4]);
        k.page.centered(&k.bold, mid, y, label, GOLD[if hot || asking { 0 } else { 1 }]);
    }

    /// A look, painted small: its flakes, its wind and how high it lies.
    fn card(&self, k: &mut Ink, s: &Spot, i: usize) {
        let look = Settings::preset(PRESETS[i].1);
        let mut mine = self.cfg.clone();
        mine.adopt(&look);
        let (now, hot, asking) = (mine == self.cfg, self.hover == Some(s.item), self.asking(s.item));
        let (x, y, w, h) = (s.x + 2, s.y + 2, s.w - 4, 52);
        k.page.fill(s.x + 3, s.y + s.h + 1, s.w - 3, 2, PAPER[3]);
        k.page.fade(x, y, w, h, if hot { &[0x4452A0, 0x2E3878, 0x1E2656] } else { &[NIGHT[0], NIGHT[1], NIGHT[3]] });
        let clip = |px: i32, py: i32| px >= x && px < x + w && py >= y && py < y + h;
        // A small window with snow on it
        let (wx, wy) = (x + w - 86, y + 28);
        k.page.fill(wx, wy, 58, 24, 0x7C89D6);
        k.page.fill(wx + 1, wy + 6, 56, 18, 0x10142C);
        k.page.fill(wx + 1, wy + 1, 56, 4, 0x4A57A4);
        (0..3).for_each(|n| k.page.fill(wx + 45 + n * 4, wy + 2, 2, 2, GOLD[1]));
        for (from, to, base, deep, seed) in [(0, w, y + h, look.max_ground / 10.0, 0.3), (wx - x, wx - x + 58, wy, look.max_window / 8.0, 2.0)] {
            for n in from..to {
                let end = (n - from).min(to - 1 - n) as f32;
                let high = (deep * (0.8 + 0.3 * (n as f32 * 0.07 + seed).sin())).min(if base == wy { 1.0 + end * 1.2 } else { 99.0 }) as i32;
                for q in 1..=high {
                    k.page.set(x + n, base - q, if q > high - 2 { 0xFFFFFF } else { 0xC3D9F6 });
                }
            }
        }
        let mut rng = Rng::new(5 + i as u64);
        for _ in 0..(look.amount / 22.0).clamp(12.0, 80.0) as i32 {
            let (fx, fy, r) = (x + (rng.f() * w as f32) as i32, y + (rng.f() * h as f32) as i32, rng.f());
            let size = lerp(look.size_min, look.size_max, r.powf(1.7)) * 0.4;
            let mut dot = |dx: i32, dy: i32, c: u32| {
                if clip(fx + dx, fy + dy) {
                    k.page.set(fx + dx, fy + dy, c);
                }
            };
            if look.pixels > 0.5 {
                // A tiny clump
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1), (2, 1), (1, -1)].into_iter().take(2 + (r * 5.0) as usize) {
                    dot(dx, dy, if dy > 0 { 0xA8CCFF } else { 0xFFFFFF });
                }
            } else {
                let reach = size as i32 / 2;
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        let far = (dx * dx + dy * dy) as f32;
                        if far <= size * size / 4.0 {
                            dot(dx, dy, if far * 3.0 > size * size / 4.0 { 0xAEBBE6 } else { 0xF6F9FF });
                        }
                    }
                }
                if size < 2.0 {
                    dot(0, 0, 0xDCE5FF);
                }
            }
            if look.wind > 60.0 {
                (1..5).for_each(|n| dot(-n * 2, -n, 0x6F7CBC));
            }
        }
        k.page.fade(x, y + h, w, s.h - h - 4, if asking { &[RUBY[2], RUBY[3]] } else { &[NIGHT[2], NIGHT[3]] });
        k.page.fill(x, y + h, w, 1, GOLD[3]);
        k.page.edge(s.x, s.y, s.w, s.h, if now || hot { &GOLD } else { &[GOLD[1], GOLD[2], GOLD[2], GOLD[3], GOLD[4]] });
        if self.focus == Some(s.item) {
            k.page.frame(s.x - 3, s.y - 3, s.w + 6, s.h + 6, RUBRIC);
        }
        let name = if asking { tr(self.lang, "Sure?") } else { tr(self.lang, PRESETS[i].0) };
        k.page.centered(&k.bold, s.x + s.w / 2 + 1, s.y + s.h - 7, name, NIGHT[4]);
        k.page.centered(&k.bold, s.x + s.w / 2, s.y + s.h - 8, name, GOLD[if now || hot { 0 } else { 1 }]);
        if now {
            k.page.gem(s.x + s.w / 2, s.y, 13, 13, &ICE);
        }
    }
}

/// A groove of dark wood with enamel up to the value, and a crystal to pull. `ends` are where the enamel starts and ends and where
/// the crystal sits, each from 0 to 1.
fn slider(k: &mut Ink, [x, mid, w]: [i32; 3], ends: [f32; 3], tones: &[u32; 5], hot: bool) {
    let [a, b, at] = ends.map(|t| (t * w as f32).round() as i32);
    k.page.fill(x - 2, mid - 3, w + 4, 7, 0x5A3F2A);
    k.page.fill(x - 3, mid - 2, w + 6, 5, 0x5A3F2A);
    for (dy, empty, full) in [(-2, 0x8C6D4A, tones[3]), (-1, 0xB79A6E, tones[1]), (0, 0xC7AC80, tones[2]), (1, 0xC7AC80, tones[2]), (2, 0xD6BE94, tones[3])] {
        k.page.fill(x - 1, mid + dy, w + 2, 1, empty);
        k.page.fill(x + a - (a == 0) as i32, mid + dy, b - a + (a == 0) as i32, 1, full);
    }
    let bright = [0xFFFFFF, 0xE6FBFF, 0x9BE2FF, 0x4A9FE4, tones[4]];
    k.page.gem(x + at, mid, 11, 17, if hot && tones[1] == ICE[1] { &bright } else { tones });
    if hot {
        // It glints.
        for (dx, dy) in [(5, -7), (4, -7), (6, -7), (5, -8), (5, -6)] {
            k.page.set(x + at + dx, mid + dy, 0xFFFFFF);
        }
    }
}

/// A stone in a golden setting. It glows and lies to the right when something is on.
fn switch(k: &mut Ink, x: i32, mid: i32, on: bool, lang: usize) {
    let w = 46;
    for dy in -9..=9i32 {
        // Round ends
        let cut = 9 - ((100 - dy * dy) as f32).sqrt() as i32;
        k.page.fill(x + cut - 1, mid + dy, w - 2 * cut + 2, 1, GOLD[4]);
        k.page.fill(x + cut, mid + dy, w - 2 * cut, 1, GOLD[if dy < -4 { 1 } else if dy < 4 { 2 } else { 3 }]);
        if dy.abs() < 7 {
            let tones = if on { &ICE } else { &STONE };
            k.page.fill(x + cut + 3, mid + dy, w - 2 * cut - 6, 1, if dy < -4 { tones[4] } else if on { tones[3] } else { 0x57493C });
        }
    }
    k.page.gem(if on { x + w - 12 } else { x + 11 }, mid, 15, 15, if on { &ICE } else { &STONE });
    k.page.text(&k.bold, x + w + 14, mid + 5, tr(lang, if on { "On" } else { "Off" }), if on { INK } else { SEPIA });
}

/// Breaks help text into lines that fit the page.
fn wrap(font: &Font, text: &str, wide: i32) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split(' ') {
        if font.wide(lines.last().unwrap()) + font.wide(word) > wide {
            lines.push(String::new());
        }
        *lines.last_mut().unwrap() += &format!("{word} ");
    }
    lines
}

/// Tells saved looks apart without asking the user for names.
fn summary(lang: usize, s: &Settings) -> String {
    let i = index("style").unwrap();
    let Kind::Choice(names) = &DEFS[i].kind else { unreachable!() };
    format!("{}{}, {} {}", tr(lang, ["", "8-bit ", "24-bit "][s.pixels as usize]), tr(lang, names[s.style as usize]), s.amount, tr(lang, "flakes"))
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
                // A color's name is for its hex field and its three channels; the test below covers those.
                if matches!(item, Set(_)) && matches!(DEFS[i].kind, Kind::Color) {
                    continue;
                }
                let before = p.cfg.clone();
                // The far end of the bar, or the right arrow, or anywhere on a switch
                let start = p.spots().iter().find(|s| s.item == item).unwrap().x;
                let (at, wide) = p.control();
                click(&mut p, item, if let Channel(..) = item { 40 } else { at + wide - start });
                if p.cfg == before {
                    click(&mut p, item, at + 2 - start);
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
        let mut p = panel();
        p.draw();
        let ink = p.ink.take().unwrap();
        // The smallest, a wide one, a tall one, and a whole screen
        for (w, h) in [(W, H), (1300, H), (W, 1100), (2560, 1392)] {
            p.fit(w, h);
            assert_eq!(p.draw().len(), (w * h) as usize);
            for t in 0..TABS.len() {
                p.tab = t;
                let spots = p.spots();
                let [x, _, wide, high] = page_box(w, h);
                for (i, a) in spots.iter().enumerate() {
                    assert!(a.x >= 8 && a.x + a.w <= x + wide && a.y >= 8 && a.y + a.h <= 62 + high, "{:?} sticks out at {w}", a.item);
                    for b in &spots[i + 1..] {
                        let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                        assert!(apart, "{:?} overlaps {:?} at {w}", a.item, b.item);
                    }
                }
            }
        }
        p.fit(10, 10);
        assert_eq!(p.size(), (W, H));
        let ((left, right), (at, bar)) = (p.column(), p.control());
        let value = at + bar + 24;
        let help = DEFS.iter().map(|d| d.help).chain(TABS.iter().map(|t| t.2)).chain([HELP, IDLE]);
        help.for_each(|h| assert!(h.is_ascii() && wrap(&ink.slant, h, right - left + 6).len() <= 2, "does not fit in two lines: {h}"));
        for d in DEFS {
            assert!(left + ink.body.wide(d.label) < at - 12, "{} is too long", d.label);
            match &d.kind {
                Kind::Slider(lo, hi, step, unit) => {
                    for v in [*lo, *hi, lo + step] {
                        assert!(value + ink.bold.wide(&format!("{v}{unit}")) <= right + 6, "{}: {v} is too long", d.key);
                    }
                    assert!((lo / step).fract() == 0.0 && (hi / step).fract() == 0.0, "{} ends between two steps", d.key);
                }
                Kind::Choice(names) => names.iter().for_each(|n| assert!(ink.bold.wide(n) < bar - 60, "{n} is too long")),
                _ => {}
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
    fn hex_field_types_and_pastes_colors() {
        let mut p = panel();
        p.turn_to(2);
        click(&mut p, set("color_a"), 10);
        for c in "ff80zz01".chars() {
            p.key(Key::Char(c));
        }
        p.key(Key::Enter);
        assert_eq!(p.cfg.color_a, 0xFF8001 as f32, "letters that are no hex are ignored");
        p.key(Key::Char('1'));
        p.key(Key::Escape);
        assert_eq!(p.cfg.color_a, 0xFF8001 as f32, "Escape drops what was typed");
        p.paste("  #1E90FF\n");
        assert_eq!(p.cfg.color_a, 0x1E90FF as f32);
        p.paste("#12345");
        p.paste("hello world");
        assert_eq!(p.cfg.color_a, 0x1E90FF as f32, "invalid paste changes nothing");
        p.turn_to(1);
        p.paste("#000000");
        assert_eq!(p.cfg.color_a, 0x1E90FF as f32, "a paste without a color field changes nothing");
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

    #[test]
    fn errors_are_told_in_letters_the_menu_has() {
        let mut p = panel();
        p.fail("Could not save", io::Error::new(io::ErrorKind::PermissionDenied, "Zugriff nicht m\u{f6}glich"));
        assert_eq!(p.note.take().unwrap(), "Could not save: permission denied");
        p.fail("Could not save", io::Error::from_raw_os_error(32));
        let note = p.note.unwrap();
        assert!(note.is_ascii() && note.contains("error 32"), "{note}");
    }

    #[test]
    fn a_look_tuned_by_hand_is_not_thrown_away_by_one_click() {
        for item in [Preset(1), Load(0)] {
            let mut p = panel();
            p.looks[0] = Some(Settings::preset(PRESETS[1].1));
            p.cfg.amount = 1234.0;
            click(&mut p, item, 5);
            assert_eq!(p.cfg.amount, 1234.0, "{item:?} must ask first");
            p.draw();
            assert!(wrap(&p.ink.as_ref().unwrap().slant, p.about(item), 612).len() <= 2, "the question does not fit in two lines");
            click(&mut p, item, 5);
            assert_eq!(p.cfg.amount, 260.0);
            click(&mut p, Preset(2), 5);
            assert_eq!(p.cfg.amount, 320.0, "a preset can be had back, so there is nothing to ask");
        }
    }

    /// Draws every tab for a person to look at: SNOW_PICTURES=folder cargo test -- --ignored tabs
    #[test]
    #[ignore = "writes pictures"]
    fn tabs() {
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
            let shoot = |p: &mut Panel, name: String| {
                let all: Vec<u8> = p.draw().iter().flat_map(|c| (c | 0xFF00_0000).to_le_bytes()).collect();
                art::save(&name, p.size().0 as usize, &all);
            };
            shoot(&mut p, format!("tab{t}"));
            match t {
                0 => {
                    click(&mut p, Save(0), 5);
                    p.hover = Some(Close);
                    shoot(&mut p, "sure".into());
                    p.cfg.amount = 1234.0;
                    click(&mut p, Preset(3), 5);
                    shoot(&mut p, "sure-preset".into());
                    p.cfg.amount = DEFS[1].default;
                }
                2 => {
                    click(&mut p, Channel(index("color_b").unwrap(), 8), 30);
                    "8f3a_".chars().for_each(|c| _ = p.key(Key::Char(c)));
                    p.hover = Some(Tab(4));
                    shoot(&mut p, "typing".into());
                    p.key(Key::Escape);
                }
                8 => {
                    p.focus = Some(Reset);
                    p.key(Key::Enter);
                    p.hover = Some(Quit);
                    p.held = Some(Quit);
                    shoot(&mut p, "reset".into());
                }
                _ => {}
            }
        }
        let start = Instant::now();
        for i in 0..90 {
            p.turn_to(i / 10);
            p.draw();
        }
        println!("{:.2} ms per picture", start.elapsed().as_secs_f64() * 1000.0 / 90.0);
    }

    /// Every word of every language fits where the menu puts it. Measured with the fonts the menu draws with.
    #[test]
    fn every_language_fits_the_menu() {
        let (body, bold, slant) = (Font::new(17, false, false), Font::new(16, true, false), Font::new(16, false, true));
        for lang in 0..NAMES.len() {
            let mut p = panel();
            p.lang = lang;
            let name = |w: &'static str| tr(lang, w);
            for d in DEFS.iter() {
                assert!(body.wide(name(d.label)) <= 150, "{lang}: the name {} is too wide", name(d.label));
                assert!(wrap(&slant, name(d.help), 612).len() <= 2, "{lang}: the help of {} takes three lines", d.label);
                if let Kind::Choice(names) = &d.kind {
                    names.iter().for_each(|n| assert!(bold.wide(name(n)) <= 200, "{lang}: the choice {} is too wide", name(n)));
                }
            }
            for (chapter, _, about) in TABS {
                assert!(bold.wide(name(chapter)) <= 120, "{lang}: the chapter {} is too wide", name(chapter));
                assert!(wrap(&slant, name(about), 612).len() <= 2, "{lang}: the text of chapter {chapter} takes three lines");
            }
            for (look, _) in PRESETS {
                assert!(bold.wide(name(look)) <= 180, "{lang}: the look {} is too wide", name(look));
            }
            for word in ["Load", "Save", "Delete"] {
                assert!(bold.wide(name(word)) <= 94, "{lang}: the button {} is too wide", name(word));
            }
            assert!(bold.wide(name("New Shapes")) <= 118, "{lang}: New Shapes is too wide");
            for word in ["Clear Piles", "Reset All", "Quit", "Show Snow", "Autostart", "Language"] {
                assert!(bold.wide(name(word)) <= 150 && body.wide(name(word)) <= 150, "{lang}: {} is too wide", name(word));
            }
            for item in [Close, Minimize, Maximize, Preset(0), Load(0), Save(0), Delete(0), NewShapes, Autostart, Show, Language, Clear, Reset, Quit] {
                assert!(wrap(&slant, p.about(item), 612).len() <= 2, "{lang}: the help of {item:?} takes three lines");
            }
            // Beside the buttons of the System chapter, one line only
            for item in [Clear, Reset, Quit] {
                assert!(slant.wide(p.about(item)) <= 420, "{lang}: the note of {item:?} runs off the page");
            }
            assert!(wrap(&slant, name(IDLE), 612).len() <= 2 && wrap(&slant, name(HELP), 612).len() <= 2, "{lang}: the foot takes three lines");
        }
    }
}
