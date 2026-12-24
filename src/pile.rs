//! One pile of snow. Most of it lies still. What is too steep, shaken or pushed slides over the rest until it stops.

use crate::snow::TICK;
use crate::sprites::Sprite;
use std::{iter::repeat_n, mem::take, ops::Range};

/// Width of a column in px at 100% display scaling. The GPU draws smooth lines or pixels of any size from column to column,
/// so narrower ones would only cost time.
pub const CELL: f32 = 3.0;
/// How hard a slope pulls on sliding snow, in px/s². With real gravity a slide would be over before anyone saw it.
const PULL: f32 = 1100.0;
/// Speed of snow that has just come loose, in px/s
const KICK: f32 = 30.0;
/// However fast snow slides, over this many px it loses half its speed.
const BRAKE: f32 = 170.0;
/// How quickly sliding snow spreads out and how quickly its surface evens out, in px²/s. Without these it would bunch up into needles.
const SPREAD: f32 = 110.0;
const EVEN: f32 = 450.0;
/// Snow keeps sliding until the slope is this much flatter than the one it came loose on. That makes avalanches.
const STOP: f32 = 0.7;
/// Packed snow holds slopes this many times as steep as loose snow.
const HOLD: f32 = 2.2;
/// Snow sags slowly where its depth times its slope is more than this many px. So thin snow keeps its shape,
/// deep snow turns into smooth drifts, and piles get round shoulders.
const SAG: f32 = 8.0;
/// Crests are never sharper than a circle with this radius, in px: those of snow that lies still, and those of moving snow.
const ROUND: f32 = 15.0;
const DOME: f32 = 25.0;
/// The lowest px are frozen to the window: no shaking gets them off.
const CRUST: f32 = 5.0;
/// Snow keeps going over the ends of a window for this many seconds after a push.
const STIR: f32 = 1.5;
/// Radius of the lip that snow forms where the cursor shoves it over the end of a window, in px.
const LIP: f32 = 10.0;
/// Over this many px at its very end, that round comes down to nothing.
const NOSE: f32 = 16.0;
/// Aging is too slow to need every step, so the columns take turns: one in `TURNS` each step.
pub const TURNS: usize = 15;

/// The part of something that is done after `dt` seconds, when `part` of it is done after a thirtieth of a second.
fn within(dt: f32, part: f32) -> f32 {
    1.0 - (1.0 - part).powf(dt * 30.0)
}

/// A column of snow, `Pile::cell` px wide. All depths are in px.
#[derive(Clone, Copy, Default)]
struct Col {
    /// Snow that lies still
    rest: f32,
    /// How much of that, from the bottom up, has packed together
    firm: f32,
    /// Snow sliding over it, and that depth times its speed in px/s
    flow: f32,
    push: f32,
    /// The whole depth one step ago, for the GPU to glide from
    was: f32,
}

impl Col {
    fn top(&self) -> f32 {
        self.rest + self.flow
    }

    fn join(&mut self, depth: f32, speed: f32) {
        self.flow += depth;
        self.push += depth * speed;
    }

    fn lose(&mut self, depth: f32) {
        self.rest = (self.rest - depth).max(0.0);
        self.firm = self.firm.min(self.rest);
    }

    /// Takes up to `depth` px off the top. Returns how much that was and its speed.
    fn take(&mut self, depth: f32) -> [f32; 2] {
        let got = self.top().min(depth);
        if got <= 0.0 {
            return [0.0; 2];
        }
        let flow = self.flow.min(got);
        let push = if flow > 0.0 { self.push * flow / self.flow } else { 0.0 };
        self.flow -= flow;
        self.push -= push;
        self.lose(got - flow);
        [got, push / got]
    }

    /// Takes away the share `part` of what cannot hold on where the snow beside it lies `steep` px lower. Loose snow holds `lim` px.
    fn let_go(&mut self, steep: f32, lim: f32, part: f32) -> f32 {
        if steep <= lim {
            return 0.0;
        }
        let loose = ((steep - lim * STOP) * part).min(self.rest - self.firm);
        let packed = ((steep - lim * HOLD) * part).min(self.rest);
        let got = loose.max(packed);
        // Without a smallest amount, a trickle would go on forever.
        if got < 0.1 * part {
            return 0.0;
        }
        self.lose(got);
        got
    }
}

/// What went over one end of a pile: square px of snow, and that times its speed.
pub type Spill = [f32; 2];

/// The cursor as the snow feels it: something round that moves. `x` counts from the left end of the pile, `up` from its base.
pub struct Blade {
    pub x: f32,
    pub up: f32,
    pub size: f32,
    pub vel: [f32; 2],
}

pub struct Pile {
    cols: Vec<Col>,
    pub cell: f32,
    /// Where this pile starts in the GPU's list of depths
    pub offset: u32,
    pub seed: f32,
    /// Deepest column, as of the last `write`
    pub high: f32,
    /// Snow can slide off the ends, as on a window
    open: bool,
    /// The slope loose snow held in the last step
    slope: f32,
    /// Seconds for which snow still goes over the ends after something pushed it
    stir: f32,
    /// Seconds for which the ends are still cliffs after the cursor pushed the snow
    swept: f32,
    /// How fast, sideways and down, the cursor went through this snow, fading once it has gone
    pub shove: [f32; 2],
    /// Something may still change by itself
    live: bool,
    /// The columns that may have snow sliding over them
    flows: Range<usize>,
    /// Where the sliding snow goes in this step
    next: Vec<[f32; 2]>,
    flip: bool,
}

impl Pile {
    pub fn new(width: f32, cell: f32, open: bool, seed: f32) -> Pile {
        let n = (width / cell).ceil().max(1.0) as usize;
        Pile { cols: vec![Col::default(); n], cell, offset: 0, seed, high: 0.0, open, slope: 1.0, stir: 0.0, swept: 0.0, shove: [0.0; 2], live: false, flows: 0..0, next: vec![[0.0; 2]; n], flip: false }
    }

    pub fn len(&self) -> usize {
        self.cols.len()
    }

    /// Depth of column `i`.
    pub fn top(&self, i: usize) -> f32 {
        self.cols[i].top()
    }

    /// Depth at `x` px from the left end.
    pub fn at(&self, x: f32) -> f32 {
        if x < 0.0 { 0.0 } else { self.cols.get((x / self.cell) as usize).map_or(0.0, Col::top) }
    }

    /// Depth of the deepest column.
    pub fn peak(&self) -> f32 {
        self.cols.iter().map(Col::top).fold(0.0, f32::max)
    }

    /// Is any snow sliding?
    pub fn sliding(&self) -> bool {
        !self.flows.is_empty()
    }

    /// Has something pushed the snow lately? If not, nothing goes over the ends: snow that only falls stays where it is.
    pub fn stirred(&self) -> bool {
        self.stir > 0.0
    }

    /// The columns between two distances from the left end.
    pub fn span(&self, from: f32, to: f32) -> Range<usize> {
        let col = |x: f32| (x / self.cell).max(0.0) as usize;
        col(from).min(self.len())..(col(to) + 1).min(self.len())
    }

    /// The deepest column `i` may get. It rolls gently so full piles look like drifts, not like a shelf.
    fn cap(&self, i: usize, max: f32) -> f32 {
        let x = i as f32 * self.cell;
        let deep = max * (0.78 + 0.13 * (x * 0.011 + self.seed * 6.0).sin() + 0.09 * (x * 0.029 + self.seed * 17.0).sin());
        if !self.open || deep <= 0.0 {
            return deep;
        }
        // A round shoulder at each end, no steeper than loose snow can stand
        let end = (i.min(self.len() - 1 - i) as f32 + 0.5) * self.cell;
        deep * (1.0 - (-0.8 * self.slope * end / deep).exp())
    }

    /// Remembers that snow slides over column `i`.
    fn note(&mut self, i: usize) {
        self.flows = if self.flows.is_empty() { i..i + 1 } else { self.flows.start.min(i)..self.flows.end.max(i + 1) };
        self.live = true;
    }

    /// The columns of a small mound around `x`, each with its share of the snow and its side: -1 is the left foot, 1 the right.
    fn mound(&self, x: f32, wide: f32) -> impl Iterator<Item = (usize, f32, f32)> + use<> {
        let (cell, reach) = (self.cell, wide * 0.8 + self.cell * 2.0);
        let cols = self.span(x - reach, x + reach);
        let side = move |i: usize| ((i as f32 + 0.5) * cell - x) / reach;
        let part = move |i: usize| (1.0 - side(i).powi(2)).max(0.0);
        let sum: f32 = cols.clone().map(part).sum();
        cols.filter(move |_| sum > 0.0).map(move |i| (i, part(i) / sum, side(i)))
    }

    /// Where a flake `wide` px wide that lands at `x` comes to lie. It rolls downhill, but not far.
    pub fn roll(&self, mut x: f32, wide: f32) -> f32 {
        let under = |x: f32| {
            let cols = self.span(x - wide / 2.0, x + wide / 2.0);
            let n = cols.len().max(1) as f32;
            self.cols[cols].iter().map(Col::top).sum::<f32>() / n
        };
        let (hop, end) = ((wide / 2.0).max(self.cell), self.len() as f32 * self.cell);
        for _ in 0..3 {
            let (left, right) = (under((x - hop).max(0.0)), under((x + hop).min(end)));
            if left.min(right) >= under(x) {
                break;
            }
            x = if left < right { x - hop } else { x + hop }.clamp(0.0, end);
        }
        x
    }

    /// Spreads `vol` square px of snow in a small mound around `x`.
    pub fn add(&mut self, x: f32, wide: f32, vol: f32, max: f32) {
        for (i, part, _) in self.mound(x, wide) {
            // Growth slows down near the limit instead of stopping dead.
            let space = ((1.0 - self.top(i) / self.cap(i, max).max(0.1)) * 4.0).clamp(0.0, 1.0);
            self.cols[i].rest += vol * part / self.cell * space;
            self.live = true;
        }
    }

    /// Leaves a landed clump lying on the pile, pixel for pixel. A pixel is `px` px big.
    pub fn stamp(&mut self, x: f32, s: &Sprite, px: f32, max: f32) {
        let left = (x / px - s.w as f32 / 2.0).round() * px;
        for (k, &n) in s.cols.iter().enumerate() {
            let from = left + k as f32 * px;
            for i in self.span(from, from + px) {
                let (a, b) = (i as f32 * self.cell, (i + 1) as f32 * self.cell);
                let part = (b.min(from + px) - a.max(from)).max(0.0) / self.cell;
                if self.top(i) < self.cap(i, max) {
                    self.cols[i].rest += n as f32 * px * part;
                }
            }
        }
        self.live = true;
    }

    /// Powder settles around `x`, without a limit: more than the pile may hold sinks in later.
    pub fn sprinkle(&mut self, x: f32, wide: f32, vol: f32) {
        for (i, part, _) in self.mound(x, wide) {
            self.cols[i].rest += vol * part / self.cell;
            self.live = true;
        }
    }

    /// `vol` square px of snow come down at `x` and slide on at `speed`. They take some of the loose snow there along.
    pub fn pour(&mut self, x: f32, vol: f32, speed: f32) {
        let at = x / self.cell - 0.5;
        for (k, part) in [(at.floor(), 1.0 - at.rem_euclid(1.0)), (at.floor() + 1.0, at.rem_euclid(1.0))] {
            // Next to the last column, all of it lands on that one.
            let i = if (-1.0..0.0).contains(&k) { 0 } else { k as usize };
            let i = if i == self.len() { i - 1 } else { i };
            if k >= -1.0 && i < self.len() && part > 0.0 {
                let (c, got) = (&mut self.cols[i], vol * part / self.cell);
                let dug = ((c.rest - c.firm) * 0.2).min(got);
                c.lose(dug);
                c.join(dug + got, speed);
                self.note(i);
                self.stir = STIR;
            }
        }
    }

    /// The window under the pile got faster by `dv` px/s. Loose snow would rather keep its own speed; packed snow holds on longer.
    pub fn jolt(&mut self, dv: f32, shake: f32, scale: f32) {
        let share = |hold: f32| ((dv.abs() / scale * shake - hold) / 600.0).clamp(0.0, 1.0);
        let (loose, packed) = (share(80.0), share(500.0) * 0.4);
        if dv == 0.0 || loose <= 0.0 && !self.sliding() {
            return;
        }
        for c in &mut self.cols {
            let hard = (c.firm - CRUST * scale).max(0.0) * packed;
            let got = (c.rest - c.firm) * loose + hard;
            c.firm -= hard;
            c.rest -= got;
            c.flow += got;
            c.push -= c.flow * dv;
        }
        self.flows = 0..self.len();
        self.live = true;
        self.stir = STIR;
    }

    /// Wind drags loose snow along the surface. `wind` tells for each place how fast, and how many px deep it reaches.
    pub fn drift(&mut self, wind: impl Fn(f32) -> [f32; 2]) {
        for i in 0..self.len() {
            let [speed, depth] = wind(i as f32 * self.cell);
            let c = &mut self.cols[i];
            let got = depth.min(c.rest - c.firm);
            if got > 0.0 {
                c.lose(got);
                c.join(got, speed);
                self.note(i);
                self.stir = STIR;
            }
        }
    }

    /// The blade moves on for `dt` seconds. It loosens the snow in its way and drives it along and out to both sides, which leaves
    /// a groove whose walls can stand. Returns how much snow it throws into the air.
    pub fn plow(&mut self, b: &Blade, slope: f32, dt: f32) -> f32 {
        let fast = b.vel[0].hypot(b.vel[1]);
        // However fast it goes, it has hold of the snow after about half its own size.
        let grab = 1.0 - (-fast * dt / (0.45 * b.size)).exp();
        let hold = 1.0 - (-dt / 0.016).exp();
        let fly = ((fast - 350.0) / 4500.0).clamp(0.0, 0.16) * grab;
        self.shove = b.vel;
        let mut thrown = 0.0;
        for i in self.span(b.x - 3.0 * b.size, b.x + 3.0 * b.size) {
            let side = ((i as f32 + 0.5) * self.cell - b.x) / b.size;
            let low = (b.up - b.size + slope * b.size * ((side * side + 0.6).sqrt() - 0.775)).max(0.0);
            let c = &mut self.cols[i];
            let over = (c.top() - low).min(2.5 * b.size);
            if over <= 0.0 {
                continue;
            }
            let got = (over - c.flow).clamp(0.0, c.rest) * grab;
            c.lose(got);
            c.join(got, 0.0);
            // It holds the wave ahead of it together. What heaps up higher goes over it and stays behind.
            let ahead = side * b.vel[0] > 0.0;
            let near = 1.0 / (1.0 + if ahead { side / 2.5 } else { side }.powi(4));
            let carried = hold * near * (over / c.flow.max(0.01)).min(1.0);
            let speed = b.vel[0] + side * near * (90.0 + b.vel[1].abs() * 0.5 + b.vel[0].abs() * 0.2);
            c.push += (speed * c.flow - c.push) * carried;
            thrown += c.take(c.flow * fly / (1.0 + side.powi(4)))[0] * self.cell;
            self.note(i);
            (self.stir, self.swept) = (STIR, STIR);
        }
        thrown
    }

    /// Removes up to `depth` px from each column and returns how much snow that was.
    pub fn take(&mut self, cols: Range<usize>, depth: f32) -> f32 {
        self.live = true;
        self.cols[cols].iter_mut().map(|c| c.take(depth)[0]).sum::<f32>() * self.cell
    }

    /// Removes up to `depth` px from each column, in one piece. Returns how high the lower and the upper edge of that piece lay.
    pub fn lift(&mut self, cols: Range<usize>, depth: f32) -> Vec<[f32; 2]> {
        self.live = true;
        self.cols[cols].iter_mut().map(|c| (c.top(), c.take(depth)[0])).map(|(top, got)| [top - got, top]).collect()
    }

    /// Moves everything on by `dt` seconds. `slope` is the steepest that loose snow can hold, in px down per px sideways.
    /// Returns what went over the left and the right end.
    pub fn step(&mut self, dt: f32, slope: f32, scale: f32) -> [Spill; 2] {
        let mut off = [[0.0; 2]; 2];
        (self.slope, self.stir, self.swept) = (slope, self.stir - dt, self.swept - dt);
        if self.live {
            self.live = self.topple(dt, slope * self.cell, scale, &mut off);
            self.live |= self.round(dt, scale);
            if self.sliding() {
                self.slide(dt, slope, scale, &mut off);
                self.shave((slope * 1.35).min(2.5) * self.cell, scale);
                self.dome(dt, scale);
                self.live = true;
            }
        }
        if self.open && self.swept > 0.0 {
            self.brink(scale, &mut off);
        }
        if self.swept > 0.0 {
            // What the cursor shoves over leaves at the cursor's own speed, as far as flakes can be flung.
            for (end, out) in [-1.0, 1.0].into_iter().enumerate() {
                off[end][1] = off[end][0] * out * (self.shove[0] * out).clamp(KICK * scale, 1800.0 * scale);
            }
        }
        self.shove = self.shove.map(|v| v - v * (dt / 0.2).min(1.0));
        off
    }

    /// Has the cursor shoved this snow just now?
    pub fn swept(&self) -> bool {
        self.swept > 0.0
    }

    /// Snow that the cursor shoves to the end of a window rounds off over the edge, instead of standing there
    /// as if against a wall. What sticks out beyond that round goes over.
    fn brink(&mut self, scale: f32, off: &mut [Spill; 2]) {
        let (n, cell) = (self.len(), self.cell);
        for (end, off) in off.iter_mut().enumerate() {
            for k in 0..n.div_ceil(2) {
                let i = if end == 0 { k } else { n - 1 - k };
                let x = (k as f32 + 0.5) * cell;
                // Any face left standing at the very end would look like a little wall.
                let over = self.cols[i].top() - (2.0 * LIP * scale * x).sqrt() * (x / (NOSE * scale)).min(1.0);
                if over > 0.0 {
                    off[0] += self.cols[i].take(over)[0] * cell;
                    self.live = true;
                }
            }
        }
    }

    /// Where it is too steep the upper column lets go, and where it is deep it sags. Returns whether there is more to do.
    fn topple(&mut self, dt: f32, lim: f32, scale: f32, off: &mut [Spill; 2]) -> bool {
        let (n, mut more) = (self.len(), false);
        let (creep, sag) = ((25.0 * dt * (scale / self.cell).powi(2)).min(0.3), SAG * scale * lim);
        let (part, grind) = (within(dt, 0.3), within(dt, 0.2));
        // Going back and forth keeps the snow from favouring one side.
        self.flip = !self.flip;
        for k in 1..n {
            let i = if self.flip { k } else { n - k };
            if self.cols[i - 1].flow > 0.3 && self.cols[i].flow > 0.3 {
                // Snow that slides over loose bumps grinds them down.
                let d = self.cols[i - 1].rest - self.cols[i].rest;
                let (up, down) = if d > 0.0 { (i - 1, i) } else { (i, i - 1) };
                let got = (d.abs() * grind).min(self.cols[up].rest - self.cols[up].firm);
                self.cols[up].rest -= got;
                self.cols[down].rest += got;
            }
            let (a, b) = (&self.cols[i - 1], &self.cols[i]);
            // Only snow that lies still can let go, and snow sliding past props it up.
            let (up, down, side, steep) = if a.rest > b.rest { (i - 1, i, KICK, a.rest - b.top()) } else { (i, i - 1, -KICK, b.rest - a.top()) };
            if steep * self.cols[up].rest <= sag && steep <= lim {
                continue;
            }
            let got = self.cols[up].let_go(steep, lim, part);
            if got > 0.0 {
                self.cols[down].join(got, side * scale);
                self.note(down);
                continue;
            }
            let sink = steep - sag / self.cols[up].rest;
            if sink > 0.02 {
                let (c, all) = (&mut self.cols[up], sink * creep);
                // Packed snow sags too, but takes its time.
                let got = all.min(c.rest - c.firm).max(all * 0.1).min(c.rest);
                c.lose(got);
                self.cols[down].rest += got;
                more = true;
            }
        }
        if self.open {
            for (end, i) in [0, n - 1].into_iter().enumerate() {
                let steep = self.cols[i].rest;
                let got = self.cols[i].let_go(steep, lim, part) * self.cell;
                off[end][0] += got;
                off[end][1] += got * KICK * scale * (end as f32 * 2.0 - 1.0);
                more |= got > 0.0;
            }
        }
        more
    }

    /// Wears down sharp crests and fills sharp hollows in snow that lies still. Returns whether there is more to do.
    fn round(&mut self, dt: f32, scale: f32) -> bool {
        // From one column to the next a circle bends away by `lim` px.
        let lim = self.cell.powi(2) / (2.0 * ROUND * scale);
        let (part, mut more) = (within(dt, 0.5), false);
        for i in 1..self.len().saturating_sub(1) {
            let bend = self.cols[i].rest - (self.cols[i - 1].rest + self.cols[i + 1].rest) / 2.0;
            let over = bend.abs() - lim;
            if over < 0.05 {
                continue;
            }
            for side in [i - 1, i + 1] {
                let (from, to) = if bend > 0.0 { (i, side) } else { (side, i) };
                let got = (over * part / 2.0).min(self.cols[from].rest);
                self.cols[from].lose(got);
                self.cols[to].rest += got;
            }
            more = true;
        }
        more
    }

    /// Moves the sliding snow: slopes pull it, friction slows it down, and what gets too slow comes to rest.
    fn slide(&mut self, dt: f32, slope: f32, scale: f32, off: &mut [Spill; 2]) {
        let (n, cell) = (self.len() as isize, self.cell);
        let (pull, grip) = (PULL * scale * dt, slope * STOP);
        // Looking a few px to both sides keeps single bumps from steering a slide.
        let w = (5.0 * scale / cell).ceil() as isize;
        let from = take(&mut self.flows);
        // First all speeds, while the depths still belong to one moment.
        for i in from.clone() {
            let c = self.cols[i];
            if c.flow <= 0.0 {
                continue;
            }
            let top = |k: isize| match self.cols.get(k as usize) {
                Some(c) => c.top(),
                None if self.open => 0.0,
                None => self.cols[k.clamp(0, n - 1) as usize].top(),
            };
            let down = ((top(i as isize - w) - top(i as isize + w)) / (2.0 * w as f32 * cell)).clamp(-4.0, 4.0);
            let v = c.push / c.flow + down * pull;
            self.cols[i].push = c.flow * (v.abs() - grip * pull).max(0.0).copysign(v) / (1.0 + v.abs() * dt / (BRAKE * scale));
        }
        for i in from {
            let (flow, push) = (take(&mut self.cols[i].flow), take(&mut self.cols[i].push));
            if flow <= 0.0 {
                continue;
            }
            // It arrives spread over this many columns, more of them when it is fast.
            let v = push / flow;
            let wide = (1.0 + 24.0 * (SPREAD * scale + 0.35 * v.abs()) * scale * dt / (cell * cell)).sqrt();
            // Counted from column `i`: numbers for the whole pile are too coarse and would lose snow.
            let from = 0.5 + v * dt / cell - wide / 2.0;
            let to = from + wide;
            for k in from.floor() as isize..to.ceil() as isize {
                let part = (to.min(k as f32 + 1.0) - from.max(k as f32)) / wide * flow;
                let k = i as isize + k;
                let inside = (0..n).contains(&k);
                if !inside && self.open {
                    let end = &mut off[(k > 0) as usize];
                    *end = [end[0] + part * cell, end[1] + part * cell * v];
                    continue;
                }
                // The edge of the screen is a wall: snow stops there and heaps up.
                let (k, v) = if inside { (k, v) } else { (if k < 0 { -1 - k } else { 2 * n - 1 - k }.clamp(0, n - 1), 0.0) };
                let sum = &mut self.next[k as usize];
                *sum = [sum[0] + part, sum[1] + part * v];
                self.note(k as usize);
            }
        }
        let still = [0.05, 0.6].map(|p| within(dt, p));
        for i in self.flows.clone() {
            let ([flow, push], c) = (take(&mut self.next[i]), &mut self.cols[i]);
            if flow <= 0.0 {
                continue;
            }
            // The slower it gets, the more of it comes to rest. All at once would freeze single columns into needles.
            let slow = (1.0 - (push / flow).abs() / (50.0 * scale)).max(0.0);
            let part = if flow < 0.02 { 1.0 } else { still[0] + (still[1] - still[0]) * slow };
            c.rest += flow * part;
            [c.flow, c.push] = [flow, push].map(|v| v * (1.0 - part));
        }
        // Moving snow behaves a little like water: its surface evens out.
        let even = EVEN * scale * scale * dt / (cell * cell);
        let passes = (even * 4.0).ceil().min(6.0);
        for _ in 0..passes as usize {
            for i in self.flows.start.max(1)..self.flows.end {
                let d = self.cols[i - 1].top() - self.cols[i].top();
                let (up, down) = if d > 0.0 { (i - 1, i) } else { (i, i - 1) };
                let c = &mut self.cols[up];
                let got = (d.abs() * (even / passes).min(0.25)).min(c.flow);
                let [got, speed] = c.take(got);
                if got > 0.0 {
                    self.cols[down].join(got, speed);
                    self.note(down);
                }
            }
        }
    }

    /// Where snow is on the move, nothing may stand steeper than `lim` px from column to column. This is what keeps spikes from growing.
    fn shave(&mut self, lim: f32, scale: f32) {
        let (from, to) = (self.flows.start.max(1), (self.flows.end + 1).min(self.len()));
        for pass in 0..2 {
            for k in from..to {
                let i = if pass == 0 { k } else { from + to - 1 - k };
                let d = self.cols[i - 1].top() - self.cols[i].top();
                if d.abs() <= lim + 0.1 {
                    continue;
                }
                let (up, down) = if d > 0.0 { (i - 1, i) } else { (i, i - 1) };
                let [got, speed] = self.cols[up].take((d.abs() - lim) / 2.0);
                self.cols[down].join(got, if speed == 0.0 { KICK * scale * d.signum() } else { speed });
                self.note(down);
            }
        }
    }

    /// Moving snow that heaps up to a tip rolls off it to both sides, so waves have round tops.
    fn dome(&mut self, dt: f32, scale: f32) {
        const W: usize = 2;
        let lim = (W as f32 * self.cell).powi(2) / (2.0 * DOME * scale);
        let (from, to) = (self.flows.start.max(W), (self.flows.end + W).min(self.len().saturating_sub(W)));
        for pass in 0..(dt * 480.0).ceil().clamp(2.0, 8.0) as usize {
            for k in from..to {
                let i = if pass % 2 == 0 { k } else { from + to - 1 - k };
                let over = self.cols[i].top() - (self.cols[i - W].top() + self.cols[i + W].top()) / 2.0 - lim;
                let c = &mut self.cols[i];
                if over <= 0.0 || c.flow <= 0.0 {
                    continue;
                }
                let got = (over * 0.66).min(c.flow);
                let [got, speed] = c.take(got);
                for side in [i - W, i + W] {
                    self.cols[side].join(got / 2.0, speed);
                    self.note(side);
                }
            }
        }
    }

    /// What happens slowly: snow packs, melts by `melt`, and heaps deeper than the pile may get sink into it.
    pub fn age(&mut self, turn: usize, max: f32, mut melt: impl FnMut() -> f32) {
        for i in (turn % TURNS..self.len()).step_by(TURNS) {
            let over = (self.cols[i].rest - self.cap(i, max)).max(0.0);
            let c = &mut self.cols[i];
            c.lose(over * 0.06 + melt());
            // The top third never packs, so there is always something to shake off.
            c.firm += ((c.rest * 0.65 - c.firm) * TICK * TURNS as f32 / 40.0).max(0.0);
        }
    }

    /// Lets the whole pile vanish within about a second.
    pub fn fade(&mut self) {
        self.cols.iter_mut().for_each(|c| *c = Col { rest: (c.top() * 0.88 - 0.05).max(0.0), was: c.was, ..Default::default() });
    }

    pub fn clear(&mut self) {
        self.cols.fill(Col::default());
        self.flows = 0..0;
    }

    /// Cuts `cut` columns off the left end, or adds that many empty ones if it is negative. Then does the same on the right to get `len`.
    pub fn reshape(&mut self, cut: isize, len: usize) {
        self.cols.drain(..(cut.max(0) as usize).min(self.cols.len()));
        self.cols.splice(0..0, repeat_n(Col::default(), (-cut).max(0) as usize));
        self.cols.resize(len, Col::default());
        self.next.resize(len, [0.0; 2]);
        self.flows = 0..len;
        self.stir = STIR;
        self.live = true;
    }

    /// Adds this pile to the GPU's list: the depth of every column one step ago and now.
    pub fn write(&mut self, out: &mut Vec<[f32; 2]>) {
        self.offset = out.len() as u32;
        self.high = 0.0;
        for c in &mut self.cols {
            let now = c.top();
            self.high = self.high.max(now).max(c.was);
            out.push([c.was, now]);
            c.was = now;
        }
    }

    #[cfg(test)]
    pub fn volume(&self) -> f32 {
        self.cols.iter().map(Col::top).sum::<f32>() * self.cell
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sprites::Rng;

    /// A pile with the given depth all along, `firm` of it packed.
    fn even(width: f32, cell: f32, open: bool, rest: f32, firm: f32) -> Pile {
        let mut p = Pile::new(width, cell, open, 0.0);
        p.cols.fill(Col { rest, firm, ..Default::default() });
        p.live = true;
        p
    }

    /// Runs until the pile has come to rest. Returns all that went over the ends.
    fn settle(p: &mut Pile) -> [Spill; 2] {
        let mut all = [[0.0; 2]; 2];
        for _ in 0..6000 {
            for (sum, got) in all.iter_mut().zip(p.step(TICK, 1.0, 1.0)) {
                *sum = [sum[0] + got[0], sum[1] + got[1]];
            }
        }
        assert!(!p.live && !p.sliding(), "a settled pile must stop costing time");
        all
    }

    #[test]
    fn settling_keeps_all_snow_and_ends_at_the_set_slope() {
        for cell in [1.0, 2.0, 3.0] {
            let mut p = Pile::new(400.0, cell, false, 0.0);
            p.cols[(200.0 / cell) as usize].rest = 600.0 / cell;
            p.live = true;
            settle(&mut p);
            assert!((p.volume() - 600.0).abs() < 1.0, "600 became {}", p.volume());
            assert!(p.cols.windows(2).all(|w| (w[0].rest - w[1].rest).abs() <= cell * 1.03));
        }
    }

    #[test]
    fn flakes_that_land_on_a_bump_roll_off() {
        let mut p = Pile::new(200.0, 1.0, true, 0.0);
        for bump in [4..20, 100..104] {
            p.cols[bump].fill(Col { rest: 6.0, ..Default::default() });
        }
        assert!(p.roll(103.0, 4.0) >= 106.0 && p.roll(100.0, 4.0) <= 98.0);
        assert!(p.roll(50.0, 4.0) == 50.0, "on level ground a flake stays where it lands");
        assert!((0.0..3.0).contains(&p.roll(4.0, 4.0)), "a flake must not roll past the end of the window");
    }

    #[test]
    fn a_calm_pile_gets_round_shoulders_and_then_keeps_still() {
        for cell in [1.0, 2.0, 3.0] {
            let mut p = even(400.0, cell, true, 24.0, 15.0);
            settle(&mut p);
            assert!(p.volume() > 8700.0, "only {} left of 9600", p.volume());
            let slope = |x: f32| (p.at(x + 4.0) - p.at(x - 4.0)) / 8.0;
            assert!(slope(6.0) > 0.7 && slope(30.0) < 0.5 && slope(200.0).abs() < 0.1, "{} {} {}", slope(6.0), slope(30.0), slope(200.0));
        }
    }

    #[test]
    fn packed_snow_holds_steeper_slopes() {
        let wall = |firm: f32| {
            let mut p = Pile::new(300.0, CELL, false, 0.0);
            p.cols[50..].fill(Col { rest: 40.0, firm, ..Default::default() });
            p.live = true;
            (0..30).for_each(|_| _ = p.step(TICK, 1.0, 1.0));
            // How steep it still is after a second
            p.cols.windows(3).map(|w| (w[2].rest - w[0].rest) / 2.0 / CELL).fold(0.0, f32::max)
        };
        assert!(wall(40.0) > wall(0.0) * 1.2 && wall(0.0) < 1.1, "packed {}, loose {}", wall(40.0), wall(0.0));
    }

    #[test]
    fn a_jolt_throws_loose_snow_off_the_far_end_and_loses_none() {
        let mut p = even(400.0, 2.0, true, 12.0, 8.0);
        settle(&mut p);
        let before = p.volume();
        // The window shoots off to the right, so its snow slides off to the left.
        p.jolt(900.0, 1.0, 1.0);
        let [left, right] = settle(&mut p);
        assert!(left[0] > 100.0 && right[0] < left[0] * 0.2, "left {left:?}, right {right:?}");
        assert!(left[1] < 0.0, "it must leave to the left");
        assert!((p.volume() + left[0] + right[0] - before).abs() < before * 0.001);
        assert!(p.cols[100].rest > 7.0, "packed snow must hold on");
        // Glued on, nothing moves at all.
        let mut p = even(400.0, 2.0, true, 1.0, 0.0);
        p.jolt(5000.0, 0.0, 1.0);
        assert!(!p.sliding());
    }

    #[test]
    fn a_plow_heaps_snow_up_ahead() {
        for dt in [TICK, TICK / 4.0] {
            let (mut p, mut thrown) = (even(900.0, 3.0, false, 20.0, 13.0), 0.0);
            for k in 0..(1.0 / dt) as usize {
                let blade = Blade { x: 200.0 + 400.0 * k as f32 * dt, up: 14.0, size: 17.0, vel: [400.0, 0.0] };
                thrown += p.plow(&blade, 1.0, dt);
                p.step(dt, 1.0, 1.0);
            }
            settle(&mut p);
            assert!((p.volume() + thrown - 18_000.0).abs() < 9.0, "18000 became {} and {thrown}", p.volume());
            let depth = |a: usize, b: usize| p.cols[a / 3..b / 3].iter().map(|c| c.rest).sum::<f32>() / (b / 3 - a / 3) as f32;
            assert!(depth(250, 450) < 14.0 && depth(600, 700) > 25.0, "behind {}, ahead {}", depth(250, 450), depth(600, 700));
        }
    }

    /// Columns that slide on their own bunch up into needles, worst of all with 1 px columns.
    #[test]
    fn sliding_snow_stays_smooth() {
        for cell in [1.0, 2.0, 3.0] {
            let mut p = even(400.0, cell, false, 35.0, 22.0);
            let mut rng = Rng::new(5);
            for k in 0..60 {
                // A window's whole load comes down at once.
                for _ in 0..if k < 10 { 10 } else { 0 } {
                    p.pour(rng.range(100.0, 300.0), 60.0, rng.range(-150.0, 150.0));
                }
                p.step(TICK, 1.0, 1.0);
                let needle = |w: &[Col]| (w[2].top() - w[0].top()).min(w[2].top() - w[4].top());
                let worst = p.cols.windows(5).map(needle).fold(0.0, f32::max);
                assert!(worst < if k < 30 { 5.0 + cell } else { 2.0 + cell }, "{cell} px columns: a needle of {worst} px after {k} steps");
            }
        }
    }

    #[test]
    fn heaps_sink_back_to_the_limit() {
        let mut p = even(300.0, 2.0, false, 80.0, 0.0);
        (0..3000).for_each(|k| p.age(k, 40.0, || 0.0));
        assert!(p.cols.iter().all(|c| c.rest <= 41.0 && c.rest > 20.0 && c.firm <= c.rest * 0.66));
    }

    #[test]
    fn odd_calls_are_harmless() {
        let mut p = even(9.0, 3.0, true, 5.0, 2.0);
        for x in [-50.0, -0.1, 0.0, 8.99, 9.1, 500.0] {
            p.pour(x, 10.0, 50.0);
            p.sprinkle(x, 4.0, 10.0);
            p.plow(&Blade { x, up: 0.0, size: 9.0, vel: [3000.0, -9000.0] }, 1.0, TICK);
        }
        p.jolt(1e6, 3.0, 1.0);
        p.step(TICK, 1.0, 1.0);
        for (cut, len) in [(50, 1), (-3, 4), (0, 2), (1, 9)] {
            p.reshape(cut, len);
            p.step(TICK, 1.0, 1.0);
            assert_eq!(p.len(), len);
        }
        assert!(p.volume().is_finite());
        assert_eq!(p.span(-20.0, -10.0), 0..1);
        assert!(p.span(900.0, 950.0).is_empty());
    }
}
