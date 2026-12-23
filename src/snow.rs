//! The snow itself: flakes, wind and the piles they build. Plain numbers only, so it can be tested without a screen.

use crate::pile::{Pile, Spill, TURNS};
use crate::settings::Settings;
use crate::sprites::{CLUMPS, CRYSTALS, GRID, Rng, Sprite, lerp, make, rgb};
use std::{
    f32::consts::{PI, TAU},
    mem::{replace, take},
    ops::Range,
};

/// Seconds per physics step. The GPU glides flakes between steps, so this does not limit smoothness.
pub const TICK: f32 = 1.0 / 30.0;
/// Loose clumps in the air at once. More than this just vanish, so closing twenty windows stays cheap.
const LOOSE_MAX: usize = 600;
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

pub struct WinPile {
    pub id: isize,
    pub pile: Pile,
    rect: Rect,
    vel: [f32; 2],
    /// What went over the left and right end and has not started falling yet
    spill: [Spill; 2],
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
    (cfg.px_size * scale).round().max(1.0)
}

/// How much snow a loose clump usually holds, in square px. Of big pixels it needs a few more, or it has no shape.
fn lump(cfg: &Settings, scale: f32) -> f32 {
    let px = if on(cfg.pixels) { pixel(cfg, scale) } else { 0.0 };
    (60.0 * scale * scale).max(10.0 * px * px)
}

fn on(v: f32) -> bool {
    v > 0.5
}

/// Do clumps fall straight down, with nothing but the cursor moving them sideways?
fn straight(cfg: &Settings) -> bool {
    on(cfg.pixels) && on(cfg.straight)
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

    /// Puts it somewhere new, on whole pixels: a clump that falls straight down then has sharp sides all the way.
    fn place(&mut self, x: f32, y: f32) {
        self.mid = [(x - self.half[0]).round() + self.half[0], y];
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
        if on(cfg.pixels) {
            self.clump((r[4] * CLUMPS as f32) as u8, sprites, pixel(cfg, scale));
            let (s, k) = (&sprites[self.sprite as usize], cfg.shape_motion / 100.0);
            fall *= lerp(1.0, s.fall, k);
            sway *= lerp(1.0, s.sway, k);
            self.spin = (r[5] - 0.5) * cfg.px_spin / 100.0 * 5.0;
            if cfg.px_spin == 0.0 {
                self.turn = [0.0; 2];
            }
            self.color = [255; 4];
            if cfg.pixels == 1.0 {
                // In steps of 10%, so the usual 95% shows the pure colors of the palette.
                alpha = (alpha * 10.0).round() / 10.0;
            }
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
        if on(cfg.pixels) {
            // Of a few random clumps, the one whose size fits the snow in it best.
            let px = pixel(cfg, self.scale);
            let mut best = (f32::MAX, 0);
            for _ in 0..10 {
                let i = (self.rng.f() * self.sprites.len() as f32) as usize;
                let size: f32 = self.sprites[i].cols.iter().map(|&n| n as f32).sum();
                let off = (size - vol / (px * px)).abs();
                if off < best.0 {
                    best = (off, i);
                }
            }
            f.clump(best.1 as u8, &self.sprites, px);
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
        let wide = ((8.0 * self.scale / pile.cell) as usize).max(cols.len() / 100).max(3);
        for a in cols.clone().step_by(wide) {
            let part = a..(a + wide).min(cols.end);
            let high = part.clone().map(|i| pile.top(i)).fold(0.0, f32::max).min(depth);
            let vol = pile.take(part.clone(), depth);
            if vol < 1.0 {
                continue;
            }
            let n = (vol / lump(cfg, self.scale)).ceil().min(4.0) as usize;
            let side = if straight(cfg) { 0.0 } else { 35.0 };
            // Some lumps are bigger than others, and bigger ones fall faster.
            let size = [0; 4].map(|_| self.rng.range(0.4, 1.6));
            let all: f32 = size[..n].iter().sum();
            for (k, size) in size[..n].iter().enumerate() {
                let x = left + (a as f32 + self.rng.f() * part.len() as f32) * pile.cell;
                let y = base - pile.top(a) - high * (k as f32 + self.rng.f()) / n as f32;
                let v = [vel[0] + self.rng.range(-side, side), vel[1] * self.rng.range(0.6, 1.1) + self.rng.range(-50.0, 10.0)];
                self.throw(cfg, [x, y], v, vol * size / all, skip);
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
/// With `pick`, only edges that have another window behind them count. Where several lie above each other, that number
/// from 0 to 1 says which one the flake is meant for, so each gets its share. Also returns how many there are.
fn hit(wins: &[Win], order: &[usize], piles: &[WinPile], x: f32, [y0, y1]: [f32; 2], pick: Option<f32>, skip: isize) -> Option<(usize, usize)> {
    let there = |part: &[usize], y: f32| part.iter().any(|&o| wins[o].rect.has(x, y));
    // A part of an edge that is behind another window catches nothing.
    let catches = |z: usize| {
        let (w, r) = (&wins[order[z]], &wins[order[z]].rect);
        let inside = w.pile.is_some() && w.id != skip && x >= r.l + INSET && x < r.r - INSET;
        inside && !there(&order[..z], r.t - 1.0) && (pick.is_none() || there(&order[z + 1..], r.t - 1.0))
    };
    (0..order.len()).find_map(|z| {
        let (r, p) = (&wins[order[z]].rect, wins[order[z]].pile?);
        if y0 > r.t + 1.0 || y1 < r.t - piles[p].pile.at(x - r.l - INSET) || !catches(z) {
            return None;
        }
        let Some(pick) = pick else { return Some((p, 1)) };
        let all = (0..order.len()).filter(|&o| catches(o)).map(|o| wins[order[o]].rect.t);
        let (n, above) = all.fold((0, 0), |(n, above), t| (n + 1, above + (t < r.t) as usize));
        ((pick * n as f32) as usize <= above).then_some((p, n))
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
        if on(cfg.pixels) { pixel(cfg, self.air.scale) } else { (2.0 * self.air.scale).round() }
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
        all.for_each(Pile::clear);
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
            let all = 0..p.pile.len();
            self.air.crumble(cfg, &mut p.pile, p.rect.l + INSET, p.rect.t, all, f32::MAX, p.vel.map(|v| v * 0.4), id);
        }
        for w in wins.iter_mut().filter(|w| w.pile.is_some()) {
            let i = self.piles.iter().position(|p| p.id == w.id).unwrap_or_else(|| {
                let pile = Pile::new(w.rect.width() - 2.0 * INSET, cell, true, self.air.rng.f());
                self.piles.push(WinPile { id: w.id, pile, rect: w.rect, vel: [0.0; 2], spill: [[0.0; 2]; 2] });
                self.piles.len() - 1
            });
            w.pile = Some(i);
            let p = &mut self.piles[i];
            let old = replace(&mut p.rect, w.rect);
            if (old.width() - w.rect.width()).abs() > 0.5 {
                // Resized: snow stays where it was on screen, and what lay over the lost part falls.
                let (left, had) = (old.l + INSET, p.pile.len());
                let len = ((w.rect.width() - 2.0 * INSET) / cell).ceil().max(1.0) as usize;
                let cut = if (old.r - w.rect.r).abs() < 1.0 { ((w.rect.l - old.l) / cell).round() as isize } else { 0 };
                let from = (cut.max(0) as usize).min(had);
                let to = (cut + len as isize).clamp(from as isize, had as isize) as usize;
                for lost in [0..from, to..had] {
                    self.air.crumble(cfg, &mut p.pile, left, old.t, lost, f32::MAX, [0.0; 2], w.id);
                }
                p.pile.reshape(cut, len);
                p.vel = [0.0; 2];
                continue;
            }
            let (scale, shake) = (self.air.scale, cfg.shake / 100.0);
            let mut vel = [(w.rect.l - old.l) / TICK, (w.rect.t - old.t) / TICK];
            if vel[0].hypot(vel[1]) > 9000.0 * scale {
                // No hand is that fast: Windows put it somewhere else at once, snow and all.
                vel = [0.0; 2];
            }
            let before = replace(&mut p.vel, vel);
            p.pile.jolt(vel[0] - before[0], shake, scale);
            // A fast window trails powder.
            let fast = ((vel[0].hypot(vel[1]) / scale - 500.0) / 1500.0).clamp(0.0, 1.0) * shake;
            if fast > 0.0 {
                let n = fast * p.pile.len() as f32 * cell / (90.0 * scale) + self.air.rng.f();
                for _ in 0..n as usize {
                    let i = (self.air.rng.f() * p.pile.len() as f32) as usize;
                    let part = i..(i + (4.0 * scale / cell) as usize + 1).min(p.pile.len());
                    let v = [vel[0] * self.air.rng.range(0.1, 0.6), vel[1] * 0.3 - self.air.rng.range(20.0, 120.0) * scale];
                    self.air.crumble(cfg, &mut p.pile, old.l + INSET, old.t, part, (1.5 * scale).max(cell), v, 0);
                }
            }
            // When the window drops away or stops on its way up, the top of the pile is left in the air.
            let lift = ((vel[1] - before[1]) / scale * shake - 300.0) / 2000.0;
            if lift > 0.0 {
                let (all, depth) = (0..p.pile.len(), p.pile.peak() * lift.min(0.5));
                self.air.crumble(cfg, &mut p.pile, old.l + INSET, old.t, all, depth, [before[0], before[1] * 0.35], 0);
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
        if straight(cfg) {
            return (0.0, 0.0);
        }
        let storm = if cfg.style as u8 == 4 { 190.0 * lean } else { 0.0 };
        ((cfg.wind + storm + gust + w.music) * scale, gust * scale)
    }

    /// A gust drags loose snow along the piles and picks bits of it up.
    fn lift_snow(&mut self, cfg: &Settings, wins: &[Win], gust: f32) {
        let force = (gust.abs() - 60.0) / 300.0 * cfg.gust_blow / 100.0;
        if force <= 0.0 {
            return;
        }
        let windows = wins.iter().filter_map(|w| Some((w.pile?, w.rect.l + INSET, w.rect.t)));
        let lift = |air: &mut Air, pile: &mut Pile, left: f32, base: f32| {
            pile.drift(gust * 0.5, force.min(1.0) * 0.25);
            let n = force * pile.len() as f32 * pile.cell / 350.0;
            for _ in 0..(n + air.rng.f()) as usize {
                let i = (air.rng.f() * pile.len() as f32) as usize;
                if pile.top(i) > 2.0 {
                    let depth = air.rng.range(1.0, 3.5).max(pile.cell * on(cfg.pixels) as u8 as f32);
                    let vel = [gust * air.rng.range(0.5, 1.1), air.rng.range(-170.0, -50.0)];
                    let part = i..(i + (6.0 / pile.cell) as usize + 1).min(pile.len());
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

    /// The cursor pushes along the snow it passes through.
    fn sweep(&mut self, cfg: &Settings, wins: &[Win], from: [f32; 2], to: [f32; 2]) {
        let reach = cfg.mouse_size * self.air.scale * 0.25;
        let vel = [0, 1].map(|i| ((to[i] - from[i]) / TICK).clamp(-1500.0, 1500.0));
        // Small steps, so a fast flick leaves no gaps.
        let steps = ((to[0] - from[0]).hypot(to[1] - from[1]) / reach).ceil().clamp(1.0, 40.0);
        for k in 1..=steps as usize {
            let [x, y] = [0, 1].map(|i| lerp(from[i], to[i], k as f32 / steps));
            for s in self.screens.iter_mut().filter(|s| !s.hidden && s.rect.has(x, y)) {
                plow(&mut self.air, cfg, &mut s.ground, s.rect.l, s.floor, [x, y], reach, vel, 0);
                for (z, &k) in s.wins.iter().enumerate() {
                    let r = wins[k].rect;
                    let Some(p) = wins[k].pile.map(|i| &mut self.piles[i]) else { continue };
                    // A window being dragged takes its snow along with the cursor.
                    if p.vel == [0.0; 2] && !s.wins[..z].iter().any(|&f| wins[f].rect.has(x, r.t - 1.0)) {
                        plow(&mut self.air, cfg, &mut p.pile, r.l + INSET, r.t, [x, y], reach, vel, p.id);
                    }
                }
            }
        }
    }

    fn fall(&mut self, cfg: &Settings, wins: &[Win], wind: f32, beat: bool, from: [f32; 2], cursor: [f32; 2]) {
        let Air { rng, sprites, scale, .. } = &mut self.air;
        let (scale, style, px, straight) = (*scale, cfg.style as u8, on(cfg.pixels), straight(cfg));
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
                let (air, dx, dy) = if straight { (0.0, 0.0, 0.0) } else { (wind * f.light + swirl * eddy, dx, dy) };
                f.mid[0] += (air + f.push[0]) * TICK;
                f.mid[1] += (f.fall * pace + f.push[1]) * TICK;
                f.push = f.push.map(|v| if v.abs() < 1.0 { 0.0 } else { v * 0.90 });
                if straight && f.push[0] == 0.0 {
                    f.mid[0] = (f.mid[0] - f.half[0]).round() + f.half[0];
                }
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
                let pick = (f.lane == Lane::FrontSticky).then_some(f.r[5]);
                let spot = if pick.is_some() || f.lane == Lane::Land { hit(wins, &s.wins, &self.piles, x, [y0, y1], pick, 0) } else { None };
                // Few flakes reach windows that lie in front of others, so each counts for more there.
                let build = match spot {
                    Some((_, n)) if pick.is_some() => build * 5.0 * n as f32,
                    _ => build,
                };
                let (pile, x, max) = match spot {
                    Some((p, _)) => {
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
                // What counts for more spreads wider, not higher.
                let wide = f.half[0] * 2.0;
                let x = pile.roll(x, wide);
                if px {
                    // Below 100% build-up some clumps melt on contact; the ones that stay, stay whole.
                    let n = (build + rng.f()).floor();
                    if n > 0.0 {
                        pile.stamp(x, &sprites[f.sprite as usize], max * scale);
                        pile.add(x, wide * n, (n - 1.0) * wide * f.half[1], max * scale);
                    }
                } else {
                    pile.add(x, wide * build.max(1.0), f.half[0] * f.half[0] * 1.6 * build, max * scale);
                }
            }
        }
    }

    fn fall_loose(&mut self, cfg: &Settings, wins: &[Win], wind: f32) {
        let scale = self.air.scale;
        let mut bits = vec![];
        self.air.loose.retain_mut(|f| {
            if f.landed {
                return false;
            }
            f.was = f.pos;
            // Air holds small bits back more than big lumps.
            let (gain, top) = (1000.0 * scale * TICK, (240.0 + 130.0 * f.r[0]) * scale + 12.0 * f.vol.sqrt());
            f.push[1] = (f.push[1] + gain) / (1.0 + gain * f.push[1].abs() / (top * top));
            f.push[0] += (wind * 0.7 - f.push[0]) * 0.05;
            f.pos = [0, 1].map(|i| f.pos[i] + f.push[i] * TICK);
            let (x, y0, y1) = (f.pos[0], f.was[1] + f.foot, f.pos[1] + f.foot);
            let Some(s) = self.screens.iter_mut().find(|s| x >= s.rect.l && x < s.rect.r && y1 >= s.rect.t - 200.0 && y1 < s.rect.b + 60.0) else {
                return false;
            };
            if s.hidden {
                return false;
            }
            if f.push[1] <= 0.0 {
                return true;
            }
            let (pile, left, top) = match hit(wins, &s.wins, &self.piles, x, [y0, y1], None, f.skip) {
                Some((p, _)) => {
                    let p = &mut self.piles[p];
                    (&mut p.pile, p.rect.l + INSET, p.rect.t)
                }
                None if y1 >= s.floor - s.ground.at(x - s.rect.l) => (&mut s.ground, s.rect.l, s.floor),
                None => return true,
            };
            f.landed = true;
            if top == s.floor && !on(cfg.pile_ground) {
                return true;
            }
            // Half of the bigger lumps throw up a bit of snow where they hit.
            let bit = if f.r[1] < 0.5 && f.vol > 20.0 * scale * scale { 6.0 * scale * scale } else { 0.0 };
            pile.splash(x - left, f.half[0] * 2.0, f.vol - bit, f.push);
            if bit > 0.0 {
                bits.push((bit, [x, top - pile.at(x - left)]));
            }
            true
        });
        for (vol, at) in bits {
            let vel = [self.air.rng.range(-90.0, 90.0) * scale, self.air.rng.range(-190.0, -80.0) * scale];
            self.air.throw(cfg, at, vel, vol, 0);
        }
    }

    /// Lets all piles slide, pack and melt, and turns what slides off a window into falling lumps.
    fn settle(&mut self, cfg: &Settings) {
        let Air { scale, .. } = self.air;
        let (slope, turn) = (cfg.steep.to_radians().tan(), self.ticks as usize);
        let melt = cfg.melt / 60.0 * TICK * TURNS as f32 * scale;
        for p in &mut self.piles {
            let off = p.pile.step(slope, scale);
            p.pile.age(turn, cfg.max_window * scale, || melt * self.air.rng.range(0.5, 1.5));
            for (end, got) in off.into_iter().enumerate() {
                let spill = &mut p.spill[end];
                *spill = [spill[0] + got[0], spill[1] + got[1]];
                if spill[0] < 0.4 * lump(cfg, scale) {
                    continue;
                }
                let [vol, push] = take(spill);
                let (speed, n) = (push / vol, (vol / lump(cfg, scale)).ceil().min(8.0));
                let (edge, out) = if end == 0 { (p.rect.l, -1.0) } else { (p.rect.r, 1.0) };
                for _ in 0..n as usize {
                    let rng = &mut self.air.rng;
                    let at = [edge + out * rng.range(2.0, 4.0 + speed.abs() * TICK), p.rect.t - rng.range(1.0, 6.0)];
                    let vel = [p.vel[0] + speed * rng.range(0.6, 1.0), p.vel[1] * 0.5];
                    self.air.throw(cfg, at, vel, vol / n, p.id);
                }
            }
        }
        for s in &mut self.screens {
            s.ground.step(slope, scale);
            s.ground.age(turn, cfg.max_ground * scale, || melt * self.air.rng.range(0.5, 1.5));
            if !on(cfg.pile_ground) {
                // Switched off in the menu: sink away instead of blinking out.
                s.ground.fade();
            }
        }
    }

    /// Melting is too slow to draw every step. True on the steps that should be.
    pub fn melted(&self) -> bool {
        (self.ticks as usize).is_multiple_of(TURNS)
    }

    /// Is anything on this screen in motion?
    pub fn busy(&self, i: usize) -> bool {
        let s = &self.screens[i];
        !self.air.loose.is_empty()
            || s.flakes.iter().any(|f| !s.covered || f.in_front())
            || s.ground.sliding()
            || self.piles.iter().any(|p| p.pile.sliding())
    }

    /// Writes this screen's flakes for the GPU, in px from its top left corner.
    pub fn flakes(&self, cfg: &Settings, i: usize, out: &mut Vec<Inst>) {
        let (s, fine, tw) = (&self.screens[i], !on(cfg.pixels), cfg.twinkle / 100.0);
        let origin = [s.rect.l, s.rect.t];
        let shown = |f: &&Flake| (!s.covered || f.in_front()) && f.pos[1] + f.half[1] > s.rect.t;
        let glint = |f: &Flake| if tw > 0.0 { 1.0 - tw * (0.5 + 0.5 * (self.time as f32 * (2.0 + 4.0 * f.r[1]) + f.r[2] * TAU).sin()) } else { 1.0 };
        out.clear();
        out.extend(s.flakes.iter().filter(shown).map(|f| f.inst(origin, &self.air.sprites, fine, glint(f))));
        let near = |f: &&Flake| s.rect.has(f.pos[0].clamp(s.rect.l - 20.0, s.rect.r + 20.0), f.pos[1]);
        out.extend(self.air.loose.iter().filter(near).map(|f| f.inst(origin, &self.air.sprites, fine, 1.0)));
    }

    /// Writes the depths of all piles for the GPU and notes where each one starts.
    pub fn depths(&mut self, out: &mut Vec<[f32; 2]>) {
        out.clear();
        self.piles.iter_mut().map(|p| &mut p.pile).chain(self.screens.iter_mut().map(|s| &mut s.ground)).for_each(|p| p.write(out));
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

/// The cursor plows through a pile: snow in its way goes along with it, and fast moves throw some into the air.
/// Below `base` it is on the window or the taskbar, busy with other things, and leaves the snow alone.
fn plow(air: &mut Air, cfg: &Settings, pile: &mut Pile, left: f32, base: f32, at: [f32; 2], reach: f32, vel: [f32; 2], skip: isize) {
    let up = base - at[1];
    if up < 0.0 || at[0] < left - reach || at[0] > left + pile.len() as f32 * pile.cell + reach {
        return;
    }
    let fly = ((vel[0].hypot(vel[1]) - 300.0) / 4000.0).clamp(0.0, 0.25);
    let mut gone = 0.0;
    for i in pile.span(at[0] - reach - left, at[0] + reach - left) {
        let dx = left + (i as f32 + 0.5) * pile.cell - at[0];
        let half = (reach * reach - dx * dx).max(0.0).sqrt();
        let low = (up - half).max(0.0);
        if pile.top(i) > low {
            // Along with the cursor, and out of its way when it comes from above.
            gone += pile.plow(i, low, up + half + 8.0 * air.scale, vel[0] + dx / reach * (60.0 + vel[1].abs() * 0.5), fly);
        }
    }
    let n = (gone / lump(cfg, air.scale)).ceil().min(12.0);
    for _ in 0..n as usize {
        let p = [at[0] + air.rng.range(-0.7, 0.9) * reach, at[1] - air.rng.f() * reach];
        let v = [vel[0] * air.rng.range(0.1, 0.9), vel[1] * 0.3 - air.rng.range(60.0, 280.0) * air.scale];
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
        p.volume()
    }

    fn quiet() -> Settings {
        Settings { gusts: 0.0, wind: 0.0, turbulence: 0.0, melt: 0.0, ..Default::default() }
    }

    #[test]
    fn snow_builds_on_windows_and_at_the_bottom_in_both_modes() {
        for pixels in [0.0, 1.0] {
            let cfg = Settings { pixels, amount: 600.0, ..Default::default() };
            let mut w = world(&cfg);
            let mut wins = [win(1, 300.0, 300.0, 700.0, 600.0)];
            run(&mut w, &cfg, &mut wins, 60.0);
            assert!(snow(&w.piles[0].pile) > 500.0, "window, pixels {pixels}: {}", snow(&w.piles[0].pile));
            assert!(snow(&w.screens[0].ground) > 1000.0, "bottom, pixels {pixels}");
            run(&mut w, &cfg, &mut wins, 900.0);
            w.depths(&mut vec![]);
            assert!(w.piles[0].pile.high <= cfg.max_window + 14.0 * w.piles[0].pile.cell, "window pile grew past its limit");
            assert!(w.screens[0].ground.high <= cfg.max_ground + 14.0 * w.screens[0].ground.cell, "bottom pile grew past its limit");
        }
    }

    /// Asked for by the user: nothing may shift a falling clump to the left or right.
    #[test]
    fn clumps_fall_straight_down_unless_told_otherwise() {
        for straight in [1.0, 0.0] {
            for style in [0.0, 1.0, 2.0, 3.0, 4.0] {
                let cfg = Settings { pixels: 1.0, straight, style, wind: 80.0, gust_every: 3.0, turbulence: 100.0, amount: 300.0, ..Default::default() };
                let mut w = world(&cfg);
                let mut shifts = 0;
                for k in 0..600 {
                    let old: Vec<_> = w.screens[0].flakes.iter().map(|f| (f.pos[0], f.landed)).collect();
                    w.tick(&cfg, &mut [], &|_| true, [-500.0; 2], Music { level: 1.0, beat: k % 15 == 0 });
                    // One that landed starts again somewhere else.
                    shifts += old.iter().zip(&w.screens[0].flakes).filter(|((x, landed), f)| !landed && f.pos[0] != *x).count();
                }
                assert!((shifts == 0) == (straight == 1.0), "straight {straight}, style {style}: {shifts} shifts");
            }
        }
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
        let (left, right): (f32, f32) = ((0..mid - 40).map(|i| back.top(i)).sum(), (mid + 40..back.len()).map(|i| back.top(i)).sum());
        // A little creeps in sideways from the open half; nothing lands there.
        assert!(left < right * 0.01 && right > 20.0, "left {left}, right {right}");
    }

    #[test]
    fn a_window_inside_another_still_gets_snow() {
        for pixels in [0.0, 1.0] {
            let cfg = Settings { pixels, ..quiet() };
            let mut w = world(&cfg);
            let mut wins = [win(3, 500.0, 480.0, 700.0, 580.0), win(1, 400.0, 400.0, 800.0, 600.0), win(2, 100.0, 100.0, 1100.0, 700.0)];
            run(&mut w, &cfg, &mut wins, 180.0);
            let deep = [0, 1].map(|i| snow(&w.piles[wins[i].pile.unwrap()].pile) / wins[i].rect.width());
            assert!(deep.iter().all(|d| *d > 3.0), "pixels {pixels}: only {deep:?} px deep after three minutes");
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
    fn the_cursor_plows_snow_along() {
        let cfg = quiet();
        let mut w = world(&cfg);
        run(&mut w, &cfg, &mut [], 120.0);
        let calm = Settings { snowing: 0.0, ..cfg };
        let (before, depth) = (snow(&w.screens[0].ground), w.screens[0].ground.at(450.0));
        for k in 0..=15 {
            w.tick(&calm, &mut [], &|_| true, [400.0 + 20.0 * k as f32, 755.0], Music::default());
        }
        assert!(!w.air.loose.is_empty(), "a fast plow must throw some snow up");
        for _ in 0..90 {
            w.tick(&calm, &mut [], &|_| true, [700.0, 755.0], Music::default());
        }
        let g = &w.screens[0].ground;
        assert!(depth > 5.0 && g.at(450.0) < depth * 0.7, "behind it {depth} became {}", g.at(450.0));
        assert!((700..780).any(|x| g.at(x as f32) > depth * 1.5), "nothing heaped up ahead");
        assert!((snow(g) - before).abs() < before * 0.03, "{before} became {}", snow(g));
    }

    #[test]
    fn a_closed_windows_snow_ends_up_below() {
        for pixels in [0.0, 1.0] {
            // Far from its limit, so none of it sinks in
            let cfg = Settings { pixels, amount: 500.0, max_ground: 400.0, ..quiet() };
            let mut w = world(&cfg);
            let mut wins = [win(1, 300.0, 300.0, 700.0, 600.0)];
            run(&mut w, &cfg, &mut wins, 60.0);
            let calm = Settings { snowing: 0.0, ..cfg };
            w.screens[0].flakes.clear();
            let (pile, ground) = (snow(&w.piles[0].pile), snow(&w.screens[0].ground));
            run(&mut w, &calm, &mut [], 4.0);
            let got = snow(&w.screens[0].ground) - ground;
            assert!(w.air.loose.is_empty() && got > pile * 0.85 && got < pile * 1.05, "pixels {pixels}: {pile} fell, {got} arrived");
        }
    }

    #[test]
    fn a_flick_tosses_snow_up_and_most_lands_again() {
        let cfg = quiet();
        let mut w = world(&cfg);
        let mut wins = [win(1, 300.0, 400.0, 700.0, 600.0)];
        run(&mut w, &cfg, &mut wins, 90.0);
        let calm = Settings { snowing: 0.0, ..cfg };
        w.screens[0].flakes.clear();
        let before = snow(&w.piles[0].pile);
        for up in [30.0, 45.0, 45.0, 0.0] {
            (wins[0].rect.t, wins[0].rect.b) = (wins[0].rect.t - up, wins[0].rect.b - up);
            run(&mut w, &calm, &mut wins, TICK * 1.01);
        }
        let low = snow(&w.piles[0].pile);
        assert!(low < before * 0.95 && w.air.loose.iter().any(|f| f.push[1] < 0.0), "{before} became {low}: nothing flew up");
        run(&mut w, &calm, &mut wins, 3.0);
        let after = snow(&w.piles[0].pile);
        assert!(after > before * 0.75 && after > low, "{before} became {low}, then {after}");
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
        cfg.pixels = 1.0;
        w.apply(&cfg, 1, true);
        let after = snow(&w.piles[0].pile);
        assert!((after - before).abs() < before * 0.1, "{before} became {after}");
        run(&mut w, &cfg, &mut [win(1, 300.0, 300.0, 700.0, 600.0)], 5.0);
    }
}
