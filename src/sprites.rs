//! Draws the flakes: smooth dots and crystals, or randomly grown clumps of pixels in 8-bit or 24-bit color.

use crate::settings::Settings;

/// Small, fast random numbers. Snow does not need better ones.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// 0 up to, not including, 1
    pub fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn rgb(c: f32) -> [f32; 3] {
    let c = c as u32;
    [c >> 16, c >> 8, c].map(|v| (v & 255) as f32 / 255.0)
}

/// The closest of the 256 colors 8-bit hardware could show: 3 bits of red, 3 of green, 2 of blue.
pub fn snap(c: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| (c[i] * [7.0, 7.0, 3.0][i]).round() / [7.0, 7.0, 3.0][i])
}

/// Side of the square a clump is drawn in, in pixels of the clump. The outer ring stays empty so edges blend smoothly.
pub const GRID: usize = 16;
/// Side of a smooth sprite's texture.
pub const FINE: usize = 64;
/// Smooth sprites: 0 is soft, 1 is round, the rest are crystals.
pub const CRYSTALS: usize = 30;
/// Pixel snow: this many clumps to fall as flakes, and after them the tiny bits that loose snow is made of.
pub const CLUMPS: usize = 224;
pub const BITS: usize = 32;

pub struct Sprite {
    /// Premultiplied RGBA, `GRID` or `FINE` square
    pub px: Vec<[u8; 4]>,
    /// Size in clump pixels
    pub w: usize,
    pub h: usize,
    /// Clump pixels in each column: what a landed clump adds to a pile
    pub cols: Vec<u8>,
    /// How this shape falls and sways compared with an average one
    pub fall: f32,
    pub sway: f32,
}

pub fn make(cfg: &Settings, seed: u64) -> Vec<Sprite> {
    let mut rng = Rng::new(seed);
    if cfg.pixels > 0.5 {
        let (small, big) = (cfg.clump_min.min(cfg.clump_max), cfg.clump_max.max(cfg.clump_min));
        // Bits are about 3 px across, or a single pixel when those are bigger.
        let across = |i: usize| if i < CLUMPS { (small, big) } else { (1.0, (4.0 / cfg.px_size).floor().max(1.0)) };
        // They are mostly white. Shaded like flakes, a cloud of them would look like confetti.
        let light = Settings { shade: cfg.shade * 0.45, ..cfg.clone() };
        return (0..CLUMPS + BITS).map(|i| clump(&mut rng, if i < CLUMPS { cfg } else { &light }, across(i))).collect();
    }
    let soft = |x: f32, y: f32| (1.0 - x * x - y * y).max(0.0).powf(1.4);
    let round = |x: f32, y: f32| (15.0 * (0.93 - x.hypot(y))).clamp(0.0, 1.0);
    let mut all = vec![smooth(soft), smooth(round)];
    all.extend((0..CRYSTALS).map(|_| crystal(&mut rng)));
    all
}

fn smooth(alpha: impl Fn(f32, f32) -> f32) -> Sprite {
    let at = |i: usize| (i as f32 + 0.5) / (FINE as f32 / 2.0) - 1.0;
    let px = (0..FINE * FINE).map(|i| [(alpha(at(i % FINE), at(i / FINE)) * 255.0) as u8; 4]).collect();
    Sprite { px, w: GRID, h: GRID, cols: vec![], fall: 1.0, sway: 1.0 }
}

/// Six identical arms with random side branches.
fn crystal(rng: &mut Rng) -> Sprite {
    let n = 2 + (rng.f() * 3.0) as usize;
    let mut lines = vec![([0.0, 0.0], [0.92, 0.0])];
    for i in 0..n {
        let from = lerp(0.22, 0.82, (i as f32 + rng.f() * 0.6) / n as f32);
        let len = rng.range(0.12, 0.42) * (1.15 - from);
        lines.push(([from, 0.0], [from + len * 0.5, len * 0.866]));
    }
    let core = rng.range(0.06, 0.24);
    let thick = rng.range(0.045, 0.075);
    smooth(move |x, y| {
        // Folding the plane into one half of one arm gives all twelve mirrored halves for free.
        let sixth = std::f32::consts::FRAC_PI_3;
        let a = ((y.atan2(x) + sixth / 2.0).rem_euclid(sixth) - sixth / 2.0).abs();
        let r = x.hypot(y);
        let p = [r * a.cos(), r * a.sin()];
        let near = lines.iter().map(|(a, b)| to_path(p, *a, *b).0).fold(r - core, f32::min);
        ((thick - near) * 28.0).clamp(0.0, 1.0)
    })
}

/// Distance from `p` to the line `a`-`b`, and the direction away from it.
pub fn to_path(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> (f32, [f32; 2]) {
    let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
    let off = [ap[0] - ab[0] * t, ap[1] - ab[1] * t];
    let d = off[0].hypot(off[1]);
    (d, off.map(|v| v / d.max(1.0)))
}

type Cells = [[bool; GRID]; GRID];

/// Grows one solid piece: start with a single pixel and keep adding ones that touch it, then fill any holes.
fn clump(rng: &mut Rng, cfg: &Settings, (small, big): (f32, f32)) -> Sprite {
    let across = rng.range(small, big + 1.0).floor().max(1.0);
    let rough = cfg.rough / 100.0;
    let radius = across / 2.0;
    // Stretch some clumps wide and some tall so shapes differ in more than their outline.
    let stretch = rng.range(1.0 - 0.35 * rough, 1.0 + 0.35 * rough);
    let mid = GRID as f32 / 2.0 - rng.f();
    let size = (across * across * 0.785 * (1.0 - 0.3 * rough * rng.f())).round().max(1.0) as usize;

    let mut on: Cells = [[false; GRID]; GRID];
    on[mid as usize][mid as usize] = true;
    for _ in 1..size {
        let mut best = (f32::MIN, 0, 0);
        for y in 1..GRID - 1 {
            for x in 1..GRID - 1 {
                if !on[y][x] && (on[y - 1][x] || on[y + 1][x] || on[y][x - 1] || on[y][x + 1]) {
                    let far = ((x as f32 - mid) / stretch).hypot((y as f32 - mid) * stretch) / radius;
                    let score = rough * 1.5 * rng.f() - far;
                    if score > best.0 {
                        best = (score, x, y);
                    }
                }
            }
        }
        on[best.2][best.1] = true;
    }
    fill_holes(&mut on);

    let rows = || (0..GRID).filter(|&y| on[y].iter().any(|&c| c));
    let cols = || (0..GRID).filter(|&x| on.iter().any(|r| r[x]));
    let (x0, y0) = (cols().next().unwrap(), rows().next().unwrap());
    let (w, h) = (cols().next_back().unwrap() - x0 + 1, rows().next_back().unwrap() - y0 + 1);

    let (light, dark, shade, eight) = (rgb(cfg.px_light), rgb(cfg.px_dark), cfg.shade / 100.0, cfg.pixels == 1.0);
    let mut px = vec![[0u8; 4]; GRID * GRID];
    let mut counts = vec![0u8; w];
    for y in 0..h {
        for x in 0..w {
            let (gx, gy) = (x + x0, y + y0);
            if !on[gy][gx] {
                continue;
            }
            counts[x] += 1;
            // Light comes from the upper left. In 24-bit every pixel also gets its own random tone, in 8-bit there are only three.
            let side = (x as f32 + 0.5) / w as f32 * 0.35 + (y as f32 + 0.5) / h as f32 * 0.65;
            let edge = (!on[gy + 1][gx]) as u8 as f32 * 0.22 - (!on[gy - 1][gx]) as u8 as f32 * 0.22;
            let grain = if eight { 0.0 } else { rng.range(-0.22, 0.22) };
            let tone = ((side * 0.9 + edge + grain) * shade).clamp(0.0, 1.0);
            let mix = |t: f32| [0, 1, 2].map(|i| lerp(light[i], dark[i], t));
            let c = if eight { snap(mix(if tone < 0.28 { 0.0 } else if tone < 0.52 { 0.5 } else { 1.0 })) } else { mix(tone) }.map(|c| (c * 255.0).round() as u8);
            px[(y + 1) * GRID + x + 1] = [c[0], c[1], c[2], 255];
        }
    }

    // Wide, ragged clumps catch the air: slow and swaying. Small dense ones drop quickly and straight.
    let filled: usize = counts.iter().map(|&c| c as usize).sum();
    let ragged = 1.0 - filled as f32 / (w * h) as f32;
    let wide = (w as f32 - 1.0) / (cfg.clump_max.max(cfg.clump_min) - 1.0).max(1.0);
    let fluff = (wide * 0.7 + ragged * 1.2).clamp(0.0, 1.0);
    Sprite { px, w, h, cols: counts, fall: lerp(1.5, 0.65, fluff), sway: lerp(0.25, 1.75, fluff) }
}

fn fill_holes(on: &mut Cells) {
    let mut outside: Cells = [[false; GRID]; GRID];
    let mut todo = vec![(0usize, 0usize)];
    while let Some((x, y)) = todo.pop() {
        if x < GRID && y < GRID && !on[y][x] && !outside[y][x] {
            outside[y][x] = true;
            todo.extend([(x + 1, y), (x, y + 1), (x.wrapping_sub(1), y), (x, y.wrapping_sub(1))]);
        }
    }
    *on = outside.map(|row| row.map(|o| !o));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(s: &Sprite) -> Vec<(usize, usize)> {
        (0..GRID * GRID).filter(|&i| s.px[i][3] > 0).map(|i| (i % GRID, i / GRID)).collect()
    }

    /// The user asked for clumps that are "a whole": one connected piece, no gaps inside.
    #[test]
    fn every_clump_is_one_solid_piece() {
        for (seed, rough, max) in [(1, 0.0, 14.0), (2, 55.0, 6.0), (3, 100.0, 14.0), (4, 100.0, 3.0), (5, 100.0, 1.0)] {
            let cfg = Settings { pixels: 1.0, rough, clump_min: 1.0, clump_max: max, ..Default::default() };
            for s in make(&cfg, seed) {
                let all = cells(&s);
                let (mut seen, mut todo) = (vec![all[0]], vec![all[0]]);
                while let Some((x, y)) = todo.pop() {
                    for n in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                        if all.contains(&n) && !seen.contains(&n) {
                            seen.push(n);
                            todo.push(n);
                        }
                    }
                }
                assert_eq!(seen.len(), all.len(), "clump is in pieces");

                let mut on: Cells = [[false; GRID]; GRID];
                all.iter().for_each(|&(x, y)| on[y][x] = true);
                let before = on;
                fill_holes(&mut on);
                assert!(on == before, "clump has a hole");
                assert_eq!(s.cols.iter().map(|&c| c as usize).sum::<usize>(), all.len());
                assert!(all.iter().all(|&(x, y)| x >= 1 && y >= 1 && x <= s.w && y <= s.h && x < GRID - 1 && y < GRID - 1));
            }
        }
    }

    #[test]
    fn eight_bit_clumps_have_three_colors_from_the_palette() {
        let mut colors: Vec<_> = make(&Settings { pixels: 1.0, ..Default::default() }, 5).into_iter().flat_map(|s| s.px).collect();
        colors.sort();
        colors.dedup();
        assert_eq!(colors, [[0; 4], [0x92, 0xB6, 0xFF, 255], [0xB6, 0xDB, 0xFF, 255], [255; 4]]);
    }

    #[test]
    fn clumps_are_random_and_shape_changes_how_they_fall() {
        let all = make(&Settings { pixels: 1.0, ..Default::default() }, 9);
        let mut shapes: Vec<_> = all.iter().map(cells).collect();
        shapes.sort();
        shapes.dedup();
        assert!(shapes.len() > 150, "only {} different shapes in {}", shapes.len(), all.len());
        let pick = |w| all.iter().find(|s| s.w == w).unwrap();
        assert!(pick(2).fall > pick(6).fall && pick(2).sway < pick(6).sway);
    }
}
