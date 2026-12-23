//! The snow itself: flakes, wind and the piles they build. Plain numbers only, so it can be tested without a screen.

use crate::settings::Settings;
use crate::sprites::{CRYSTALS, GRID, Rng, Sprite, lerp, make, rgb};
use std::{
    f32::consts::{PI, TAU},
    mem::{replace, take},
    ops::Range,
};

/// Seconds per physics step. The GPU glides flakes between steps, so this does not limit smoothness.
pub const TICK: f32 = 1.0 / 30.0;
/// Loose clumps in the air at once. More than this just vanish, so closing twenty windows stays cheap.
const LOOSE_MAX: usize = 600;
const MELT_EVERY: u32 = 15;
/// Windows 11 rounds window corners; snow starts a little further in, where the edge is flat.
pub const INSET: f32 = 4.0;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Rect {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl Rect {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }

    pub fn covers(&self, o: &Rect) -> bool {
        self.l <= o.l && self.t <= o.t && self.r >= o.r && self.b >= o.b
    }

    pub fn meets(&self, o: &Rect) -> bool {
        self.l < o.r && self.r > o.l && self.t < o.b && self.b > o.t
    }

    pub fn width(&self) -> f32 {
        self.r - self.l
    }
}

/// An open window. Lists of these run from the front window to the back one.
pub struct Win {
    pub id: isize,
    pub rect: Rect,
    /// false when the top edge cannot hold snow, as on a maximized window
    pub ledge: bool,
    /// Index into `World::piles`
    pub pile: Option<usize>,
}

/// What the music did since the last step.
#[derive(Clone, Copy, Default)]
pub struct Music {
    pub level: f32,
    pub beat: bool,
}

/// One flake as the GPU reads it: where it was at the last step and where it is now.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Inst {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub half: [f32; 2],
    pub turn: [f32; 2],
    pub color: [u8; 4],
    /// sprite, hidden behind windows?, width and height in sprite pixels
    pub tile: [u8; 4],
}

/// Snow depth in columns `cell` px wide, measured up from the surface it lies on.
pub struct Pile {
    pub h: Vec<f32>,
    pub cell: f32,
    /// Where this pile starts in the GPU's list of depths
    pub offset: u32,
    pub seed: f32,
    /// Deepest column, as of the last `World::depths`
    pub high: f32,
    /// Snow can slide off the ends, as on a window
    open: bool,
    /// Still settling, and settling fast enough to see
    live: bool,
    sliding: bool,
    flip: bool,
}

impl Pile {
    fn new(width: f32, cell: f32, open: bool, seed: f32) -> Pile {
        Pile { h: vec![0.0; (width / cell).ceil().max(1.0) as usize], cell, offset: 0, seed, high: 0.0, open, live: false, sliding: false, flip: false }
    }

    /// Depth at `x` px from the left end.
    pub fn at(&self, x: f32) -> f32 {
        if x < 0.0 { 0.0 } else { self.h.get((x / self.cell) as usize).copied().unwrap_or(0.0) }
    }

    /// The deepest column `i` may get. It rolls gently so full piles look like drifts, not like a shelf.
    fn cap(&self, i: usize, max: f32) -> f32 {
        let x = i as f32 * self.cell;
        max * (0.78 + 0.13 * (x * 0.011 + self.seed * 6.0).sin() + 0.09 * (x * 0.029 + self.seed * 17.0).sin())
    }

    /// Spreads `vol` square px of snow in a small mound around `x`.
    fn add(&mut self, x: f32, wide: f32, vol: f32, max: f32) {
        let reach = wide * 0.8 + self.cell * 2.0;
        let a = ((x - reach) / self.cell).max(0.0) as usize;
        let b = (((x + reach) / self.cell).max(0.0) as usize + 1).min(self.h.len());
        let part = |i: usize| (1.0 - (((i as f32 + 0.5) * self.cell - x) / reach).powi(2)).max(0.0);
        let sum: f32 = (a..b).map(part).sum();
        if sum <= 0.0 {
            return;
        }
        for i in a..b {
            // Growth slows down near the limit instead of stopping dead.
            let space = ((1.0 - self.h[i] / self.cap(i, max).max(0.1)) * 4.0).clamp(0.0, 1.0);
            self.h[i] += vol * part(i) / sum / self.cell * space;
        }
        self.live = true;
    }

    /// Leaves a landed clump lying on the pile, pixel for pixel.
    fn stamp(&mut self, x: f32, s: &Sprite, max: f32) {
        let a = (x / self.cell - s.w as f32 / 2.0).round() as isize;
        for (k, &n) in s.cols.iter().enumerate() {
            let i = (a + k as isize) as usize;
            if i < self.h.len() && self.h[i] < self.cap(i, max) {
                self.h[i] += n as f32 * self.cell;
            }
        }
        self.live = true;
    }

    /// Lets slopes steeper than `lim` px per column slide, and small bumps sink slowly into the drift around them.
    /// Returns the snow that slid off the left and right ends.
    fn settle(&mut self, lim: f32) -> [f32; 2] {
        let (n, mut off, mut most, mut moved) = (self.h.len(), [0.0; 2], 0.0f32, 0.0f32);
        if !self.live {
            return off;
        }
        let creep = (25.0 * TICK / (self.cell * self.cell)).min(0.3);
        // Going back and forth keeps the slide from favouring one side.
        self.flip = !self.flip;
        for k in 1..n {
            let i = if self.flip { k } else { n - k };
            let d = self.h[i - 1] - self.h[i];
            let (slide, sink) = ((d.abs() - lim).max(0.0), (d.abs() - lim * 0.05).max(0.0));
            if sink > 0.0 {
                let m = (slide * 0.3).max(sink * creep).copysign(d);
                self.h[i - 1] -= m;
                self.h[i] += m;
                most = most.max(slide);
                moved = moved.max(sink);
            }
        }
        if self.open {
            for (end, i) in [0, n - 1].into_iter().enumerate() {
                let over = self.h[i] - lim;
                if over > 0.0 {
                    self.h[i] -= over * 0.3;
                    off[end] = over * 0.3 * self.cell;
                    most = most.max(over);
                }
            }
        }
        self.sliding = most > 0.02;
        self.live = moved.max(most) > 0.02;
        off
    }

    /// Removes up to `depth` px from each column and returns how much snow that was.
    fn take(&mut self, cols: Range<usize>, depth: f32) -> f32 {
        self.live = true;
        let one = |h: &mut f32| {
            let d = h.min(depth);
            *h -= d;
            d
        };
        self.h[cols].iter_mut().map(one).sum::<f32>() * self.cell
    }

    /// Keeps the same snow when the column width changes.
    fn refit(&mut self, width: f32, cell: f32) {
        let mut new = Pile::new(width, cell, self.open, self.seed);
        for (i, h) in new.h.iter_mut().enumerate() {
            *h = self.at((i as f32 + 0.5) * cell);
        }
        new.live = true;
        *self = new;
    }
}

pub struct WinPile {
    pub id: isize,
    pub pile: Pile,
    rect: Rect,
    vel: [f32; 2],
    spill: [f32; 2],
}

/// Which layer a flake falls in.
#[derive(Clone, Copy, PartialEq)]
enum Lane {
    /// In front of every window, down to the bottom
    Front,
    /// The same, but it lands on windows that lie in front of other windows: nothing else can reach those
    FrontSticky,
    /// Slips behind windows, down to the bottom
    Behind,
    /// Lands on the first window it meets
    Land,
}

#[derive(Clone, Copy)]
pub struct Flake {
    /// Its personality. Settings are applied to these numbers, so moving a slider never reshuffles the snow.
    r: [f32; 7],
    /// Middle of its path; the sway is added on top
    mid: [f32; 2],
    pos: [f32; 2],
    was: [f32; 2],
    /// Extra push from the mouse or a beat. For loose clumps, their whole velocity.
    push: [f32; 2],
    phase: f32,
    turn: [f32; 2],
    landed: bool,
    // Worked out from `r` and the settings:
    half: [f32; 2],
    /// Middle to lowest point
    foot: f32,
    fall: f32,
    amp: f32,
    beat: f32,
    spin: f32,
    light: f32,
    color: [u8; 4],
    sprite: u8,
    lane: Lane,
    // For loose clumps:
    vol: f32,
    /// The window it fell off, which it must not land on again
    skip: isize,
}

/// Size on screen of one clump pixel, kept whole so clumps stay crisp.
fn pixel(cfg: &Settings, scale: f32) -> f32 {
    (cfg.pixel * scale).round().max(1.0)
}

fn on(v: f32) -> bool {
    v > 0.5
}

impl Flake {
    fn new(rng: &mut Rng) -> Flake {
        Flake {
            r: [0; 7].map(|_| rng.f()),
            mid: [0.0; 2],
            pos: [0.0; 2],
            was: [0.0; 2],
            push: [0.0; 2],
            phase: rng.f() * TAU,
            turn: [rng.f() * TAU; 2],
            landed: false,
            half: [1.0; 2],
            foot: 0.0,
            fall: 0.0,
            amp: 0.0,
            beat: 0.0,
            spin: 0.0,
            light: 1.0,
            color: [255; 4],
            sprite: 0,
            lane: Lane::Land,
            vol: 0.0,
            skip: 0,
        }
    }

    fn place(&mut self, x: f32, y: f32) {
        self.mid = [x, y];
        self.pos = self.mid;
        self.was = self.mid;
        self.push = [0.0; 2];
        self.landed = false;
    }

    /// Applies the settings to this flake.
    fn style(&mut self, cfg: &Settings, sprites: &[Sprite], scale: f32) {
        let r = self.r;
        let mut fall = cfg.speed * scale * (1.0 + cfg.speed_var / 100.0 * (r[1] - 0.5) * 1.4);
        let mut sway = cfg.sway / 100.0 * (0.5 + r[2]);
        let mut alpha = cfg.opacity / 100.0;
        if on(cfg.bit24) {
            self.clump((r[4] * sprites.len() as f32) as u8, sprites, pixel(cfg, scale));
            let (s, k) = (&sprites[self.sprite as usize], cfg.shape_motion / 100.0);
            fall *= lerp(1.0, s.fall, k);
            sway *= lerp(1.0, s.sway, k);
            self.spin = (r[5] - 0.5) * cfg.px_spin / 100.0 * 5.0;
            if cfg.px_spin == 0.0 {
                self.turn = [0.0; 2];
            }
            self.color = [255; 4];
        } else {
            // More small flakes than big ones, as in real snow.
            let near = r[0].powf(1.7);
            let size = lerp(cfg.size_min.min(cfg.size_max), cfg.size_max.max(cfg.size_min), near) * scale;
            let depth = cfg.depth / 100.0;
            fall *= lerp(1.0 - 0.55 * depth, 1.0 + 0.35 * depth, near);
            alpha *= lerp(1.0 - 0.6 * depth, 1.0, near);
            let crystal = 2 + (r[4] * CRYSTALS as f32) as u8;
            self.sprite = match cfg.shape as u8 {
                0 => 0,
                1 => 1,
                2 => crystal,
                _ => if size > 8.0 * scale { crystal } else { 0 },
            };
            // Soft dots fade out towards their edge, so they are drawn bigger to look the size they are.
            self.half = [size * if self.sprite == 0 { 0.7 } else { 0.5 }; 2];
            self.foot = size * 0.3;
            self.spin = (r[5] - 0.5) * cfg.spin / 100.0 * 2.5;
            let (a, b) = (rgb(cfg.color_a), rgb(cfg.color_b));
            self.color = [lerp(a[0], b[0], r[3]), lerp(a[1], b[1], r[3]), lerp(a[2], b[2], r[3]), 1.0].map(|c| (c * 255.0) as u8);
        }
        self.color[3] = (alpha * 255.0) as u8;
        let (speed, beat, wide) = match cfg.style as u8 {
            1 => (0.85, 3.0, 0.9),
            2 => (0.9, 2.3, 0.9),
            3 => (1.0, 0.0, 0.0),
            4 => (2.4, 3.2, 0.5),
            _ => (1.0, 1.0, 1.0),
        };
        self.fall = fall * speed;
        self.beat = beat * cfg.sway_speed / 100.0 * (0.6 + 0.8 * r[3]);
        self.amp = 24.0 * scale * sway * wide;
        self.light = 0.7 + 0.6 * r[2];
        let u = r[6] * 100.0;
        self.lane = if u < cfg.front * 0.7 {
            Lane::FrontSticky
        } else if u < cfg.front {
            Lane::Front
        } else if u < cfg.front + cfg.behind {
            Lane::Behind
        } else {
            Lane::Land
        };
    }

    fn clump(&mut self, sprite: u8, sprites: &[Sprite], p: f32) {
        let s = &sprites[sprite as usize];
        self.sprite = sprite;
        // One empty pixel all round, see `GRID`.
        self.half = [(s.w + 2) as f32 * p / 2.0, (s.h + 2) as f32 * p / 2.0];
        self.foot = s.h as f32 * p / 2.0;
    }

    fn in_front(&self) -> bool {
        matches!(self.lane, Lane::Front | Lane::FrontSticky)
    }

    fn inst(&self, origin: [f32; 2], sprites: &[Sprite], fine: bool, alpha: f32) -> Inst {
        let s = &sprites[self.sprite as usize];
        let local = |p: [f32; 2]| [p[0] - origin[0], p[1] - origin[1]];
        let size = if fine { [GRID as u8; 2] } else { [s.w as u8 + 2, s.h as u8 + 2] };
        let c = self.color;
        Inst {
            from: local(self.was),
            to: local(self.pos),
            half: self.half,
            turn: self.turn,
            color: [c[0], c[1], c[2], (c[3] as f32 * alpha) as u8],
            tile: [self.sprite, !self.in_front() as u8, size[0], size[1]],
        }
    }
}

/// Everything that is flying around loose, and what is needed to throw more.
struct Air {
    rng: Rng,
    loose: Vec<Flake>,
    sprites: Vec<Sprite>,
    scale: f32,
}

impl Air {
    /// Turns `vol` square px of snow into one falling clump.
    fn throw(&mut self, cfg: &Settings, at: [f32; 2], vel: [f32; 2], vol: f32, skip: isize) {
        if self.loose.len() >= LOOSE_MAX {
            return;
        }
        let mut f = Flake::new(&mut self.rng);
        if on(cfg.bit24) {
            let sprite = (self.rng.f() * self.sprites.len() as f32) as u8;
            f.clump(sprite, &self.sprites, pixel(cfg, self.scale));
            f.turn = [0.0; 2];
        } else {
            let size = (vol * 1.4).sqrt().clamp(3.0, 14.0) * self.rng.range(0.7, 1.1);
            f.sprite = 1;
            f.half = [size / 2.0; 2];
            f.foot = size / 2.0;
            f.color = rgb(cfg.pile_top).map(|c| (c * 255.0) as u8).into_iter().chain([235]).collect::<Vec<_>>().try_into().unwrap();
        }
        f.place(at[0], at[1]);
        f.push = vel;
        f.lane = Lane::Front;
        f.vol = vol;
        f.skip = skip;
        self.loose.push(f);
    }

    /// Breaks up to `depth` px of snow off some columns and lets it fall. `left` and `base` say where the pile lies.
    fn crumble(&mut self, cfg: &Settings, pile: &mut Pile, left: f32, base: f32, cols: Range<usize>, depth: f32, vel: [f32; 2], skip: isize) {
        let wide = ((8.0 * self.scale / pile.cell) as usize).max(cols.len() / 100).max(1);
        for a in cols.clone().step_by(wide) {
            let part = a..(a + wide).min(cols.end);
            let high = pile.h[part.clone()].iter().copied().fold(0.0, f32::max).min(depth);
            let vol = pile.take(part.clone(), depth);
            if vol < 1.0 {
                continue;
            }
            let n = (high / 8.0).ceil().clamp(1.0, 4.0);
            for k in 0..n as usize {
                let x = left + (a as f32 + self.rng.f() * part.len() as f32) * pile.cell;
                let y = base - pile.h[a] - high * (k as f32 + 0.5) / n;
                let v = [vel[0] + self.rng.range(-35.0, 35.0), vel[1] + self.rng.range(-50.0, 10.0)];
                self.throw(cfg, [x, y], v, vol / n, skip);
            }
        }
    }
}

#[derive(Default)]
struct Wind {
    /// Seconds until the next gust, left in this one, and how long it lasts in all
    next: f32,
    left: f32,
    len: f32,
    power: f32,
    side: f32,
    music: f32,
    music_goal: f32,
}

pub struct Screen {
    pub rect: Rect,
    /// y of the line the bottom pile lies on
    pub floor: f32,
    pub ground: Pile,
    /// Windows that matter on this screen, as indices into the window list, front to back
    pub wins: Vec<usize>,
    /// A maximized window covers everything, so only flakes in front of it are worked out
    pub covered: bool,
    /// Nothing is drawn here: a game is running, or the user hid the snow
    pub hidden: bool,
    flakes: Vec<Flake>,
}

pub struct World {
    pub screens: Vec<Screen>,
    pub piles: Vec<WinPile>,
    air: Air,
    wind: Wind,
    time: f64,
    ticks: u32,
    cursor: Option<[f32; 2]>,
}

/// The window pile that a flake whose lowest point moves from `y0` to `y1` at `x` lands on, if any.
/// With `inner`, only edges that have another window behind them count.
fn hit(wins: &[Win], order: &[usize], piles: &[WinPile], x: f32, [y0, y1]: [f32; 2], inner: bool, skip: isize) -> Option<usize> {
    order.iter().enumerate().find_map(|(z, &k)| {
        let (w, p) = (&wins[k], wins[k].pile?);
        let r = &w.rect;
        let lands = w.id != skip
            && x >= r.l + INSET
            && x < r.r - INSET
            && y0 <= r.t + 1.0
            && y1 >= r.t - piles[p].pile.at(x - r.l - INSET);
        let there = |part: &[usize]| part.iter().any(|&o| wins[o].rect.has(x, r.t - 1.0));
        // A part of the edge that is behind another window catches nothing.
        (lands && !there(&order[..z]) && (!inner || there(&order[z + 1..]))).then_some(p)
    })
}

impl World {
    pub fn new(cfg: &Settings, seed: u64, scale: f32) -> World {
        let air = Air { rng: Rng::new(seed), loose: vec![], sprites: make(cfg, seed), scale };
        World { screens: vec![], piles: vec![], air, wind: Wind { next: 6.0, side: 1.0, ..Default::default() }, time: 0.0, ticks: 0, cursor: None }
    }

    pub fn sprites(&self) -> &[Sprite] {
        &self.air.sprites
    }

    fn cell(&self, cfg: &Settings) -> f32 {
        if on(cfg.bit24) { pixel(cfg, self.air.scale) } else { (2.0 * self.air.scale).round() }
    }

    /// Replaces the list of monitors. Each is its area and the y its bottom pile rests on.
    pub fn set_screens(&mut self, cfg: &Settings, areas: &[(Rect, f32)]) {
        let mut old = take(&mut self.screens);
        for &(rect, floor) in areas {
            // A monitor that did not change keeps its snow.
            if let Some(i) = old.iter().position(|s| s.rect == rect) {
                self.screens.push(Screen { floor, ..old.swap_remove(i) });
                continue;
            }
            let ground = Pile::new(rect.width(), self.cell(cfg), false, self.air.rng.f());
            self.screens.push(Screen { rect, floor, ground, wins: vec![], covered: false, hidden: false, flakes: vec![] });
        }
    }

    /// Takes over changed settings. `seed` picks the set of random clumps. Returns true if the sprites were redrawn.
    pub fn apply(&mut self, cfg: &Settings, seed: u64, redraw: bool) -> bool {
        if redraw {
            self.air.sprites = make(cfg, seed);
        }
        let cell = self.cell(cfg);
        for p in self.piles.iter_mut().filter(|p| p.pile.cell != cell) {
            p.pile.refit(p.rect.width() - 2.0 * INSET, cell);
        }
        for s in &mut self.screens {
            if s.ground.cell != cell {
                s.ground.refit(s.rect.width(), cell);
            }
            s.flakes.iter_mut().for_each(|f| f.style(cfg, &self.air.sprites, self.air.scale));
        }
        if redraw {
            // Loose clumps point at sprites that no longer exist.
            self.air.loose.clear();
        }
        redraw
    }

    /// Points a fresh window list at the piles those windows already have.
    pub fn attach(&self, wins: &mut [Win]) {
        for w in wins.iter_mut().filter(|w| w.ledge) {
            w.pile = self.piles.iter().position(|p| p.id == w.id);
        }
    }

    pub fn clear_piles(&mut self) {
        let all = self.piles.iter_mut().map(|p| &mut p.pile).chain(self.screens.iter_mut().map(|s| &mut s.ground));
        all.for_each(|p| p.h.fill(0.0));
    }

    /// One physics step. `dropped` tells whether a window that left the list was closed or minimized.
    pub fn tick(&mut self, cfg: &Settings, wins: &mut [Win], dropped: &dyn Fn(isize) -> bool, cursor: [f32; 2], music: Music) {
        self.time += TICK as f64;
        self.ticks += 1;
        self.follow_windows(cfg, wins, dropped);
        let (wind, gust) = self.blow(cfg, music);
        self.lift_snow(cfg, wins, gust);
        let old_cursor = self.cursor.replace(cursor).unwrap_or(cursor);
        if on(cfg.mouse) && on(cfg.mouse_sweep) && old_cursor != cursor {
            self.sweep(cfg, wins, old_cursor, cursor);
        }
        self.fall(cfg, wins, wind, music.beat, old_cursor, cursor);
        self.fall_loose(cfg, wins, wind);
        self.settle(cfg);
    }

    /// Moves each pile with its window, shakes snow loose, and drops the piles of windows that went away.
    fn follow_windows(&mut self, cfg: &Settings, wins: &mut [Win], dropped: &dyn Fn(isize) -> bool) {
        let cell = self.cell(cfg);
        for w in wins.iter_mut() {
            // Snow needs a visible gap above the window.
            let room = |s: &Screen| w.rect.l < s.rect.r && w.rect.r > s.rect.l && w.rect.t < s.rect.b && w.rect.t - s.rect.t >= 4.0;
            let holds = w.ledge && on(cfg.pile_windows) && self.screens.iter().any(room);
            w.pile = holds.then_some(usize::MAX);
        }
        let mut i = 0;
        while i < self.piles.len() {
            let id = self.piles[i].id;
            let lost = wins.iter().find(|w| w.id == id).map_or_else(|| dropped(id), |w| w.pile.is_none());
            if !lost {
                i += 1;
                continue;
            }
            let mut p = self.piles.swap_remove(i);
            let all = 0..p.pile.h.len();
            self.air.crumble(cfg, &mut p.pile, p.rect.l + INSET, p.rect.t, all, f32::MAX, p.vel.map(|v| v * 0.4), id);
        }
        for w in wins.iter_mut().filter(|w| w.pile.is_some()) {
            let i = self.piles.iter().position(|p| p.id == w.id).unwrap_or_else(|| {
                let pile = Pile::new(w.rect.width() - 2.0 * INSET, cell, true, self.air.rng.f());
                self.piles.push(WinPile { id: w.id, pile, rect: w.rect, vel: [0.0; 2], spill: [0.0; 2] });
                self.piles.len() - 1
            });
            w.pile = Some(i);
            let p = &mut self.piles[i];
            let old = replace(&mut p.rect, w.rect);
            if (old.width() - w.rect.width()).abs() > 0.5 {
                // Resized: snow stays where it was on screen, and what lay over the lost part falls.
                let left = old.l + INSET;
                if (old.r - w.rect.r).abs() < 1.0 {
                    let n = ((w.rect.l - old.l) / cell).round() as isize;
                    let cut = (n.max(0) as usize).min(p.pile.h.len());
                    self.air.crumble(cfg, &mut p.pile, left, old.t, 0..cut, f32::MAX, [0.0; 2], w.id);
                    p.pile.h.drain(..cut);
                    p.pile.h.splice(0..0, std::iter::repeat_n(0.0, (-n).max(0) as usize));
                }
                let (keep, len) = (((w.rect.width() - 2.0 * INSET) / cell).ceil().max(1.0) as usize, p.pile.h.len());
                if keep < len {
                    self.air.crumble(cfg, &mut p.pile, left, old.t, keep..len, f32::MAX, [0.0; 2], w.id);
                }
                p.pile.h.resize(keep, 0.0);
                p.pile.live = true;
                p.vel = [0.0; 2];
                continue;
            }
            let vel = [(w.rect.l - old.l) / TICK, (w.rect.t - old.t) / TICK];
            let before = replace(&mut p.vel, vel);
            let jolt = (vel[0] - before[0]).hypot(vel[1] - before[1]);
            let speed = vel[0].hypot(vel[1]);
            // Tuned so one fast drag loses about a quarter of the pile, and a second of hard shaking about half.
            let odds = (((jolt - 250.0) / 16000.0).clamp(0.0, 0.05) + ((speed - 800.0) / 45000.0).clamp(0.0, 0.03)) * cfg.shake / 100.0;
            if odds > 0.0 {
                let wide = ((14.0 * self.air.scale / cell) as usize).max(1);
                for a in (0..p.pile.h.len()).step_by(wide) {
                    if self.air.rng.f() < odds {
                        let part = a..(a + wide).min(p.pile.h.len());
                        let depth = p.pile.h[a] * self.air.rng.range(0.3, 0.9) + 1.0;
                        // It keeps the speed the window had before the jolt.
                        self.air.crumble(cfg, &mut p.pile, old.l + INSET, old.t, part, depth, before.map(|v| v * 0.5), w.id);
                    }
                }
            }
        }
    }

    /// Works out the wind for this step. Returns all of it, and the gust alone.
    fn blow(&mut self, cfg: &Settings, music: Music) -> (f32, f32) {
        let (w, rng, scale) = (&mut self.wind, &mut self.air.rng, self.air.scale);
        let lean = if cfg.wind != 0.0 { cfg.wind.signum() } else { 1.0 };
        let mut gust = 0.0;
        if on(cfg.gusts) {
            // A shorter interval set in the menu takes effect at once.
            w.next = (w.next - TICK).min(cfg.gust_every * 1.5);
            if w.next <= 0.0 && w.left <= 0.0 {
                w.len = rng.range(1.6, 4.5);
                w.left = w.len;
                let side = if rng.f() < 0.75 { lean } else { -lean };
                w.power = cfg.gust_power * rng.range(0.55, 1.0) * side;
                w.next = w.len + cfg.gust_every * rng.range(0.5, 1.5);
            }
        }
        if w.left > 0.0 {
            w.left -= TICK;
            gust = w.power * (PI * (w.left / w.len).max(0.0)).sin().powi(2);
        }
        if music.beat && cfg.music_move < 1.5 {
            w.side = if on(cfg.music_move) { lean } else { -w.side };
            w.music_goal = w.side * (90.0 + 150.0 * music.level) * cfg.music_power / 100.0;
        }
        w.music_goal *= 0.93;
        w.music += (w.music_goal - w.music) * 0.3;
        let storm = if cfg.style as u8 == 4 { 190.0 * lean } else { 0.0 };
        ((cfg.wind + storm + gust + w.music) * scale, gust * scale)
    }

    /// A gust picks bits of snow up off the piles.
    fn lift_snow(&mut self, cfg: &Settings, wins: &[Win], gust: f32) {
        let force = (gust.abs() - 60.0) / 300.0 * cfg.gust_blow / 100.0;
        if force <= 0.0 {
            return;
        }
        let windows = wins.iter().filter_map(|w| Some((w.pile?, w.rect.l + INSET, w.rect.t)));
        let lift = |air: &mut Air, pile: &mut Pile, left: f32, base: f32| {
            let n = force * pile.h.len() as f32 * pile.cell / 350.0;
            for _ in 0..(n + air.rng.f()) as usize {
                let i = (air.rng.f() * pile.h.len() as f32) as usize;
                if pile.h[i] > 2.0 {
                    let depth = air.rng.range(1.0, 3.5).max(pile.cell * on(cfg.bit24) as u8 as f32);
                    let vel = [gust * air.rng.range(0.5, 1.1), air.rng.range(-170.0, -50.0)];
                    let part = i..(i + (6.0 / pile.cell) as usize + 1).min(pile.h.len());
                    air.crumble(cfg, pile, left, base, part, depth, vel, 0);
                }
            }
        };
        for (i, left, base) in windows {
            let p = &mut self.piles[i];
            lift(&mut self.air, &mut p.pile, left, base);
        }
        for s in self.screens.iter_mut().filter(|s| !s.hidden) {
            lift(&mut self.air, &mut s.ground, s.rect.l, s.floor);
        }
    }

    /// The cursor brushes away the snow it passes through.
    fn sweep(&mut self, cfg: &Settings, wins: &[Win], from: [f32; 2], to: [f32; 2]) {
        let reach = cfg.mouse_size * self.air.scale * 0.25;
        let vel = [0, 1].map(|i| ((to[i] - from[i]) / TICK).clamp(-1500.0, 1500.0));
        // Small steps, so a fast flick leaves no gaps.
        let steps = ((to[0] - from[0]).hypot(to[1] - from[1]) / reach).ceil().clamp(1.0, 40.0);
        for k in 1..=steps as usize {
            let [x, y] = [0, 1].map(|i| lerp(from[i], to[i], k as f32 / steps));
            for s in self.screens.iter_mut().filter(|s| !s.hidden && s.rect.has(x, y)) {
                brush(&mut self.air, cfg, &mut s.ground, s.rect.l, s.floor, [x, y], reach, vel, 0);
                for (z, &k) in s.wins.iter().enumerate() {
                    let r = wins[k].rect;
                    let Some(p) = wins[k].pile.map(|i| &mut self.piles[i]) else { continue };
                    // A window being dragged takes its snow along with the cursor.
                    if p.vel == [0.0; 2] && !s.wins[..z].iter().any(|&f| wins[f].rect.has(x, r.t - 1.0)) {
                        brush(&mut self.air, cfg, &mut p.pile, r.l + INSET, r.t, [x, y], reach, vel, p.id);
                    }
                }
            }
        }
    }

    fn fall(&mut self, cfg: &Settings, wins: &[Win], wind: f32, beat: bool, from: [f32; 2], cursor: [f32; 2]) {
        let Air { rng, sprites, scale, .. } = &mut self.air;
        let (scale, style, px) = (*scale, cfg.style as u8, on(cfg.bit24));
        let swirl = cfg.turbulence / 100.0 * 55.0 * scale * if style == 4 { 2.5 } else { 1.0 };
        // Wrapped while still precise; a jump here is invisible because it only shifts the swirl pattern.
        let (t1, t2) = ((self.time * 0.7 % TAU as f64) as f32, (self.time * 0.45 % TAU as f64) as f32);
        let hop = if beat && cfg.music_move > 1.5 { cfg.music_power / 100.0 * 190.0 * scale } else { 0.0 };
        let reach = cfg.mouse_size * scale;
        let speed = [0, 1].map(|i| ((cursor[i] - from[i]) / TICK).clamp(-1800.0, 1800.0));
        let push = if on(cfg.mouse) { cfg.mouse_push / 100.0 } else { 0.0 };
        let build = cfg.build / 100.0;

        for s in self.screens.iter_mut().filter(|s| !s.hidden) {
            let (r, high) = (s.rect, s.floor - s.rect.t);
            if on(cfg.snowing) {
                // The setting is a density: flakes on a 1920 x 1080 screen.
                let want = (cfg.amount * r.width() * high / 2_073_600.0 / (scale * scale)) as usize;
                s.flakes.truncate(want);
                while s.flakes.len() < want {
                    let mut f = Flake::new(rng);
                    f.style(cfg, sprites, scale);
                    // Spread out above the screen, so snow starts gently and then stays even.
                    f.place(r.l + rng.f() * r.width(), r.t - rng.f() * high - f.half[1]);
                    s.flakes.push(f);
                }
            } else {
                s.flakes.retain(|f| !f.landed && f.pos[1] + f.half[1] > r.t);
            }
            for f in &mut s.flakes {
                if s.covered && !f.in_front() {
                    continue;
                }
                if f.landed {
                    f.place(r.l + rng.f() * r.width(), r.t - f.half[1] - rng.f() * 12.0);
                }
                f.was = f.pos;
                f.turn[0] = f.turn[1];
                f.turn[1] += f.spin * TICK;
                f.phase += f.beat * TICK;
                if f.phase > 100.0 * TAU {
                    f.phase -= 100.0 * TAU;
                }
                let (sin, cos) = f.phase.sin_cos();
                let (dx, dy, pace) = match style {
                    // Falls fastest mid-swing and almost hangs at the ends, like a leaf.
                    1 => (sin, 0.0, 0.4 + 1.2 * cos * cos),
                    2 => (cos, 0.4 * sin, 1.0),
                    3 => (0.0, 0.0, 1.0),
                    4 => (sin, 0.25 * cos, 1.0),
                    _ => (0.75 * sin + 0.35 * (f.phase * 0.37 + f.r[0] * TAU).sin(), 0.0, 1.0),
                };
                let eddy = (f.mid[1] * 0.008 + t1 + f.mid[0] * 0.003).sin() + (f.mid[0] * 0.006 - t2 + f.r[1]).sin();
                if push > 0.0 {
                    let (d, away) = to_path(f.pos, from, cursor);
                    if d < reach {
                        let k = (1.0 - d / reach).powi(2) * push;
                        for i in 0..2 {
                            f.push[i] += (speed[i] * 0.30 + away[i] * 45.0) * k;
                        }
                    }
                }
                f.push[1] -= hop * f.light;
                f.mid[0] += (wind * f.light + swirl * eddy + f.push[0]) * TICK;
                f.mid[1] += (f.fall * pace + f.push[1]) * TICK;
                f.push = f.push.map(|v| v * 0.90);
                f.pos = [f.mid[0] + f.amp * dx, f.mid[1] + f.amp * dy];

                // Out one side, in at the other.
                let edge = f.half[0] + f.amp;
                let jump = if f.mid[0] < r.l - edge { r.width() + 2.0 * edge } else if f.mid[0] > r.r + edge { -r.width() - 2.0 * edge } else { 0.0 };
                if jump != 0.0 {
                    f.mid[0] += jump;
                    f.pos[0] += jump;
                    f.was = f.pos;
                }

                let (x, y0, y1) = (f.pos[0], f.was[1] + f.foot, f.pos[1] + f.foot);
                let inner = f.lane == Lane::FrontSticky;
                let lands = inner || f.lane == Lane::Land;
                let spot = if lands { hit(wins, &s.wins, &self.piles, x, [y0, y1], inner, 0) } else { None };
                // Few flakes reach inner windows, so each counts for more there.
                let build = if inner && spot.is_some() { build * 5.0 } else { build };
                let (pile, x, max) = match spot {
                    Some(p) => {
                        let p = &mut self.piles[p];
                        let max = cfg.max_window.min(p.rect.t - r.t);
                        (&mut p.pile, x - p.rect.l - INSET, max)
                    }
                    None if y1 >= s.floor - s.ground.at(x - r.l) => (&mut s.ground, x - r.l, cfg.max_ground),
                    None => continue,
                };
                f.landed = true;
                if spot.is_none() && !on(cfg.pile_ground) {
                    continue;
                }
                if px {
                    // Below 100% build-up some clumps melt on contact; the ones that stay, stay whole.
                    let n = (build + rng.f()) as usize;
                    if n > 0 {
                        pile.stamp(x, &sprites[f.sprite as usize], max * scale);
                        pile.add(x, f.half[0] * 4.0, (n - 1) as f32 * f.half[0] * f.half[1] * 2.0, max * scale);
                    }
                } else {
                    pile.add(x, f.half[0] * 2.0, f.half[0] * f.half[0] * 1.6 * build, max * scale);
                }
            }
        }
    }

    fn fall_loose(&mut self, cfg: &Settings, wins: &[Win], wind: f32) {
        let scale = self.air.scale;
        self.air.loose.retain_mut(|f| {
            if f.landed {
                return false;
            }
            f.was = f.pos;
            f.push[1] = (f.push[1] + 1000.0 * scale * TICK).min((330.0 + 160.0 * f.r[0]) * scale);
            f.push[0] += (wind * 0.7 - f.push[0]) * 0.05;
            f.pos = [0, 1].map(|i| f.pos[i] + f.push[i] * TICK);
            let (x, y0, y1) = (f.pos[0], f.was[1] + f.foot, f.pos[1] + f.foot);
            let Some(s) = self.screens.iter_mut().find(|s| x >= s.rect.l && x < s.rect.r && y1 >= s.rect.t - 200.0 && y1 < s.rect.b + 60.0) else {
                return false;
            };
            if s.hidden {
                return false;
            }
            let wide = f.half[0] * 2.0;
            if let Some(p) = hit(wins, &s.wins, &self.piles, x, [y0, y1], false, f.skip) {
                let p = &mut self.piles[p];
                p.pile.add(x - p.rect.l - INSET, wide, f.vol, cfg.max_window.min(p.rect.t - s.rect.t) * scale);
                f.landed = true;
            } else if y1 >= s.floor - s.ground.at(x - s.rect.l) {
                if on(cfg.pile_ground) {
                    s.ground.add(x - s.rect.l, wide, f.vol, cfg.max_ground * scale);
                }
                f.landed = true;
            }
            true
        });
    }

    fn settle(&mut self, cfg: &Settings) {
        let lim = |cell: f32| cell * cfg.steep.to_radians().tan();
        for p in &mut self.piles {
            let off = p.pile.settle(lim(p.pile.cell));
            for end in 0..2 {
                p.spill[end] += off[end];
                if p.spill[end] > 25.0 {
                    let x = if end == 0 { p.rect.l - 3.0 } else { p.rect.r + 3.0 };
                    let v = [self.air.rng.range(0.0, 25.0) * (end as f32 * 2.0 - 1.0), 0.0];
                    self.air.throw(cfg, [x, p.rect.t - 2.0], v, replace(&mut p.spill[end], 0.0), p.id);
                }
            }
        }
        for s in &mut self.screens {
            let steep = lim(s.ground.cell);
            s.ground.settle(steep);
            if !on(cfg.pile_ground) {
                // Switched off in the menu: sink away within a second instead of blinking out.
                s.ground.h.iter_mut().for_each(|h| *h = (*h * 0.88 - 0.05).max(0.0));
            }
        }
        if cfg.melt > 0.0 && self.melted() {
            let step = cfg.melt / 60.0 * TICK * MELT_EVERY as f32 * self.air.scale;
            let all = self.piles.iter_mut().map(|p| &mut p.pile).chain(self.screens.iter_mut().map(|s| &mut s.ground));
            for h in all.flat_map(|p| &mut p.h) {
                *h = (*h - step * self.air.rng.range(0.5, 1.5)).max(0.0);
            }
        }
    }

    /// Melting is too slow to need every step. True on the steps that do it.
    pub fn melted(&self) -> bool {
        self.ticks.is_multiple_of(MELT_EVERY)
    }

    /// Is anything on this screen in motion?
    pub fn busy(&self, i: usize) -> bool {
        let s = &self.screens[i];
        !self.air.loose.is_empty()
            || s.flakes.iter().any(|f| !s.covered || f.in_front())
            || s.ground.sliding
            || self.piles.iter().any(|p| p.pile.sliding)
    }

    /// Writes this screen's flakes for the GPU, in px from its top left corner.
    pub fn flakes(&self, cfg: &Settings, i: usize, out: &mut Vec<Inst>) {
        let (s, fine, tw) = (&self.screens[i], !on(cfg.bit24), cfg.twinkle / 100.0);
        let origin = [s.rect.l, s.rect.t];
        let shown = |f: &&Flake| (!s.covered || f.in_front()) && f.pos[1] + f.half[1] > s.rect.t;
        let glint = |f: &Flake| if tw > 0.0 { 1.0 - tw * (0.5 + 0.5 * (self.time as f32 * (2.0 + 4.0 * f.r[1]) + f.r[2] * TAU).sin()) } else { 1.0 };
        out.clear();
        out.extend(s.flakes.iter().filter(shown).map(|f| f.inst(origin, &self.air.sprites, fine, glint(f))));
        let near = |f: &&Flake| s.rect.has(f.pos[0].clamp(s.rect.l - 20.0, s.rect.r + 20.0), f.pos[1]);
        out.extend(self.air.loose.iter().filter(near).map(|f| f.inst(origin, &self.air.sprites, fine, 1.0)));
    }

    /// Writes the depths of all piles for the GPU and notes where each one starts.
    pub fn depths(&mut self, out: &mut Vec<f32>) {
        out.clear();
        for p in self.piles.iter_mut().map(|p| &mut p.pile).chain(self.screens.iter_mut().map(|s| &mut s.ground)) {
            p.offset = out.len() as u32;
            p.high = p.h.iter().copied().fold(0.0, f32::max);
            out.extend_from_slice(&p.h);
        }
    }
}

/// Distance from `p` to the line `a`-`b`, and the direction away from it.
fn to_path(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> (f32, [f32; 2]) {
    let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
    let off = [ap[0] - ab[0] * t, ap[1] - ab[1] * t];
    let d = off[0].hypot(off[1]);
    (d, off.map(|v| v / d.max(1.0)))
}

/// Clears the snow inside a circle around `at`, and everything resting on it.
fn brush(air: &mut Air, cfg: &Settings, pile: &mut Pile, left: f32, base: f32, at: [f32; 2], reach: f32, vel: [f32; 2], skip: isize) {
    let up = base - at[1];
    if up < -reach || at[0] < left - reach || at[0] > left + pile.h.len() as f32 * pile.cell + reach {
        return;
    }
    let a = ((at[0] - reach - left) / pile.cell).max(0.0) as usize;
    let b = (((at[0] + reach - left) / pile.cell).max(0.0) as usize + 1).min(pile.h.len());
    let mut gone = 0.0;
    for i in a..b {
        let dx = left + (i as f32 + 0.5) * pile.cell - at[0];
        let half = (reach * reach - dx * dx).max(0.0).sqrt();
        let low = (up - half).max(0.0);
        if up + half > 0.0 && pile.h[i] > low {
            gone += (pile.h[i] - low) * pile.cell;
            pile.h[i] = low;
            pile.live = true;
        }
    }
    let n = (gone / 60.0).ceil().min(6.0);
    for _ in 0..n as usize {
        let p = [at[0] + air.rng.range(-0.7, 0.7) * reach, at[1].min(base - 2.0) - air.rng.f() * reach * 0.5];
        let v = [vel[0] * air.rng.range(0.2, 0.6), vel[1] * 0.3 - air.rng.range(40.0, 160.0)];
        air.throw(cfg, p, v, gone / n, skip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { l: 0.0, t: 0.0, r: 1200.0, b: 800.0 };

    fn world(cfg: &Settings) -> World {
        let mut w = World::new(cfg, 7, 1.0);
        w.set_screens(cfg, &[(SCREEN, 760.0)]);
        w
    }

    fn win(id: isize, l: f32, t: f32, r: f32, b: f32) -> Win {
        Win { id, rect: Rect { l, t, r, b }, ledge: true, pile: None }
    }

    /// Runs the world with every window visible on the one screen and the cursor out of the way.
    fn run(w: &mut World, cfg: &Settings, wins: &mut [Win], seconds: f32) {
        w.screens[0].wins = (0..wins.len()).collect();
        for _ in 0..(seconds / TICK) as usize {
            w.tick(cfg, wins, &|_| true, [-500.0, -500.0], Music::default());
        }
    }

    fn snow(p: &Pile) -> f32 {
        p.h.iter().sum::<f32>() * p.cell
    }

    fn quiet() -> Settings {
        Settings { gusts: 0.0, wind: 0.0, turbulence: 0.0, melt: 0.0, ..Default::default() }
    }

    #[test]
    fn snow_builds_on_windows_and_at_the_bottom_in_both_modes() {
        for bit24 in [0.0, 1.0] {
            let cfg = Settings { bit24, amount: 600.0, ..Default::default() };
            let mut w = world(&cfg);
            let mut wins = [win(1, 300.0, 300.0, 700.0, 600.0)];
            run(&mut w, &cfg, &mut wins, 60.0);
            assert!(snow(&w.piles[0].pile) > 500.0, "window, bit24 {bit24}: {}", snow(&w.piles[0].pile));
            assert!(snow(&w.screens[0].ground) > 1000.0, "bottom, bit24 {bit24}");
            run(&mut w, &cfg, &mut wins, 900.0);
            w.depths(&mut vec![]);
            assert!(w.piles[0].pile.high <= cfg.max_window + 14.0 * w.piles[0].pile.cell, "window pile grew past its limit");
            assert!(w.screens[0].ground.high <= cfg.max_ground + 14.0 * w.screens[0].ground.cell, "bottom pile grew past its limit");
        }
    }

    #[test]
    fn settling_keeps_all_snow_and_ends_at_the_set_slope() {
        let mut p = Pile::new(400.0, 2.0, false, 0.0);
        p.h[100] = 300.0;
        p.live = true;
        let before = snow(&p);
        for _ in 0..20_000 {
            p.settle(2.0);
        }
        assert!((snow(&p) - before).abs() < 0.5, "{} became {}", before, snow(&p));
        assert!(p.h.windows(2).all(|w| (w[0] - w[1]).abs() <= 2.05));
        assert!(!p.live, "a settled pile must stop costing time");
    }

    #[test]
    fn a_hidden_edge_catches_nothing() {
        let cfg = quiet();
        let mut w = world(&cfg);
        // Window 1 is in front and covers the left half of window 2's top edge.
        let mut wins = [win(1, 0.0, 200.0, 600.0, 700.0), win(2, 300.0, 400.0, 900.0, 700.0)];
        run(&mut w, &cfg, &mut wins, 60.0);
        let back = &w.piles[wins[1].pile.unwrap()].pile;
        let mid = (300.0 / back.cell) as usize;
        let (left, right): (f32, f32) = (back.h[..mid - 40].iter().sum(), back.h[mid + 40..].iter().sum());
        // A little creeps in sideways from the open half; nothing lands there.
        assert!(left < right * 0.01 && right > 20.0, "left {left}, right {right}");
    }

    #[test]
    fn a_window_inside_another_still_gets_snow() {
        for bit24 in [0.0, 1.0] {
            let cfg = Settings { bit24, ..quiet() };
            let mut w = world(&cfg);
            let mut wins = [win(1, 400.0, 400.0, 800.0, 600.0), win(2, 100.0, 100.0, 1100.0, 700.0)];
            run(&mut w, &cfg, &mut wins, 180.0);
            let inner = snow(&w.piles[wins[0].pile.unwrap()].pile) / 400.0;
            assert!(inner > 3.0, "bit24 {bit24}: only {inner} px deep after three minutes");
        }
    }

    #[test]
    fn pile_rides_along_and_drops_when_the_window_closes() {
        let cfg = quiet();
        let mut w = world(&cfg);
        let mut wins = vec![win(1, 300.0, 300.0, 700.0, 600.0)];
        run(&mut w, &cfg, &mut wins, 60.0);
        let before = snow(&w.piles[0].pile);
        // A slow drag loses nothing.
        for _ in 0..60 {
            wins[0].rect.l += 3.0;
            wins[0].rect.r += 3.0;
            run(&mut w, &cfg, &mut wins, TICK * 1.01);
        }
        let after = snow(&w.piles[0].pile);
        assert!(after > before * 0.98, "slow drag shook snow off: {before} to {after}");
        // One fast drag: 0.4 seconds, 500 px, speeding up and slowing down like a hand does.
        let calm = Settings { snowing: 0.0, ..cfg.clone() };
        let mut drag = |w: &mut World, path: &dyn Fn(f32) -> f32, seconds: f32| {
            let (before, home) = (snow(&w.piles[0].pile), wins[0].rect);
            for i in 1..=(seconds / TICK) as usize {
                let x = path(i as f32 * TICK);
                (wins[0].rect.l, wins[0].rect.r) = (home.l + x, home.r + x);
                run(w, &calm, &mut wins, TICK * 1.01);
            }
            1.0 - snow(&w.piles[0].pile) / before
        };
        let lost = drag(&mut w, &|t| 250.0 * (1.0 - (t / 0.4 * PI).cos()), 0.4);
        assert!(lost > 0.08 && lost < 0.45, "one fast drag lost {lost}");
        // Shaking it hard, three times a second, for a second.
        let lost = drag(&mut w, &|t| 150.0 * (t * 3.0 * TAU).sin(), 1.0);
        assert!(lost > 0.3 && lost < 0.8, "a hard shake lost {lost}");
        // Closing turns the rest into falling clumps, which reach the bottom.
        let ground = snow(&w.screens[0].ground);
        run(&mut w, &calm, &mut [], TICK * 1.01);
        assert!(w.piles.is_empty() && !w.air.loose.is_empty());
        run(&mut w, &calm, &mut [], 5.0);
        assert!(w.air.loose.is_empty() && snow(&w.screens[0].ground) > ground);
    }

    #[test]
    fn two_monitors_share_a_window_and_one_can_be_unplugged() {
        let cfg = Settings { amount: 1500.0, speed: 300.0, ..quiet() };
        let mut w = World::new(&cfg, 7, 1.0);
        // The second one is smaller and stands lower.
        let second = Rect { l: 1200.0, t: 150.0, r: 2000.0, b: 750.0 };
        w.set_screens(&cfg, &[(SCREEN, 760.0), (second, 710.0)]);
        let mut wins = [win(1, 900.0, 400.0, 1600.0, 600.0)];
        let mut go = |w: &mut World, seconds: f32| {
            w.screens.iter_mut().for_each(|s| s.wins = vec![0]);
            (0..(seconds / TICK) as usize).for_each(|_| w.tick(&cfg, &mut wins, &|_| true, [-500.0; 2], Music::default()));
        };
        go(&mut w, 40.0);
        let half = |w: &World, from: f32| (0..20).map(|i| w.piles[0].pile.at(from + i as f32 * 10.0)).sum::<f32>() / 20.0;
        assert!(half(&w, 50.0) > 3.0 && half(&w, 400.0) > 3.0, "the window has snow on {} and {} px", half(&w, 50.0), half(&w, 400.0));
        assert!(w.screens.iter().all(|s| snow(&s.ground) > 500.0));

        let before = snow(&w.screens[0].ground);
        w.set_screens(&cfg, &[(SCREEN, 760.0)]);
        go(&mut w, 1.0);
        assert!(w.screens.len() == 1 && snow(&w.screens[0].ground) > before * 0.95, "the monitor that stayed lost its snow");
    }

    #[test]
    fn a_window_that_is_only_out_of_sight_keeps_its_snow() {
        let cfg = quiet();
        let mut w = world(&cfg);
        run(&mut w, &cfg, &mut [win(1, 300.0, 300.0, 700.0, 600.0)], 40.0);
        let before = snow(&w.piles[0].pile);
        // Another virtual desktop: gone from the list, but neither closed nor minimized.
        w.screens[0].wins.clear();
        w.tick(&cfg, &mut [], &|_| false, [0.0; 2], Music::default());
        // A trickle off the ends of a full pile is fine, falling down is not.
        assert!(snow(&w.piles[0].pile) > before * 0.99);
    }

    #[test]
    fn resizing_keeps_snow_in_place() {
        let cfg = quiet();
        let mut w = world(&cfg);
        run(&mut w, &cfg, &mut [win(1, 300.0, 300.0, 700.0, 600.0)], 60.0);
        let old = w.piles[0].pile.at(200.0);
        // Pull the left edge out by 100 px: the same snow is now 100 px further from the left end.
        let calm = Settings { snowing: 0.0, ..cfg };
        w.screens[0].flakes.clear();
        run(&mut w, &calm, &mut [win(1, 200.0, 300.0, 700.0, 600.0)], TICK * 1.01);
        assert!((w.piles[0].pile.at(300.0) - old).abs() < 1.0);
        for width in [500.0, 90.0, 9.0, 1.0, 700.0] {
            run(&mut w, &calm, &mut [win(1, 200.0, 300.0, 200.0 + width, 600.0)], TICK * 1.01);
        }
    }

    #[test]
    fn mouse_sweeps_a_gap() {
        let cfg = quiet();
        let mut w = world(&cfg);
        run(&mut w, &cfg, &mut [], 120.0);
        let before = w.screens[0].ground.at(600.0);
        w.tick(&cfg, &mut [], &|_| true, [500.0, 755.0], Music::default());
        w.tick(&cfg, &mut [], &|_| true, [700.0, 755.0], Music::default());
        assert!(before > 5.0 && w.screens[0].ground.at(600.0) < 1.0);
        assert!(!w.air.loose.is_empty(), "swept snow must fly");
    }

    #[test]
    fn gusts_and_beats_move_the_air() {
        let cfg = Settings { gust_every: 3.0, wind: 0.0, ..Default::default() };
        let mut w = world(&cfg);
        let strongest = (0..600).map(|_| w.blow(&cfg, Music::default()).1.abs()).fold(0.0, f32::max);
        assert!(strongest > 100.0);
        let cfg = quiet();
        let mut sides = [0, 1].map(|_| {
            w.blow(&cfg, Music { level: 1.0, beat: true });
            (0..8).map(|_| w.blow(&cfg, Music::default()).0).last().unwrap()
        });
        sides.sort_by(f32::total_cmp);
        assert!(sides[0] < -20.0 && sides[1] > 20.0, "beats should sway both ways: {sides:?}");
    }

    #[test]
    fn switching_modes_keeps_the_piles() {
        let mut cfg = quiet();
        let mut w = world(&cfg);
        run(&mut w, &cfg, &mut [win(1, 300.0, 300.0, 700.0, 600.0)], 60.0);
        let before = snow(&w.piles[0].pile);
        cfg.bit24 = 1.0;
        w.apply(&cfg, 1, true);
        let after = snow(&w.piles[0].pile);
        assert!((after - before).abs() < before * 0.1, "{before} became {after}");
        run(&mut w, &cfg, &mut [win(1, 300.0, 300.0, 700.0, 600.0)], 5.0);
    }
}
