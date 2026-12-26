//! The snow itself: flakes, wind and the piles they build. Plain numbers only, so it can be tested without a screen.

use crate::pile::{Blade, CELL, Pile, Spill, TURNS};
use crate::settings::Settings;
use crate::sprites::{BITS, CLUMPS, CRYSTALS, GRID, Rng, Sprite, lerp, make, rgb, to_path};
use std::{
    f32::consts::{PI, TAU},
    mem::{replace, take},
    ops::Range,
};

/// Seconds per physics step. The GPU glides flakes between steps, so this does not limit smoothness.
pub const TICK: f32 = 1.0 / 30.0;
/// While the cursor plays with the snow or a pile comes down, piles and loose snow move on this many times per step.
pub const FINE: u32 = 4;
/// Bits of powder in the air at once, and pieces of piles. Beyond that bits hold more snow each, and pieces get wider.
const BITS_MAX: usize = 4000;
const SLABS_MAX: usize = 400;
/// Radius of the grains that snow shoved off a window leaves as, off a thin layer and off a deep heap.
const GRAIN: [f32; 2] = [2.0, 3.2];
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
    /// It lies in front of the snow, so no flake may get past it: the Dock of a Mac.
    pub solid: bool,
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
    /// Sprite; how many windows are in front of it, plus 128 if it moves on the finer clock; width and height in sprite pixels
    pub tile: [u8; 4],
}

pub struct WinPile {
    pub id: isize,
    pub pile: Pile,
    rect: Rect,
    vel: [f32; 2],
    /// Its window's place in the list when it was last seen
    z: usize,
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
    /// Extra push from the mouse or a beat
    push: [f32; 2],
    /// How fast the wind carries it. It takes a flake a moment to give in to a gust.
    drift: f32,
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
}

/// Size on screen of one clump pixel, kept whole so clumps stay crisp.
fn pixel(cfg: &Settings, scale: f32) -> f32 {
    (cfg.px_size * scale).round().max(1.0)
}

/// How much snow a loose bit usually holds, in square px.
fn pinch(cfg: &Settings, scale: f32) -> f32 {
    let px = if on(cfg.pixels) { pixel(cfg, scale) } else { 0.0 };
    (6.0 * scale * scale).max(1.5 * px * px)
}

/// Speed after something fell for a moment in which it would gain `gain`, if the air lets it fall at `top` at most.
fn sink(v: f32, gain: f32, top: f32) -> f32 {
    (v + gain) / (1.0 + gain * v.abs() / (top * top))
}

pub fn on(v: f32) -> bool {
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
            drift: 0.0,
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
        }
    }

    /// Puts it somewhere new, on whole pixels: a clump that falls straight down then has sharp sides all the way.
    fn place(&mut self, x: f32, y: f32) {
        self.mid = [(x - self.half[0]).round() + self.half[0], y];
        self.pos = self.mid;
        self.was = self.mid;
        self.push = [0.0; 2];
        self.turn = self.turn.map(|t| t % TAU);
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
            tile: [self.sprite, if self.in_front() { 0 } else { 127 }, size[0], size[1]],
        }
    }
}

/// A bit of loose snow in the air. Many of them make a spray of powder.
#[derive(Clone, Copy)]
struct Bit {
    pos: [f32; 2],
    was: [f32; 2],
    vel: [f32; 2],
    /// Square px of snow in it
    vol: f32,
    /// Its personality, from 0 to 1
    r: f32,
    /// Radius of a round grain, 0 for powder
    grain: f32,
    /// The shape it is drawn with in pixel snow
    sprite: u8,
    from: Origin,
}

/// Where loose snow comes from.
#[derive(Clone, Copy)]
struct Origin {
    /// The window it fell off, which it must not land on again
    skip: isize,
    /// That window's place in the list. The ones before it hide the snow.
    z: usize,
    /// How high it lay. It never gets past the first floor below that.
    y: f32,
}

/// A piece of a pile that came off whole. It keeps its shape, and crumbles bit by bit as it falls.
struct Slab {
    /// How high the lower and the upper edge of each column lie above `pos`
    cols: Vec<[f32; 2]>,
    /// Its left end, and the line the pile it comes from lay on
    pos: [f32; 2],
    was: [f32; 2],
    vel: [f32; 2],
    /// Its personality, from 0 to 1
    r: f32,
    /// What crumbled off it but is not worth a bit of powder yet
    crumbs: f32,
    from: Origin,
    /// Where it starts in the GPU's list of depths, and its highest point
    offset: u32,
    high: f32,
}

/// What the GPU needs to know to draw one slab.
pub struct Piece {
    pub pos: [f32; 2],
    pub high: f32,
    pub offset: u32,
    pub len: u32,
    pub seed: f32,
    pub z: usize,
}

/// Everything that is in the air besides the flakes, and what is needed to throw up more.
struct Air {
    rng: Rng,
    bits: Vec<Bit>,
    slabs: Vec<Slab>,
    sprites: Vec<Sprite>,
    scale: f32,
}

impl Air {
    /// Sends `vol` square px of snow into the air as powder. `each` picks a place and a speed for every bit.
    fn puff(&mut self, cfg: &Settings, vol: f32, from: Origin, mut each: impl FnMut(&mut Rng) -> [[f32; 2]; 2]) {
        // The more powder there is already, the more each bit stands for.
        let one = pinch(cfg, self.scale) * (1.0 + self.bits.len() as f32 / 800.0);
        let n = (vol / one + self.rng.f()) as usize;
        let room = BITS_MAX - self.bits.len();
        let one = if n > room { vol / room.max(1) as f32 } else { one };
        for _ in 0..n.min(room) {
            let [pos, vel] = each(&mut self.rng);
            let r = self.rng.f();
            // In pixel snow powder is tiny bits.
            let sprite = (CLUMPS + (r * BITS as f32) as usize) as u8;
            self.bits.push(Bit { pos, was: pos, vel, vol: one, grain: 0.0, sprite, r, from });
        }
    }

    /// Blows up to `depth` px of snow off some columns. `left` and `base` say where the pile lies.
    fn dust(&mut self, cfg: &Settings, pile: &mut Pile, [left, base]: [f32; 2], cols: Range<usize>, depth: f32, vel: [f32; 2], from: Origin) {
        let (a, wide, high) = (left + cols.start as f32 * pile.cell, cols.len() as f32 * pile.cell, base - pile.top(cols.start));
        let vol = pile.take(cols, depth);
        self.puff(cfg, vol, from, |rng| [[a + rng.f() * wide, high - rng.f() * 3.0], [vel[0] * rng.range(0.6, 1.1), vel[1] * rng.range(0.5, 1.2)]]);
    }

    /// Up to `depth` px of snow come off some columns in whole pieces, moving at `vel`. What is too thin to hold together turns to powder.
    fn shed(&mut self, cfg: &Settings, pile: &mut Pile, [left, base]: [f32; 2], cols: Range<usize>, depth: f32, vel: [f32; 2], from: Origin) {
        let mut a = cols.start;
        while a < cols.end {
            let room = SLABS_MAX - self.slabs.len();
            let ahead = a..(a + 8).min(cols.end);
            let thick = ahead.clone().map(|i| pile.top(i).min(depth)).sum::<f32>() / ahead.len() as f32;
            // Thin snow breaks into short pieces. They get longer when much comes down at once, and the last one is no sliver.
            let wide = (thick * self.rng.range(2.4, 5.0)).clamp(12.0 * self.scale, 110.0 * self.scale) * (1.0 + self.slabs.len() as f32 / 120.0) / pile.cell;
            let b = if room <= 1 || (cols.end - a) as f32 <= wide * 1.4 { cols.end } else { a + wide as usize };
            let part = pile.lift(a..b, depth);
            let (high, mut crumbs) = (part.iter().map(|c| c[1]).fold(0.0, f32::max), 0.0);
            let pos = [left + a as f32 * pile.cell, base];
            if room == 0 || thick < 2.5 * self.scale {
                let (vol, n) = (part.iter().map(|c| c[1] - c[0]).sum::<f32>() * pile.cell, part.len() as f32);
                self.puff(cfg, vol, from, |rng| {
                    let i = rng.f() * n;
                    let c = part[i as usize];
                    [[pos[0] + i * pile.cell, base - lerp(c[0], c[1], rng.f())], [vel[0] + rng.range(-25.0, 25.0), vel[1] * rng.range(0.6, 1.1)]]
                });
            } else {
                let vel = [vel[0] + self.rng.range(-14.0, 14.0) * self.scale, vel[1] * self.rng.range(0.65, 1.05) + self.rng.range(-35.0, 35.0) * self.scale];
                let mut part = part;
                // Cracks open where it breaks.
                for (k, gap) in [0.45, 0.2, 0.07].into_iter().enumerate().take(part.len() / 4) {
                    for i in [k, part.len() - 1 - k] {
                        let c = &mut part[i];
                        let got = (c[1] - c[0]) * gap;
                        *c = [c[0] + got * 0.4, c[1] - got * 0.6];
                        crumbs += got * pile.cell;
                    }
                }
                self.slabs.push(Slab { cols: part, pos, was: pos, vel, r: self.rng.f(), crumbs, from, offset: 0, high });
            }
            a = b;
        }
    }

    /// The smallest dot of snow there is to see, in square px.
    fn dot(&self, cfg: &Settings) -> f32 {
        let across = if on(cfg.pixels) { pixel(cfg, self.scale) } else { self.scale * PI.sqrt() };
        across * across
    }

    /// Snow shoved off a window leaves as small round grains, `r` px across the middle: more snow, more of them. What is
    /// less than one makes a smaller one. In pixel snow a grain is a clump of about that size, and they are counted by its
    /// pixels, so that as much is seen to fall as came off.
    fn grains(&mut self, cfg: &Settings, vol: f32, r: f32, from: Origin, mut each: impl FnMut(&mut Rng) -> [[f32; 2]; 2]) {
        let want = (PI * r * r).min(vol).max(self.dot(cfg));
        // The shapes nearest to that size, and how much one of them shows on average
        let (shapes, one) = if on(cfg.pixels) {
            let px = pixel(cfg, self.scale);
            let area: Vec<f32> = self.sprites.iter().map(|s| s.cols.iter().map(|&c| c as f32).sum::<f32>() * px * px).collect();
            let off = |a: f32| (a / want).ln().abs();
            let best = area.iter().fold(f32::MAX, |best, &a| best.min(off(a)));
            let fits: Vec<usize> = (0..area.len()).filter(|&i| off(area[i]) <= best + 0.35).collect();
            let one = fits.iter().map(|&i| area[i]).sum::<f32>() / fits.len() as f32;
            (fits.into_iter().map(|i| i as u8).collect(), one)
        } else {
            (vec![0], want)
        };
        let n = ((vol / one).round().max(1.0) as usize).min(BITS_MAX - self.bits.len());
        for _ in 0..n {
            let [pos, vel] = each(&mut self.rng);
            let grain = (want / PI).sqrt() * self.rng.range(0.85, 1.15);
            let sprite = shapes[(self.rng.f() * shapes.len() as f32) as usize];
            self.bits.push(Bit { pos, was: pos, vel, vol: vol / n as f32, grain, sprite, r: self.rng.f(), from });
        }
    }
}

/// The cursor, followed as if on a short spring. The raw position jumps from pixel to pixel and would jerk the snow about.
#[derive(Default)]
struct Hand {
    pos: [f32; 2],
    vel: [f32; 2],
}

impl Hand {
    const SPRING: f32 = 75.0;

    fn follow(&mut self, to: [f32; 2], dt: f32) {
        let fade = (-Self::SPRING * dt).exp();
        for i in 0..2 {
            let off = self.pos[i] - to[i];
            let c = self.vel[i] + Self::SPRING * off;
            self.pos[i] = to[i] + (off + c * dt) * fade;
            self.vel[i] = (self.vel[i] - c * Self::SPRING * dt) * fade;
        }
    }

    /// Where the cursor will be when the snow is on the screen, so the snow does not trail behind it.
    fn ahead(&self, dt: f32) -> [f32; 2] {
        [0, 1].map(|i| self.pos[i] + self.vel[i] * (2.0 / Self::SPRING + dt))
    }
}

/// Goes from 0 to 1 without a jolt at either end.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[derive(Default)]
struct Wind {
    /// Everything but the gust, in px/s
    steady: f32,
    /// Seconds until the next gust, how long this one has been blowing, and how long it blows at any one place
    next: f32,
    age: f32,
    len: f32,
    /// How fast it blows at its strongest. Below zero it blows to the left; 0 when there is none.
    power: f32,
    /// Where the snow starts and ends, from left to right
    span: [f32; 2],
    side: f32,
    music: f32,
    music_goal: f32,
}

impl Wind {
    /// A gust rolls over the screens at this many px/s.
    const FRONT: f32 = 1100.0;

    /// The gust at `x`, in px/s. It swells and fades there, sooner at the side it comes from.
    fn gust(&self, x: f32) -> f32 {
        if self.power == 0.0 {
            return 0.0;
        }
        let way = if self.power > 0.0 { x - self.span[0] } else { self.span[1] - x };
        let t = (self.age - way.max(0.0) / Self::FRONT) / self.len;
        self.power * if t < 0.4 { ease(t / 0.4) } else { ease((1.0 - t) / 0.6) }
    }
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
    /// Monitors that are gone, or had another display scaling. One that was only switched off gets its snow back.
    away: Vec<Screen>,
    pub piles: Vec<WinPile>,
    air: Air,
    wind: Wind,
    time: f64,
    ticks: u32,
    cursor: Option<[f32; 2]>,
    hand: Hand,
    /// Seconds for which piles and loose snow still need the finer clock
    lively: f32,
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

/// The screen on whose floor loose snow at `x` ends up. Where screens stand above each other, that is the first one below the place it comes from.
fn under(screens: &mut [Screen], x: f32, y: f32, from: Origin) -> Option<&mut Screen> {
    let holds = |s: &&mut Screen| x >= s.rect.l && x < s.rect.r && from.y <= s.rect.b && y < s.rect.b + 60.0;
    screens.iter_mut().filter(holds).min_by(|a, b| a.rect.b.total_cmp(&b.rect.b))
}

impl World {
    pub fn new(cfg: &Settings, seed: u64, scale: f32) -> World {
        let air = Air { rng: Rng::new(seed), bits: vec![], slabs: vec![], sprites: make(cfg, seed), scale };
        let wind = Wind { next: 6.0, side: 1.0, ..Default::default() };
        World { screens: vec![], away: vec![], piles: vec![], air, wind, time: 0.0, ticks: 0, cursor: None, hand: Hand::default(), lively: 0.0 }
    }

    pub fn sprites(&self) -> &[Sprite] {
        &self.air.sprites
    }

    /// The display scaling that all sizes and speeds were worked out for
    pub fn scale(&self) -> f32 {
        self.air.scale
    }

    /// Is there snow in the air that the beat of the music can move?
    pub fn dances(&self, cfg: &Settings) -> bool {
        let moves = on(cfg.music) && cfg.music_power > 0.0 && (cfg.music_move > 1.5 || !straight(cfg));
        moves && self.screens.iter().any(|s| !s.hidden && !s.flakes.is_empty())
    }

    /// Size on screen of one pixel of pixel snow.
    pub fn pixel(&self, cfg: &Settings) -> f32 {
        pixel(cfg, self.air.scale)
    }

    /// Takes over another display scaling. `set_screens` has to come next.
    pub fn rescale(&mut self, cfg: &Settings, scale: f32) {
        self.air.scale = scale;
        self.air.bits.clear();
        self.air.slabs.clear();
        self.piles.clear();
        self.apply(cfg, 0, false);
    }

    /// Replaces the list of monitors. Each is its area and the y its bottom pile rests on.
    pub fn set_screens(&mut self, areas: &[(Rect, f32)]) {
        let mut old = take(&mut self.screens);
        old.append(&mut self.away);
        let cell = CELL * self.air.scale;
        for &(rect, floor) in areas {
            // A monitor that did not change keeps its snow.
            if let Some(i) = old.iter().position(|s| s.rect == rect && s.ground.cell == cell) {
                self.screens.push(Screen { floor, ..old.swap_remove(i) });
                continue;
            }
            let ground = Pile::new(rect.width(), cell, false, self.air.rng.f());
            self.screens.push(Screen { rect, floor, ground, wins: vec![], covered: false, hidden: false, flakes: vec![] });
        }
        self.away = old;
        self.wind.span = areas.iter().fold([f32::MAX, f32::MIN], |s, (r, _)| [s[0].min(r.l), s[1].max(r.r)]);
    }

    /// Takes over changed settings. `seed` picks the set of random clumps.
    pub fn apply(&mut self, cfg: &Settings, seed: u64, redraw: bool) {
        if redraw {
            self.air.sprites = make(cfg, seed);
        }
        for s in self.screens.iter_mut().chain(&mut self.away) {
            s.flakes.iter_mut().for_each(|f| f.style(cfg, &self.air.sprites, self.air.scale));
        }
    }

    /// Points a fresh window list at the piles those windows already have.
    pub fn attach(&self, wins: &mut [Win]) {
        for w in wins.iter_mut().filter(|w| w.ledge) {
            w.pile = self.piles.iter().position(|p| p.id == w.id);
        }
    }

    pub fn clear_piles(&mut self) {
        let grounds = self.screens.iter_mut().chain(&mut self.away).map(|s| &mut s.ground);
        self.piles.iter_mut().map(|p| &mut p.pile).chain(grounds).for_each(Pile::clear);
    }

    /// One physics step for all but the loose snow. `dropped` tells whether a window that left the list was closed or minimized.
    /// After it, `play` has to run `steps` times.
    pub fn tick(&mut self, cfg: &Settings, wins: &mut [Win], dropped: &dyn Fn(isize) -> bool, cursor: [f32; 2], music: Music) {
        self.time += TICK as f64;
        self.ticks += 1;
        self.follow_windows(cfg, wins, dropped);
        self.blow(cfg, music);
        self.lift_snow(cfg, wins);
        let old_cursor = self.cursor.replace(cursor).unwrap_or(cursor);
        if on(cfg.mouse) && on(cfg.mouse_sweep) && self.near_snow(cfg, wins, old_cursor, cursor) {
            if self.lively <= 0.0 {
                self.hand = Hand { pos: old_cursor, vel: [0, 1].map(|i| (cursor[i] - old_cursor[i]) / TICK) };
            }
            self.lively = self.lively.max(0.5);
        }
        self.fall(cfg, wins, music.beat, old_cursor, cursor);
        self.age(cfg);
    }

    /// How many times `play` has to run before the next `tick`.
    pub fn steps(&self) -> u32 {
        if self.lively > 0.0 { FINE } else { 1 }
    }

    /// Moves the piles and the loose snow on by `dt` seconds.
    pub fn play(&mut self, cfg: &Settings, wins: &[Win], cursor: [f32; 2], dt: f32) {
        let plows = self.lively > 0.0 && on(cfg.mouse) && on(cfg.mouse_sweep);
        // A flick of the mouse goes far in one step, but must not skip any snow.
        let far = (cursor[0] - self.hand.pos[0]).hypot(cursor[1] - self.hand.pos[1]).max(self.hand.vel[0].hypot(self.hand.vel[1]) * dt);
        let n = if plows { (far / (cfg.mouse_size * self.air.scale * 0.15)).ceil().clamp(1.0, 8.0) } else { 1.0 };
        for _ in 0..n as usize {
            if plows {
                self.hand.follow(cursor, dt / n);
                self.sweep(cfg, wins, dt / n);
            }
            self.settle(cfg, dt / n);
        }
        self.fall_slabs(cfg, wins, dt);
        self.fall_bits(cfg, wins, dt);
        self.lively = if self.air.slabs.is_empty() { self.lively - dt } else { self.lively.max(0.3) };
    }

    /// Moves each pile with its window, shakes snow loose, and drops the piles of windows that went away.
    fn follow_windows(&mut self, cfg: &Settings, wins: &mut [Win], dropped: &dyn Fn(isize) -> bool) {
        let cell = CELL * self.air.scale;
        for w in wins.iter_mut() {
            // Snow needs a visible gap above the window.
            let room = |s: &Screen| w.rect.l < s.rect.r && w.rect.r > s.rect.l && w.rect.t < s.rect.b && w.rect.t - s.rect.t >= 4.0;
            // On a Mac, the Dock lies where the bottom would be.
            let wanted = on(if w.solid { cfg.pile_ground } else { cfg.pile_windows });
            let holds = w.ledge && wanted && self.screens.iter().any(room);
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
            self.air.shed(cfg, &mut p.pile, [p.rect.l + INSET, p.rect.t], all, f32::MAX, p.vel.map(|v| v * 0.4), Origin { skip: id, z: p.z, y: p.rect.t });
        }
        for (z, w) in wins.iter_mut().enumerate().filter(|(_, w)| w.pile.is_some()) {
            let i = self.piles.iter().position(|p| p.id == w.id).unwrap_or_else(|| {
                let pile = Pile::new(w.rect.width() - 2.0 * INSET, cell, true, self.air.rng.f());
                self.piles.push(WinPile { id: w.id, pile, rect: w.rect, vel: [0.0; 2], z, spill: [[0.0; 2]; 2] });
                self.piles.len() - 1
            });
            w.pile = Some(i);
            let p = &mut self.piles[i];
            p.z = z;
            let old = replace(&mut p.rect, w.rect);
            let at = [old.l + INSET, old.t];
            if (old.width() - w.rect.width()).abs() > 0.5 {
                // Resized: snow stays where it was on screen, and what lay over the lost part falls.
                let had = p.pile.len();
                let len = ((w.rect.width() - 2.0 * INSET) / cell).ceil().max(1.0) as usize;
                let cut = if (old.r - w.rect.r).abs() < 1.0 { ((w.rect.l - old.l) / cell).round() as isize } else { 0 };
                let from = (cut.max(0) as usize).min(had);
                let to = (cut + len as isize).clamp(from as isize, had as isize) as usize;
                for lost in [0..from, to..had] {
                    self.air.shed(cfg, &mut p.pile, at, lost, f32::MAX, [0.0; 2], Origin { skip: w.id, z, y: at[1] });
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
            if vel != before && p.pile.high > 1.0 {
                self.lively = self.lively.max(0.5);
            }
            p.pile.jolt(vel[0] - before[0], shake, scale);
            // A fast window trails powder.
            let fast = ((vel[0].hypot(vel[1]) / scale - 500.0) / 1500.0).clamp(0.0, 1.0) * shake;
            if fast > 0.0 {
                let n = fast * p.pile.len() as f32 * cell / (30.0 * scale) + self.air.rng.f();
                for _ in 0..n as usize {
                    let i = (self.air.rng.f() * p.pile.len() as f32) as usize;
                    let v = [vel[0] * self.air.rng.range(0.1, 0.6), vel[1] * 0.3 - self.air.rng.range(20.0, 120.0) * scale];
                    self.air.dust(cfg, &mut p.pile, at, i..i + 1, 1.5 * scale, v, Origin { skip: 0, z, y: at[1] });
                }
            }
            // When the window drops away or stops on its way up, the top of the pile is left in the air.
            let lift = ((vel[1] - before[1]) / scale * shake - 300.0) / 2000.0;
            if lift > 0.0 {
                let (all, depth) = (0..p.pile.len(), p.pile.peak() * lift.min(0.5));
                self.air.shed(cfg, &mut p.pile, at, all, depth, [before[0], before[1] * 0.35], Origin { skip: 0, z, y: at[1] });
            }
        }
    }

    /// Works out the wind for this step.
    fn blow(&mut self, cfg: &Settings, music: Music) {
        let (w, rng, scale) = (&mut self.wind, &mut self.air.rng, self.air.scale);
        let lean = if cfg.wind != 0.0 { cfg.wind.signum() } else { 1.0 };
        if on(cfg.gusts) && !straight(cfg) {
            // A shorter interval set in the menu takes effect at once.
            w.next = (w.next - TICK).min(cfg.gust_every * 1.5);
            if w.next <= 0.0 && w.power == 0.0 {
                let side = if rng.f() < 0.75 { lean } else { -lean };
                (w.age, w.len) = (0.0, rng.range(5.0, 9.0));
                w.power = cfg.gust_power * rng.range(0.55, 1.0) * side * scale;
                w.next = cfg.gust_every * rng.range(0.5, 1.5);
            }
        }
        if w.power != 0.0 {
            w.age += TICK;
            if w.age > w.len + (w.span[1] - w.span[0]) / Wind::FRONT || straight(cfg) {
                w.power = 0.0;
            }
        }
        if music.beat && cfg.music_move < 1.5 {
            w.side = if on(cfg.music_move) { lean } else { -w.side };
            // Flakes only give in to part of a wind that turns this often.
            w.music_goal = w.side * (200.0 + 330.0 * music.level) * cfg.music_power / 100.0;
        }
        w.music_goal *= 0.93;
        w.music += (w.music_goal - w.music) * 0.2;
        let storm = if cfg.style as u8 == 4 { 190.0 * lean } else { 0.0 };
        w.steady = if straight(cfg) { 0.0 } else { (cfg.wind + storm + w.music) * scale };
    }

    /// A gust drags loose snow along the piles and blows powder off them.
    fn lift_snow(&mut self, cfg: &Settings, wins: &[Win]) {
        let (wind, scale) = (&self.wind, self.air.scale);
        if wind.power == 0.0 || cfg.gust_blow == 0.0 {
            return;
        }
        let force = |x: f32| ease((wind.gust(x).abs() / scale - 40.0) / 360.0) * cfg.gust_blow / 100.0;
        let lift = |air: &mut Air, pile: &mut Pile, at: [f32; 2], z: usize| {
            pile.drift(|x| [wind.gust(at[0] + x) * 0.5, force(at[0] + x) * 0.3 * scale]);
            let n = pile.len() as f32 * pile.cell / (45.0 * scale);
            for _ in 0..(n + air.rng.f()) as usize {
                let i = (air.rng.f() * pile.len() as f32) as usize;
                let x = at[0] + i as f32 * pile.cell;
                if pile.top(i) > 2.0 * scale && air.rng.f() < force(x) * 1.6 {
                    let vel = [wind.gust(x) * air.rng.range(0.6, 1.1), air.rng.range(-150.0, -20.0) * scale];
                    air.dust(cfg, pile, at, i..i + 1, 2.5 * scale, vel, Origin { skip: 0, z, y: at[1] });
                }
            }
        };
        for (z, w) in wins.iter().enumerate() {
            if let Some(i) = w.pile {
                lift(&mut self.air, &mut self.piles[i].pile, [w.rect.l + INSET, w.rect.t], z);
            }
        }
        for s in self.screens.iter_mut().filter(|s| !s.hidden) {
            lift(&mut self.air, &mut s.ground, [s.rect.l, s.floor], 0);
        }
    }

    /// Is the cursor on its way through a pile, or about to be?
    fn near_snow(&self, cfg: &Settings, wins: &[Win], from: [f32; 2], [x, y]: [f32; 2]) -> bool {
        let far = cfg.mouse_size * self.air.scale + 2.0 * (x - from[0]).hypot(y - from[1]);
        let near = |p: &Pile, l: f32, base: f32| {
            p.high > 0.5 && x > l - far && x < l + p.len() as f32 * p.cell + far && y > base - p.high - far && y < base + far
        };
        from != [x, y]
            && (self.screens.iter().any(|s| !s.hidden && near(&s.ground, s.rect.l, s.floor))
                || wins.iter().any(|w| w.pile.is_some_and(|i| near(&self.piles[i].pile, w.rect.l + INSET, w.rect.t))))
    }

    /// The cursor drives the snow along that it passes through.
    fn sweep(&mut self, cfg: &Settings, wins: &[Win], dt: f32) {
        let scale = self.air.scale;
        let (at, vel) = (self.hand.ahead(dt), self.hand.vel);
        let (size, fast) = (cfg.mouse_size * scale * 0.25, vel[0].hypot(vel[1]));
        // Faster than this is no stroke through snow but a jump, and at a crawl it leaves the snow alone.
        if fast < 5.0 || fast > 12_000.0 * scale {
            return;
        }
        let slope = cfg.steep.to_radians().tan().clamp(0.5, 1.5);
        let Some(s) = self.screens.iter_mut().find(|s| !s.hidden && s.rect.has(at[0], at[1])) else { return };
        let plow = |air: &mut Air, pile: &mut Pile, left: f32, base: f32, from: Origin| {
            let up = base - at[1];
            // Further down it is on the window or the taskbar, busy with other things.
            if up < 0.0 || up > pile.high + size * 2.0 || at[0] < left - size || at[0] > left + pile.len() as f32 * pile.cell + size {
                return;
            }
            let thrown = pile.plow(&Blade { x: at[0] - left, up, size, vel }, slope, dt);
            let (high, right) = (base - pile.at(at[0] - left), left + pile.len() as f32 * pile.cell);
            air.puff(cfg, thrown, from, |rng| {
                let (x, along) = (rng.range(-0.9, 1.3) * size * vel[0].signum(), rng.range(0.25, 0.95));
                // Not past the pile's ends: there it would show up in thin air.
                [[(at[0] + x).clamp(left, right), high - rng.f() * size * 0.5], [vel[0] * along, vel[1].min(0.0) * 0.5 - rng.range(0.05, 0.3) * fast.min(1800.0 * scale)]]
            });
        };
        plow(&mut self.air, &mut s.ground, s.rect.l, s.floor, Origin { skip: 0, z: 0, y: s.floor });
        for (i, &k) in s.wins.iter().enumerate() {
            let r = wins[k].rect;
            let Some(p) = wins[k].pile.map(|i| &mut self.piles[i]) else { continue };
            // A window being dragged takes its snow along with the cursor.
            if p.vel == [0.0; 2] && !s.wins[..i].iter().any(|&f| wins[f].rect.has(at[0], r.t - 1.0)) {
                plow(&mut self.air, &mut p.pile, r.l + INSET, r.t, Origin { skip: 0, z: k, y: r.t });
            }
        }
    }

    fn fall(&mut self, cfg: &Settings, wins: &[Win], beat: bool, from: [f32; 2], cursor: [f32; 2]) {
        let (wind, Air { rng, sprites, scale, .. }) = (&self.wind, &mut self.air);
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
            let solid = s.wins.iter().map(|&k| &wins[k]).find(|w| w.solid);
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
                // Gusts are weaker close to the ground. Light flakes give in to the wind sooner and go along further.
                let low = ((f.mid[1] - r.t) / high).clamp(0.0, 1.0);
                let blows = (wind.steady + wind.gust(f.mid[0]) * (1.0 - 0.45 * low * low)) * f.light;
                f.drift += (blows - f.drift) * TICK / (1.25 - 0.7 * f.light);
                let (air, dx, dy) = if straight { (0.0, 0.0, 0.0) } else { (f.drift + swirl * eddy, dx, dy) };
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
                let top = |w: &Win| w.rect.t - w.pile.map_or(0.0, |p| self.piles[p].pile.at(x - w.rect.l - INSET));
                let stop = solid.filter(|w| x >= w.rect.l && x < w.rect.r && y1 >= top(w));
                let pick = (f.lane == Lane::FrontSticky && stop.is_none()).then_some(f.r[5]);
                let spot = match stop {
                    Some(Win { pile: Some(p), .. }) => Some((*p, 1)),
                    Some(_) => {
                        f.landed = true;
                        continue;
                    }
                    None if pick.is_some() || f.lane == Lane::Land => hit(wins, &s.wins, &self.piles, x, [y0, y1], pick, 0),
                    None => None,
                };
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
                        pile.stamp(x, &sprites[f.sprite as usize], pixel(cfg, scale), max * scale);
                        pile.add(x, wide * n, (n - 1.0) * wide * f.half[1], max * scale);
                    }
                } else {
                    pile.add(x, wide * build.max(1.0), f.half[0] * f.half[0] * 1.6 * build, max * scale);
                }
            }
        }
    }

    /// Moves the pieces of piles that are coming down. They crumble in the air and sink into the snow they land on.
    fn fall_slabs(&mut self, cfg: &Settings, wins: &[Win], dt: f32) {
        let (scale, cell) = (self.air.scale, CELL * self.air.scale);
        let mut slabs = take(&mut self.air.slabs);
        slabs.retain_mut(|s| {
            let n = s.cols.len();
            let mid = s.pos[0] + n as f32 * cell / 2.0;
            s.high = s.cols.iter().map(|c| c[1]).fold(0.0, f32::max);
            let Some(q) = under(&mut self.screens, mid, s.pos[1] - s.high, s.from) else {
                return false;
            };
            if q.hidden {
                return false;
            }
            // Without the thin ends
            let thick = s.cols[n / 4..n - n / 4].iter().map(|c| c[1] - c[0]).sum::<f32>() / (n - n / 4 * 2) as f32;
            s.was = s.pos;
            s.vel[1] = sink(s.vel[1], 1500.0 * scale * dt, (400.0 + 90.0 * s.r + 60.0 * (thick / scale).sqrt()) * scale);
            s.vel[0] += ((self.wind.steady + self.wind.gust(mid)) * 0.3 - s.vel[0]) * dt * 1.5;
            s.pos = [0, 1].map(|i| s.pos[i] + s.vel[i] * dt);

            // The air wears it down, most of all at its ends and along its lower edge.
            let wear = (0.12 + s.vel[1].abs() / scale * 0.0007) * (thick + scale) * dt;
            let ends = (n as f32 * 0.25).min(10.0 * scale / cell);
            for (i, c) in s.cols.iter_mut().enumerate() {
                let end = i.min(n - 1 - i) as f32 / ends;
                let k = i as f32 + s.r * 90.0;
                let rough = 1.0 + 0.45 * (k * 0.83).sin() + 0.35 * (k * 0.31).sin();
                let got = (wear * rough * (1.0 + 6.0 * (1.0 - end).max(0.0).powi(2))).min(c[1] - c[0]);
                *c = [c[0] + got * 0.6, c[1] - got * 0.4];
                s.crumbs += got * cell;
            }
            if s.crumbs > 2.0 * pinch(cfg, scale) {
                self.air.puff(cfg, take(&mut s.crumbs), s.from, |rng| {
                    // Half of it comes off the ends.
                    let t = rng.f() * if rng.f() < 0.5 { 1.0 } else { 0.12 };
                    let t = if rng.f() < 0.5 { t } else { 0.999 - t };
                    let c = s.cols[(t * n as f32) as usize];
                    let at = [s.pos[0] + t * n as f32 * cell, s.pos[1] - lerp(c[0], c[1], rng.f())];
                    [at, [s.vel[0] + rng.range(-35.0, 35.0) * scale, s.vel[1] * rng.range(0.5, 0.95)]]
                });
            }

            if s.vel[1] > 0.0 {
                let mut landed = 0.0;
                for (i, c) in s.cols.iter_mut().enumerate().filter(|(_, c)| c[1] > c[0]) {
                    let x = s.pos[0] + (i as f32 + 0.5) * cell;
                    let (y0, y1) = (s.was[1] - c[0], s.pos[1] - c[0]);
                    let (pile, left, base) = match hit(wins, &q.wins, &self.piles, x, [y0, y1], None, s.from.skip) {
                        Some((p, _)) => {
                            let p = &mut self.piles[p];
                            (&mut p.pile, p.rect.l + INSET, p.rect.t)
                        }
                        None if y1 >= q.floor - q.ground.at(x - q.rect.l) => (&mut q.ground, q.rect.l, q.floor),
                        None => continue,
                    };
                    // As much of it as has reached the surface goes over into the pile, and is squeezed out to both sides.
                    let got = (y1 - base + pile.at(x - left)).clamp(0.0, c[1] - c[0]);
                    c[0] += got;
                    if base != q.floor || on(cfg.pile_ground) {
                        let out = (i as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                        pile.pour(x - left, got * cell * 0.88, s.vel[0] * 0.5 + out * s.vel[1] * 0.15);
                        landed += got * cell;
                    }
                }
                self.air.puff(cfg, landed * 0.12, s.from, |rng| {
                    let t = rng.range(-1.0, 1.0);
                    let x = mid + t * n as f32 * cell / 2.0;
                    [[x, s.pos[1] - 2.0], [t * rng.range(40.0, 260.0) * scale, -rng.range(40.0, 230.0) * scale]]
                });
            }
            s.cols.iter().any(|c| c[1] - c[0] > 0.3)
        });
        self.air.slabs = slabs;
    }

    /// Moves the powder in the air.
    fn fall_bits(&mut self, cfg: &Settings, wins: &[Win], dt: f32) {
        let scale = self.air.scale;
        self.air.bits.retain_mut(|b| {
            b.was = b.pos;
            // Air holds light powder back more than packed grains.
            let (gain, top, held, blown) = if b.grain > 0.0 { (1500.0, 420.0 + 100.0 * b.r, 1.5, 0.3) } else { (1100.0, 170.0 + 230.0 * b.r, 2.6, 0.8) };
            b.vel[1] = sink(b.vel[1], gain * scale * dt, top * scale);
            b.vel[0] += ((self.wind.steady + self.wind.gust(b.pos[0])) * blown - b.vel[0]) * (dt * held).min(1.0);
            b.pos = [0, 1].map(|i| b.pos[i] + b.vel[i] * dt);
            let (x, y0, y1) = (b.pos[0], b.was[1], b.pos[1]);
            let Some(s) = under(&mut self.screens, x, y1, b.from) else {
                return false;
            };
            if s.hidden {
                return false;
            }
            if b.vel[1] <= 0.0 {
                return true;
            }
            let (pile, left) = match hit(wins, &s.wins, &self.piles, x, [y0, y1], None, b.from.skip) {
                Some((p, _)) => {
                    let p = &mut self.piles[p];
                    (&mut p.pile, p.rect.l + INSET)
                }
                None if y1 < s.floor - s.ground.at(x - s.rect.l) => return true,
                None if !on(cfg.pile_ground) => return false,
                None => (&mut s.ground, s.rect.l),
            };
            // Spread wide: a spray that comes down in one place must not leave a row of bumps.
            pile.sprinkle(x - left, 14.0 * scale + 2.0 * b.vol.sqrt(), b.vol);
            false
        });
    }

    /// Lets all piles slide, and turns what slides off a window into powder.
    fn settle(&mut self, cfg: &Settings, dt: f32) {
        let (scale, slope) = (self.air.scale, cfg.steep.to_radians().tan());
        for p in &mut self.piles {
            let over = p.pile.step(dt, slope, scale);
            if !p.pile.stirred() {
                continue;
            }
            for (end, got) in over.into_iter().enumerate() {
                let spill = &mut p.spill[end];
                *spill = [spill[0] + got[0], spill[1] + got[1]];
                // Grains off a thin layer are finer than those off a deep heap.
                let n = p.pile.len();
                let reach = ((170.0 * scale / p.pile.cell) as usize).min(n);
                let deep = (0..reach).map(|i| p.pile.top(if end == 0 { i } else { n - 1 - i })).fold(0.0, f32::max);
                let r = (0.13 * deep).clamp(GRAIN[0] * scale, GRAIN[1] * scale);
                // Shoved snow goes as soon as it makes a grain. Less than that lets go too, after a while, if it can be seen.
                let (shoved, gathered, dot) = (p.pile.swept(), spill[0], self.air.dot(cfg));
                let ready = if shoved { gathered >= (PI * r * r).max(dot) || gathered >= dot && self.air.rng.f() < dt * 1.5 } else { gathered >= 2.0 * pinch(cfg, scale) };
                if !ready {
                    continue;
                }
                let [vol, push] = take(spill);
                let speed = push / vol;
                // Down with the cursor, or up, as well as sideways
                let down = if shoved { p.pile.shove[1].clamp(-1800.0 * scale, 1800.0 * scale) } else { 0.0 };
                // It leaves from the pile's own end, as thick as the pile is there. Set apart from it, it would seem to come out of nowhere.
                let (edge, out, last) = if end == 0 { (p.rect.l + INSET, -1.0, 0) } else { (p.rect.r - INSET, 1.0, p.pile.len() - 1) };
                let high = p.pile.top(last).max(2.0 * scale);
                let from = Origin { skip: p.id, z: p.z, y: p.rect.t };
                let each = |rng: &mut Rng| {
                    let at = [edge + out * rng.range(0.0, speed.abs() * dt), p.rect.t - rng.f() * high];
                    let along = if shoved { rng.range(0.85, 1.15) } else { rng.range(0.5, 1.0) };
                    [at, [p.vel[0] + speed * along + out * rng.range(0.0, 25.0) * scale, p.vel[1] * 0.5 + down + rng.range(0.0, 60.0) * scale]]
                };
                if shoved {
                    self.air.grains(cfg, vol, r, from, each);
                } else {
                    self.air.puff(cfg, vol, from, each);
                }
            }
        }
        for s in &mut self.screens {
            s.ground.step(dt, slope, scale);
        }
    }

    /// What piles do slowly: pack, melt, and sink back to their limit.
    fn age(&mut self, cfg: &Settings) {
        let (scale, turn) = (self.air.scale, self.ticks as usize);
        let melt = cfg.melt / 60.0 * TICK * TURNS as f32 * scale;
        for p in &mut self.piles {
            p.pile.age(turn, cfg.max_window * scale, || melt * self.air.rng.range(0.5, 1.5));
        }
        for s in &mut self.screens {
            s.ground.age(turn, cfg.max_ground * scale, || melt * self.air.rng.range(0.5, 1.5));
            if !on(cfg.pile_ground) {
                // Switched off in the menu: sink away instead of blinking out.
                s.ground.fade();
            }
        }
    }

    /// A step and all that belongs to it, as the main loop runs them. `cursor` tells where the cursor is after so many seconds of it.
    #[cfg(test)]
    pub fn whole(&mut self, cfg: &Settings, wins: &mut [Win], dropped: &dyn Fn(isize) -> bool, cursor: &dyn Fn(f32) -> [f32; 2], music: Music) {
        self.tick(cfg, wins, dropped, cursor(0.0), music);
        for k in 0..self.steps() {
            let dt = TICK / self.steps().max(1) as f32;
            self.play(cfg, wins, cursor(k as f32 * dt), dt);
            self.depths(&mut vec![]);
        }
    }

    /// Melting is too slow to draw every step. True on the steps that should be.
    pub fn melted(&self) -> bool {
        (self.ticks as usize).is_multiple_of(TURNS)
    }

    /// Is anything on this screen in motion?
    pub fn busy(&self, i: usize) -> bool {
        let s = &self.screens[i];
        !self.air.bits.is_empty()
            || !self.air.slabs.is_empty()
            || s.flakes.iter().any(|f| !s.covered || f.in_front())
            || s.ground.sliding()
            || self.piles.iter().any(|p| p.pile.sliding())
    }

    /// Writes this screen's flakes for the GPU, in px from its top left corner.
    pub fn flakes(&self, cfg: &Settings, i: usize, out: &mut Vec<Inst>) {
        let (s, fine, tw) = (&self.screens[i], !on(cfg.pixels), cfg.twinkle / 100.0);
        let origin = [s.rect.l, s.rect.t];
        let shown = |f: &&Flake| (!s.covered || f.in_front()) && f.pos[1] + f.half[1] > s.rect.t;
        let glint = |f: &Flake| if tw > 0.0 { 1.0 - tw * (0.5 + 0.5 * (self.time * (2.0 + 4.0 * f.r[1]) as f64 + (f.r[2] * TAU) as f64).sin() as f32) } else { 1.0 };
        out.clear();
        out.extend(s.flakes.iter().filter(shown).map(|f| f.inst(origin, &self.air.sprites, fine, glint(f))));
        let (scale, px, [r, g, b_]) = (self.air.scale, pixel(cfg, self.air.scale), rgb(cfg.pile_top).map(|c| (c * 255.0) as u8));
        out.extend(self.air.bits.iter().filter(|b| s.rect.has(b.pos[0], b.pos[1])).map(|b| {
            let local = |p: [f32; 2]| [p[0] - origin[0], p[1] - origin[1]];
            let (sprite, half, size, alpha) = if fine && b.grain > 0.0 {
                // The round sprite fills 0.9 of its square.
                (1, [b.grain / 0.9; 2], [GRID as u8; 2], 255)
            } else if fine {
                // Many small solid ones and a few big faint ones look like powder.
                let big = b.r * b.r;
                (0, [lerp(1.7, 4.2, big) * scale; 2], [GRID as u8; 2], lerp(255.0, 90.0, big) as u8)
            } else {
                let c = &self.air.sprites[b.sprite as usize];
                (b.sprite, [(c.w + 2) as f32 * px / 2.0, (c.h + 2) as f32 * px / 2.0], [c.w as u8 + 2, c.h as u8 + 2], 255)
            };
            let color = if fine { [r, g, b_, alpha] } else { [255, 255, 255, alpha] };
            let hides = s.wins.partition_point(|&k| k < b.from.z).min(127) as u8;
            Inst { from: local(b.was), to: local(b.pos), half, turn: [0.0; 2], color, tile: [sprite, 128 | hides, size[0], size[1]] }
        }));
    }

    /// The pieces of piles that are coming down, `glide` of the way from where they were to where they are.
    pub fn pieces(&self, glide: f32) -> impl Iterator<Item = Piece> + use<'_> {
        self.air.slabs.iter().map(move |s| Piece {
            pos: [0, 1].map(|i| lerp(s.was[i], s.pos[i], glide)),
            high: s.high,
            offset: s.offset,
            len: s.cols.len() as u32,
            seed: s.r,
            z: s.from.z,
        })
    }

    /// Writes the depths of all piles for the GPU, then the edges of the pieces in the air, and notes where each one starts.
    pub fn depths(&mut self, out: &mut Vec<[f32; 2]>) {
        out.clear();
        self.piles.iter_mut().map(|p| &mut p.pile).chain(self.screens.iter_mut().map(|s| &mut s.ground)).for_each(|p| p.write(out));
        for s in &mut self.air.slabs {
            s.offset = out.len() as u32;
            out.extend_from_slice(&s.cols);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { l: 0.0, t: 0.0, r: 1200.0, b: 800.0 };

    fn world(cfg: &Settings) -> World {
        let mut w = World::new(cfg, 7, 1.0);
        w.set_screens(&[(SCREEN, 760.0)]);
        w
    }

    fn win(id: isize, l: f32, t: f32, r: f32, b: f32) -> Win {
        Win { id, rect: Rect { l, t, r, b }, ledge: true, solid: false, pile: None }
    }

    /// Runs the world with every window visible on the one screen and the cursor out of the way.
    fn run(w: &mut World, cfg: &Settings, wins: &mut [Win], seconds: f32) {
        w.screens[0].wins = (0..wins.len()).collect();
        for _ in 0..(seconds / TICK) as usize {
            w.whole(cfg, wins, &|_| true, &|_| [-500.0, -500.0], Music::default());
        }
    }

    fn quiet() -> Settings {
        Settings { gusts: 0.0, wind: 0.0, turbulence: 0.0, melt: 0.0, build: 100.0, px_size: 3.0, ..Default::default() }
    }

    #[test]
    fn snow_builds_on_windows_and_at_the_bottom_in_both_modes() {
        for pixels in [0.0, 1.0] {
            let cfg = Settings { pixels, amount: 600.0, build: 100.0, px_size: 3.0, ..Default::default() };
            let mut w = world(&cfg);
            let mut wins = [win(1, 300.0, 300.0, 700.0, 600.0)];
            run(&mut w, &cfg, &mut wins, 60.0);
            assert!(w.piles[0].pile.volume() > 500.0, "window, pixels {pixels}: {}", w.piles[0].pile.volume());
            assert!(w.screens[0].ground.volume() > 1000.0, "bottom, pixels {pixels}");
            run(&mut w, &cfg, &mut wins, 900.0);
            assert!(w.piles[0].pile.high <= cfg.max_window + 14.0 * w.piles[0].pile.cell, "window pile grew past its limit");
            assert!(w.screens[0].ground.high <= cfg.max_ground + 14.0 * w.screens[0].ground.cell, "bottom pile grew past its limit");
        }
    }

    /// Asked for by the user: snow can slide under the Dock and stays there, but none falls through it.
    #[test]
    fn snow_slides_under_what_lies_in_front_of_it_but_never_falls_through() {
        for pixels in [0.0, 1.0] {
            for ledge in [true, false] {
                let cfg = Settings { pixels, amount: 2000.0, speed: 300.0, ..quiet() };
                let mut w = world(&cfg);
                let mut dock = [Win { ledge, solid: true, ..win(1, 200.0, 710.0, 1000.0, 760.0) }];
                run(&mut w, &cfg, &mut dock, 40.0);
                let deep = |w: &World, from, to| w.screens[0].ground.span(from, to).map(|i| w.screens[0].ground.top(i)).fold(0.0, f32::max);
                let (middle, edge) = (deep(&w, 500.0, 700.0), deep(&w, 206.0, 210.0));
                assert!(middle < 0.5 && edge > 2.0, "pixels {pixels}, ledge {ledge}: {middle} fell through, {edge} slid under");
                assert_eq!(w.piles.iter().any(|p| p.pile.volume() > 500.0), ledge, "pixels {pixels}: snow on it");
                w.screens[0].ground.pour(600.0, 3000.0, 0.0);
                run(&mut w, &cfg, &mut dock, 10.0);
                assert!(deep(&w, 500.0, 700.0) > 5.0, "pixels {pixels}, ledge {ledge}: what lay under it is gone");
            }
        }
    }

    #[test]
    fn the_dock_goes_with_the_bottom_and_not_with_windows() {
        for (pile_windows, pile_ground) in [(0.0, 1.0), (1.0, 0.0)] {
            let cfg = Settings { pile_windows, pile_ground, amount: 2000.0, speed: 300.0, ..quiet() };
            let mut w = world(&cfg);
            let mut wins = [Win { solid: true, ..win(1, 28.0, 710.0, 1172.0, 760.0) }, win(2, 300.0, 300.0, 700.0, 600.0)];
            run(&mut w, &cfg, &mut wins, 20.0);
            let ids: Vec<_> = w.piles.iter().map(|p| p.id).collect();
            assert_eq!(ids, [if pile_ground == 1.0 { 1 } else { 2 }], "windows {pile_windows}, bottom {pile_ground}");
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
                    w.whole(&cfg, &mut [], &|_| true, &|_| [-500.0; 2], Music { level: 1.0, beat: k % 15 == 0 });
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
            let deep = [0, 1].map(|i| w.piles[wins[i].pile.unwrap()].pile.volume() / wins[i].rect.width());
            assert!(deep.iter().all(|d| *d > 3.0), "pixels {pixels}: only {deep:?} px deep after three minutes");
        }
    }

    #[test]
    fn pile_rides_along_and_drops_when_the_window_closes() {
        let cfg = quiet();
        let mut w = world(&cfg);
        let mut wins = vec![win(1, 300.0, 300.0, 700.0, 600.0)];
        run(&mut w, &cfg, &mut wins, 60.0);
        let before = w.piles[0].pile.volume();
        // A slow drag loses nothing.
        for _ in 0..60 {
            wins[0].rect.l += 3.0;
            wins[0].rect.r += 3.0;
            run(&mut w, &cfg, &mut wins, TICK * 1.01);
        }
        let after = w.piles[0].pile.volume();
        assert!(after > before * 0.98, "slow drag shook snow off: {before} to {after}");
        // One fast drag: 0.4 seconds, 500 px, speeding up and slowing down like a hand does.
        let calm = Settings { snowing: 0.0, ..cfg.clone() };
        let mut drag = |w: &mut World, path: &dyn Fn(f32) -> f32, seconds: f32| {
            let (before, home) = (w.piles[0].pile.volume(), wins[0].rect);
            for i in 1..=(seconds / TICK) as usize {
                let x = path(i as f32 * TICK);
                (wins[0].rect.l, wins[0].rect.r) = (home.l + x, home.r + x);
                run(w, &calm, &mut wins, TICK * 1.01);
            }
            1.0 - w.piles[0].pile.volume() / before
        };
        let lost = drag(&mut w, &|t| 250.0 * (1.0 - (t / 0.4 * PI).cos()), 0.4);
        assert!(lost > 0.08 && lost < 0.45, "one fast drag lost {lost}");
        // Shaking it hard, three times a second, for a second.
        let lost = drag(&mut w, &|t| 150.0 * (t * 3.0 * TAU).sin(), 1.0);
        assert!(lost > 0.3 && lost < 0.8, "a hard shake lost {lost}");
        // Closing turns the rest into falling clumps, which reach the bottom.
        let ground = w.screens[0].ground.volume();
        run(&mut w, &calm, &mut [], TICK * 1.01);
        assert!(w.piles.is_empty() && !w.air.slabs.is_empty());
        run(&mut w, &calm, &mut [], 5.0);
        assert!(w.air.slabs.is_empty() && w.air.bits.is_empty() && w.screens[0].ground.volume() > ground);
    }

    #[test]
    fn two_monitors_share_a_window_and_one_can_be_unplugged() {
        let cfg = Settings { pixels: 1.0, amount: 1500.0, speed: 300.0, ..quiet() };
        let mut w = World::new(&cfg, 7, 1.0);
        // The second one is smaller and stands lower.
        let second = Rect { l: 1200.0, t: 150.0, r: 2000.0, b: 750.0 };
        w.set_screens(&[(SCREEN, 760.0), (second, 710.0)]);
        let mut wins = [win(1, 900.0, 400.0, 1600.0, 600.0)];
        let mut go = |w: &mut World, seconds: f32| {
            w.screens.iter_mut().for_each(|s| s.wins = vec![0]);
            (0..(seconds / TICK) as usize).for_each(|_| w.whole(&cfg, &mut wins, &|_| true, &|_| [-500.0; 2], Music::default()));
        };
        go(&mut w, 40.0);
        let half = |w: &World, from: f32| (0..20).map(|i| w.piles[0].pile.at(from + i as f32 * 10.0)).sum::<f32>() / 20.0;
        assert!(half(&w, 50.0) > 3.0 && half(&w, 400.0) > 3.0, "the window has snow on {} and {} px", half(&w, 50.0), half(&w, 400.0));
        assert!(w.screens.iter().all(|s| s.ground.volume() > 500.0));

        let before = [0, 1].map(|i| w.screens[i].ground.volume());
        w.set_screens(&[(SCREEN, 760.0)]);
        go(&mut w, 1.0);
        assert!(w.screens.len() == 1 && w.screens[0].ground.volume() > before[0] * 0.95, "the monitor that stayed lost its snow");
        // It was only switched off for a moment, and meanwhile the user picked another kind of snow.
        let smooth = Settings { pixels: 0.0, ..cfg.clone() };
        w.apply(&smooth, 1, true);
        w.set_screens(&[(SCREEN, 760.0), (second, 710.0)]);
        assert!(w.screens[1].ground.volume() > before[1] * 0.95, "the monitor that came back lost its snow");
        let mut drawn = vec![];
        w.flakes(&smooth, 1, &mut drawn);
        assert!(!drawn.is_empty());
        w.set_screens(&[(SCREEN, 760.0)]);
        w.clear_piles();
        w.set_screens(&[(SCREEN, 760.0), (second, 710.0)]);
        assert!(w.screens.iter().all(|s| s.ground.volume() == 0.0), "cleared snow came back");
    }

    #[test]
    fn another_display_scaling_resizes_the_snow_and_its_piles_wait_for_the_old_one() {
        let cfg = Settings { amount: 1500.0, speed: 300.0, ..quiet() };
        let mut wins = [win(1, 300.0, 300.0, 700.0, 600.0)];
        let mut go = |w: &mut World, scale: f32, area: Rect| {
            w.rescale(&cfg, scale);
            w.set_screens(&[(area, area.b - 40.0)]);
            let kept = w.screens[0].ground.volume();
            run(w, &cfg, &mut wins, 20.0);
            assert_eq!((w.screens[0].ground.cell, w.piles[0].pile.cell), (CELL * scale, CELL * scale));
            assert!(w.piles[0].pile.volume() > 500.0, "no snow on the window at {scale}");
            let flakes = &w.screens[0].flakes;
            (kept, w.screens[0].ground.volume(), flakes.iter().map(|f| f.half[0]).sum::<f32>() / flakes.len() as f32)
        };
        let mut w = World::new(&cfg, 7, 1.0);
        let (_, snow, big) = go(&mut w, 1.5, SCREEN);
        // The monitor is switched off, and Windows makes do with a small one that is not scaled.
        let (_, _, small) = go(&mut w, 1.0, Rect { r: 1024.0, b: 768.0, ..SCREEN });
        assert!((big / small / 1.5 - 1.0).abs() < 0.1, "flakes are {big} px at 150% and {small} px at 100%");
        // Every change in the menu sizes all flakes again, also those that are waiting.
        w.apply(&cfg, 0, false);
        let (kept, _, size) = go(&mut w, 1.5, SCREEN);
        assert!(snow > 500.0 && kept == snow, "of {snow} px of snow {kept} came back");
        assert!((size / big - 1.0).abs() < 0.1, "flakes of {big} px became {size}");
        let (kept, ..) = go(&mut w, 1.0, SCREEN);
        assert_eq!(kept, 0.0, "a pile made for 150% shows up at 100%");
    }

    #[test]
    fn music_is_listened_to_exactly_while_it_can_move_snow() {
        for n in 0..48 {
            let bit = |k: u32| (n >> k & 1) as f32;
            let cfg = Settings { pixels: bit(0), straight: bit(1), snowing: bit(2), music_power: 100.0 * bit(3), music_move: (n / 16) as f32, ..quiet() };
            let after = |level: f32| {
                let mut w = world(&cfg);
                (0..30).for_each(|k| w.whole(&cfg, &mut [], &|_| true, &|_| [-500.0; 2], Music { level, beat: level > 0.0 && k % 15 == 0 }));
                w
            };
            let (mut loud, silent) = (after(1.0), after(0.0));
            let places = |w: &World| w.screens[0].flakes.iter().map(|f| f.pos).collect::<Vec<_>>();
            assert_eq!(loud.dances(&cfg), places(&loud) != places(&silent), "{cfg:?}");
            assert!(!loud.dances(&Settings { music: 0.0, ..cfg.clone() }));
            loud.screens[0].hidden = true;
            assert!(!loud.dances(&cfg));
        }
    }

    #[test]
    fn snow_stays_on_its_monitor_when_one_stands_above_the_other() {
        let upper = Rect { l: 0.0, t: -800.0, r: 1200.0, b: 0.0 };
        // Without and with a taskbar on the upper one, in both orders Windows may list them, and with a window on either.
        for case in 0..8 {
            let (floor, first, top) = ([0.0, -40.0][case & 1], case >> 1 & 1, [-500.0, 30.0][case >> 2]);
            let cfg = Settings { amount: 3000.0, speed: 400.0, max_ground: 400.0, ..quiet() };
            let (mut w, mut both) = (World::new(&cfg, 7, 1.0), [(upper, floor), (SCREEN, 760.0)]);
            both.rotate_left(first);
            w.set_screens(&both);
            let home = (top > 0.0) as usize ^ first;
            w.screens[home].wins = vec![0];
            let go = |w: &mut World, cfg: &Settings, wins: &mut [Win], seconds: f32| {
                (0..(seconds / TICK) as usize).for_each(|_| w.whole(cfg, wins, &|_| true, &|_| [-5000.0; 2], Music::default()));
            };
            go(&mut w, &cfg, &mut [win(1, 300.0, top, 700.0, top + 200.0)], 20.0);
            w.screens.iter_mut().for_each(|s| (s.flakes, s.wins) = (vec![], vec![]));
            // Thin snow below, so nothing can hide a floor that lets something through.
            w.screens.iter_mut().for_each(|s| s.ground.clear());
            let pile = w.piles[0].pile.volume();
            go(&mut w, &Settings { snowing: 0.0, ..cfg }, &mut [], 5.0);
            let got = [home, 1 - home].map(|i| w.screens[i].ground.volume() / pile);
            assert!(got[0] > 0.85 && got[1] < 0.005, "floor {floor}, listed {both:?}, window at {top}: its monitor got {}, the other {}", got[0], got[1]);
            assert!(w.air.slabs.is_empty() && w.air.bits.is_empty());
        }
    }

    /// Numbers that only ever grow get coarse: after a week, crystals stopped turning and glints stuttered.
    #[test]
    fn flakes_turn_and_glint_as_smoothly_after_months() {
        let cfg = Settings { pixels: 0.0, spin: 400.0, twinkle: 100.0, speed: 400.0, amount: 100.0, ..quiet() };
        let mut w = world(&cfg);
        run(&mut w, &cfg, &mut [], 1.0);
        w.time = 1e7;
        w.screens[0].flakes.iter_mut().for_each(|f| f.turn = [1e7; 2]);
        let (mut jolt, mut old, mut now): (u8, Vec<Inst>, _) = (0, vec![], vec![]);
        for _ in 0..600 {
            run(&mut w, &cfg, &mut [], TICK * 1.01);
            w.flakes(&cfg, 0, &mut now);
            let jump = |a: &Inst| now.iter().find(|b| b.from == a.to).map_or(0, |b| b.color[3].abs_diff(a.color[3]));
            jolt = old.iter().map(jump).fold(jolt, u8::max);
            old.clone_from(&now);
        }
        assert!((5..30).contains(&jolt), "a glint changes by {jolt} of 255 from one step to the next");
        assert!(w.screens[0].flakes.iter().all(|f| f.turn[1].abs() < 1000.0));
    }

    #[test]
    fn a_window_that_is_only_out_of_sight_keeps_its_snow() {
        let cfg = quiet();
        let mut w = world(&cfg);
        run(&mut w, &cfg, &mut [win(1, 300.0, 300.0, 700.0, 600.0)], 40.0);
        let before = w.piles[0].pile.volume();
        // Another virtual desktop: gone from the list, but neither closed nor minimized.
        w.screens[0].wins.clear();
        w.whole(&cfg, &mut [], &|_| false, &|_| [0.0; 2], Music::default());
        // A trickle off the ends of a full pile is fine, falling down is not.
        assert!(w.piles[0].pile.volume() > before * 0.99);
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
        let (before, depth) = (w.screens[0].ground.volume(), w.screens[0].ground.at(450.0));
        for k in 0..=15 {
            w.whole(&calm, &mut [], &|_| true, &|t| [400.0 + 20.0 * k as f32 + 600.0 * t, 755.0], Music::default());
        }
        assert!(!w.air.bits.is_empty(), "a fast plow must throw some snow up");
        for _ in 0..90 {
            w.whole(&calm, &mut [], &|_| true, &|_| [720.0, 755.0], Music::default());
        }
        let g = &w.screens[0].ground;
        assert!(depth > 5.0 && g.at(450.0) < depth * 0.7, "behind it {depth} became {}", g.at(450.0));
        assert!((700..780).any(|x| g.at(x as f32) > depth * 1.5), "nothing heaped up ahead");
        assert!((g.volume() - before).abs() < before * 0.03, "{before} became {}", g.volume());
    }

    /// Asked for by the user: playing with the piles must not leave spikes.
    #[test]
    fn a_cursor_that_scrubs_through_snow_leaves_it_smooth() {
        for pixels in [0.0, 1.0] {
            let cfg = Settings { pixels, amount: 2000.0, speed: 300.0, build: 300.0, ..quiet() };
            let mut w = world(&cfg);
            run(&mut w, &cfg, &mut [], 40.0);
            w.screens[0].flakes.clear();
            // Heaps higher than the limit would sink in.
            let calm = Settings { snowing: 0.0, max_ground: 400.0, ..cfg };
            let hand = |t: f32| [600.0 + 330.0 * (t * 0.8 * TAU).sin(), 735.0 + 14.0 * (t * 2.3 * TAU).sin()];
            let (before, depth, mut worst) = (w.screens[0].ground.volume(), w.screens[0].ground.at(600.0), 0.0f32);
            for k in 0..60 {
                w.whole(&calm, &mut [], &|_| true, &|t| hand(k as f32 * TICK + t), Music::default());
                let g = &w.screens[0].ground;
                // How far a tip stands out from the snow 6 px beside it
                worst = (10..1190).map(|x| x as f32).map(|x| g.at(x) - g.at(x - 6.0).max(g.at(x + 6.0))).fold(worst, f32::max);
            }
            assert!(depth > 30.0 && worst < 7.0, "pixels {pixels}: a spike of {worst} px in snow {depth} px deep");
            run(&mut w, &calm, &mut [], 3.0);
            let g = &w.screens[0].ground;
            assert!(g.at(600.0) < depth * 0.6, "pixels {pixels}: {depth} px became {}, that is no track", g.at(600.0));
            assert!((g.volume() - before).abs() < before * 0.02, "pixels {pixels}: {before} became {}", g.volume());
        }
    }

    /// Asked for by the user: snow that the cursor pushes off a window must not stand at its end as if against a wall,
    /// and must drop from there instead of jumping away.
    #[test]
    fn snow_pushed_to_the_end_of_a_window_pours_over_it() {
        for pixels in [0.0, 1.0] {
            // Where the cursor goes from the middle, how fast in px/s, and the pile's last column on that side
            for (to, speed, end) in [(670.0f32, 250.0, 391.0), (285.0, 250.0, 0.0), (715.0, 1200.0, 391.0)] {
                let cfg = Settings { pixels, amount: 2000.0, speed: 300.0, build: 400.0, front: 0.0, behind: 0.0, ..quiet() };
                let (mut w, mut wins) = (world(&cfg), [win(1, 300.0, 300.0, 700.0, 600.0)]);
                run(&mut w, &cfg, &mut wins, 40.0);
                w.screens[0].flakes.clear();
                let calm = Settings { snowing: 0.0, ..cfg };
                let (below, mut wall, mut far, mut gap, mut most, mut grains) = (w.screens[0].ground.volume(), 0.0f32, 0.0f32, f32::MAX, 0, 0);
                // The cursor is there already, as a real one would be, not arriving out of nowhere.
                w.cursor = Some([500.0, 290.0]);
                for k in 0..45 {
                    let hand = |t: f32| [500.0 + (to - 500.0) * ((k as f32 * TICK + t) * speed / (to - 500.0).abs()).min(1.0), 290.0];
                    w.whole(&calm, &mut wins, &|_| true, &hand, Music::default());
                    wall = wall.max(w.piles[0].pile.at(end));
                    // What went over the end comes from the window, what the cursor throws into the air does not.
                    // Further down it drifts as snow does.
                    far = w.air.bits.iter().filter(|b| b.from.skip == 1 && b.pos[1] < 600.0).fold(far, |far, b| far.max(300.0 - b.pos[0]).max(b.pos[0] - 700.0));
                    // How far beyond the pile's own end the nearest of it is
                    let past = |x: f32| if end == 0.0 { 300.0 + INSET - x } else { x - (700.0 - INSET) };
                    // At this end only: what trickles off the far one would hide any gap here.
                    gap = w.air.bits.iter().filter(|b| b.from.skip == 1 && past(b.pos[0]) > -200.0).fold(gap, |gap, b| gap.min(past(b.pos[0])));
                    most = most.max(w.air.bits.iter().filter(|b| b.from.skip == 1).count());
                    grains = grains.max(w.air.bits.iter().filter(|b| b.from.skip == 1 && b.grain > 0.0).count());
                }
                let face = w.piles[0].pile.at(end);
                run(&mut w, &calm, &mut wins, 5.0);
                let fell = w.screens[0].ground.volume() - below;
                assert!(wall < 7.0, "pixels {pixels}, to {to}: {wall} px of snow stood at the very end");
                assert!(far < 0.7 * speed, "pixels {pixels}, to {to}: snow got {far} px from the window, farther than that push can fling it");
                // No farther out than the cursor gets in one step of the snow
                assert!(gap < speed * TICK / FINE as f32 + 1.0, "pixels {pixels}, to {to}: snow showed up {gap} px away from the pile");
                assert!(face < 1.0, "pixels {pixels}, to {to}: {face} px was left standing at the very end, like a little wall");
                assert!(most < 150, "pixels {pixels}, to {to}: {most} bits of snow were coming down at once");
                assert!(fell > 100.0, "pixels {pixels}, to {to}: only {fell} went over the end");
                // Asked for by the user: it must look natural. As faint powder alone, the heap seems to melt where it stands.
                assert!(grains >= 2, "pixels {pixels}, to {to}: {grains} grains of snow came off");
            }
        }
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
            let (pile, ground) = (w.piles[0].pile.volume(), w.screens[0].ground.volume());
            // Asked for by the user: it comes down as a pile, not as a cloud of dots.
            run(&mut w, &calm, &mut [], 0.3);
            let whole: f32 = w.air.slabs.iter().flat_map(|s| &s.cols).map(|c| (c[1] - c[0]) * CELL).sum();
            assert!(whole > pile * 0.7 && w.air.slabs.len() < 30, "pixels {pixels}: of {pile}, {whole} is left in {} pieces", w.air.slabs.len());
            run(&mut w, &calm, &mut [], 4.0);
            let got = w.screens[0].ground.volume() - ground;
            assert!(w.air.slabs.is_empty() && w.air.bits.is_empty() && got > pile * 0.85 && got < pile * 1.05, "pixels {pixels}: {pile} fell, {got} arrived");
        }
    }

    /// Asked for by the user: snow that just falls on a window stays there. Only a push sends it over the sides.
    #[test]
    fn snowfall_does_not_run_over_the_sides_of_a_window() {
        for (pixels, px_size) in [(0.0, 1.0), (1.0, 1.0), (1.0, 3.0), (2.0, 2.0)] {
            let cfg = Settings { pixels, px_size, amount: 3000.0, speed: 400.0, behind: 0.0, front: 0.0, ..quiet() };
            let (mut w, mut wins, mut over) = (world(&cfg), [win(1, 300.0, 300.0, 700.0, 600.0)], 0);
            for _ in 0..90 {
                run(&mut w, &cfg, &mut wins, 1.0);
                over += w.air.bits.len();
            }
            let p = &w.piles[0].pile;
            let (end, middle) = (p.at(1.0).max(p.at(390.0)), p.at(196.0));
            assert!(over == 0, "pixels {pixels}, size {px_size}: {over} bits went over the sides");
            assert!(middle > 14.0 && end < 6.0, "pixels {pixels}, size {px_size}: {middle} px in the middle, {end} px at the ends");
            // A hand that shakes the window still gets some off.
            for k in 0..12 {
                let to = 300.0 + 90.0 * (k % 2) as f32;
                (wins[0].rect.l, wins[0].rect.r) = (to, to + 400.0);
                run(&mut w, &cfg, &mut wins, TICK * 1.01);
                over += w.air.bits.len();
            }
            assert!(over > 10, "pixels {pixels}, size {px_size}: shaking the window loosens nothing");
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
        let before = w.piles[0].pile.volume();
        for up in [30.0, 45.0, 45.0, 0.0] {
            (wins[0].rect.t, wins[0].rect.b) = (wins[0].rect.t - up, wins[0].rect.b - up);
            run(&mut w, &calm, &mut wins, TICK * 1.01);
        }
        let low = w.piles[0].pile.volume();
        assert!(low < before * 0.95 && w.air.slabs.iter().any(|f| f.vel[1] < 0.0), "{before} became {low}: nothing flew up");
        run(&mut w, &calm, &mut wins, 3.0);
        let after = w.piles[0].pile.volume();
        assert!(after > before * 0.75 && after > low, "{before} became {low}, then {after}");
    }

    #[test]
    fn gusts_and_beats_move_the_air() {
        let cfg = Settings { gust_every: 3.0, wind: 0.0, ..Default::default() };
        let mut w = world(&cfg);
        let mut blow = |cfg: &Settings, beat: bool| {
            w.blow(cfg, Music { level: 1.0, beat });
            (w.wind.steady, w.wind.gust(600.0))
        };
        let strongest = (0..1200).map(|_| blow(&cfg, false).1.abs()).fold(0.0, f32::max);
        assert!(strongest > 100.0);
        let cfg = quiet();
        let mut sides = [0, 1].map(|_| {
            blow(&cfg, true);
            (0..8).map(|_| blow(&cfg, false).0).last().unwrap()
        });
        sides.sort_by(f32::total_cmp);
        assert!(sides[0] < -20.0 && sides[1] > 20.0, "beats should sway both ways: {sides:?}");
    }

    /// Asked for by the user: a gust swells and fades without a jolt.
    #[test]
    fn gusts_are_gentle() {
        let cfg = Settings { style: 3.0, gust_every: 3.0, pile_ground: 0.0, amount: 100.0, music: 0.0, ..quiet() };
        let cfg = Settings { gusts: 1.0, ..cfg };
        let mut w = world(&cfg);
        let (mut top, mut jolt, mut old) = (0.0f32, 0.0f32, vec![]);
        for _ in 0..1800 {
            w.whole(&cfg, &mut [], &|_| true, &|_| [-500.0; 2], Music::default());
            let now: Vec<_> = w.screens[0].flakes.iter().map(|f| f.drift).collect();
            top = now.iter().map(|v| v.abs()).fold(top, f32::max);
            jolt = now.iter().zip(&old).map(|(a, b): (&f32, &f32)| (a - b).abs()).fold(jolt, f32::max);
            old = now;
        }
        assert!(top > 150.0 && jolt < top * 0.05, "gusts of {top} px/s change by {jolt} px/s from one step to the next");
    }

    #[test]
    fn switching_modes_keeps_the_piles() {
        let mut cfg = quiet();
        let mut w = world(&cfg);
        run(&mut w, &cfg, &mut [win(1, 300.0, 300.0, 700.0, 600.0)], 60.0);
        let before = w.piles[0].pile.volume();
        cfg.pixels = 1.0;
        w.apply(&cfg, 1, true);
        let after = w.piles[0].pile.volume();
        assert!((after - before).abs() < before * 0.1, "{before} became {after}");
        run(&mut w, &cfg, &mut [win(1, 300.0, 300.0, 700.0, 600.0)], 5.0);
    }

    /// Tells how much processor time the physics takes at its worst: cargo test --release -- --ignored --nocapture pace
    #[test]
    #[ignore = "measures time"]
    fn pace() {
        for (look, pixels, px_size) in [("smooth", 0.0, 1.0), ("8-bit", 1.0, 1.0)] {
            let cfg = Settings { pixels, px_size, max_window: 60.0, max_ground: 120.0, melt: 0.0, ..Default::default() };
            let fast = Settings { amount: 4000.0, speed: 600.0, build: 500.0, ..cfg.clone() };
            for scene in ["calm", "scrub", "close"] {
                let mut w = World::new(&cfg, 7, 1.0);
                w.set_screens(&[(Rect { l: 0.0, t: 0.0, r: 2560.0, b: 1440.0 }, 1392.0)]);
                let mut wins: Vec<Win> = (0..6).map(|i| win(i, 40.0 + 420.0 * i as f32, 300.0 + 90.0 * i as f32, 440.0 + 420.0 * i as f32, 1000.0)).collect();
                run(&mut w, &fast, &mut wins, 40.0);
                run(&mut w, &cfg, &mut wins, 3.0);
                if scene == "close" {
                    // Three at once
                    wins.truncate(3);
                    w.screens[0].wins.truncate(3);
                }
                let (start, mut worst) = (std::time::Instant::now(), 0.0f64);
                for k in 0..60 {
                    let hand = |s: f32| [1280.0 + 900.0 * ((k as f32 * TICK + s) * 3.0).sin(), 1340.0 + 30.0 * ((k as f32 * TICK + s) * 11.0).cos()];
                    let step = std::time::Instant::now();
                    w.whole(&cfg, &mut wins, &|_| true, &|s| if scene == "scrub" { hand(s) } else { [-500.0; 2] }, Music::default());
                    worst = worst.max(step.elapsed().as_secs_f64() * 1000.0);
                }
                let air = (w.air.slabs.len(), w.air.bits.len());
                println!("{look:7} {scene:6} {:6.2} ms per second, worst step {worst:.2} ms, in the air at the end {air:?}", start.elapsed().as_secs_f64() * 500.0);
            }
        }
    }

    /// How much snow a falling grain shows, in square px
    fn seen(w: &World, cfg: &Settings, b: &Bit) -> f32 {
        if !on(cfg.pixels) {
            return PI * b.grain * b.grain;
        }
        let px = pixel(cfg, w.air.scale);
        w.air.sprites[b.sprite as usize].cols.iter().map(|&c| c as f32).sum::<f32>() * px * px
    }

    /// Asked for by the user: what falls off must match what comes off, small and neat. In every kind of snow the grains
    /// show about as much as came off, and they are bigger off a deep heap, unless the pixels are too big to tell.
    #[test]
    fn what_falls_off_a_window_matches_the_snow_that_is_there() {
        for (pixels, px_size) in [(0.0, 1.0), (1.0, 1.0), (2.0, 1.0), (1.0, 3.0), (1.0, 8.0)] {
            // How much a grain shows on average, how much all of them show, and all that left the window, when the cursor
            // pushes a layer `deep` px thick off its end
            let push = |deep: f32| {
                let cfg = Settings { pixels, px_size, amount: 2000.0, speed: 300.0, build: 400.0, max_window: deep, front: 0.0, behind: 0.0, ..quiet() };
                let (mut w, mut wins) = (world(&cfg), [win(1, 300.0, 300.0, 700.0, 600.0)]);
                run(&mut w, &cfg, &mut wins, 40.0);
                w.screens[0].flakes.clear();
                let calm = Settings { snowing: 0.0, ..cfg.clone() };
                let (before, mut ids, mut shown) = (w.piles[0].pile.volume(), vec![], 0.0f32);
                w.cursor = Some([640.0, 296.0]);
                for k in 0..45 {
                    let hand = |t: f32| [(640.0 + 115.0 * (k as f32 * TICK + t)).min(720.0), 296.0];
                    w.whole(&calm, &mut wins, &|_| true, &hand, Music::default());
                    for b in w.air.bits.iter().filter(|b| b.grain > 0.0) {
                        if !ids.contains(&b.r.to_bits()) {
                            ids.push(b.r.to_bits());
                            shown += seen(&w, &cfg, b);
                        }
                    }
                    assert!(w.air.slabs.is_empty(), "no ragged pieces of pile");
                }
                (shown / ids.len() as f32, shown, before - w.piles[0].pile.volume())
            };
            let [thin, deep] = [6.0, 40.0].map(|d| {
                let (one, shown, off) = push(d);
                assert!(off > 50.0 && shown > 0.6 * off && shown < 1.4 * off, "pixels {pixels} of {px_size} px, a layer {d} px deep: {off} square px came off, {shown} were seen to fall");
                one
            });
            assert!(deep > 1.3 * thin || px_size == 8.0 && deep >= thin, "pixels {pixels} of {px_size} px: a grain shows {thin} square px off a thin layer, {deep} off a deep one");
        }
    }

    /// What is left over must not be seen as more than it is.
    #[test]
    fn a_leftover_smaller_than_a_grain_makes_a_smaller_one() {
        for pixels in [0.0, 1.0] {
            let cfg = Settings { pixels, px_size: 1.0, ..quiet() };
            let mut w = world(&cfg);
            w.air.grains(&cfg, 5.0, GRAIN[1], Origin { skip: 0, z: 0, y: 0.0 }, |_| [[0.0; 2]; 2]);
            let shown: f32 = w.air.bits.iter().map(|b| seen(&w, &cfg, b)).sum();
            assert!(shown > 2.0 && shown < 8.0, "pixels {pixels}: 5 square px of snow show as {shown}");
        }
    }

    /// Asked for by the user: what falls off must move as fast as the cursor that pushed it off.
    #[test]
    fn snow_leaves_a_window_as_fast_as_the_cursor_pushes_it() {
        // The middle one of the speeds, sideways and down, at which pieces leave the right end
        let leaves = |[speed, down]: [f32; 2]| {
            let cfg = Settings { amount: 2000.0, speed: 300.0, build: 400.0, max_window: 40.0, front: 0.0, behind: 0.0, ..quiet() };
            let (mut w, mut wins) = (world(&cfg), [win(1, 300.0, 300.0, 700.0, 600.0)]);
            run(&mut w, &cfg, &mut wins, 40.0);
            w.screens[0].flakes.clear();
            let calm = Settings { snowing: 0.0, ..cfg };
            let (mut seen, mut vel) = (vec![], vec![]);
            // The lower end of its path is 2 px above the window.
            let from = [450.0, 298.0 - down.max(0.0) * 270.0 / speed];
            w.cursor = Some(from);
            for k in 0..45 {
                let hand = |t: f32| {
                    let t = (k as f32 * TICK + t).min(270.0 / speed);
                    [from[0] + speed * t, from[1] + down * t]
                };
                w.whole(&calm, &mut wins, &|_| true, &hand, Music::default());
                for s in w.air.bits.iter().filter(|b| b.grain > 0.0 && b.from.skip == 1) {
                    if !seen.contains(&s.r.to_bits()) {
                        seen.push(s.r.to_bits());
                        vel.push(s.vel);
                    }
                }
            }
            [0, 1].map(|i| {
                let mut all: Vec<f32> = vel.iter().map(|v| v[i]).collect();
                all.sort_by(f32::total_cmp);
                all[all.len() / 2]
            })
        };
        for speed in [120.0, 300.0, 800.0] {
            let got = leaves([speed, 0.0])[0];
            assert!(got > 0.7 * speed && got < 1.3 * speed, "pushed at {speed} px/s, it left at {got}");
        }
        for down in [-150.0f32, 150.0] {
            let got = leaves([600.0, down])[1];
            assert!(got * down.signum() > 0.3 * down.abs(), "pushed {down} px/s down, it left at {got}");
        }
    }
}
