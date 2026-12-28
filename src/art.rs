//! What the menu is made of: letters, metal, gems, and the book it all lies on. Every pixel is drawn here, none is smoothed;
//! `resize` only blends where a px of the screen falls on two of them.

use crate::sprites::{Rng, lerp};
use std::array::from_fn;
#[cfg(windows)]
use windows::{Win32::Graphics::Gdi::*, core::w};

#[cfg(target_os = "macos")]
#[path = "mac/letters.rs"]
mod letters;

/// The smallest size of the menu, in menu pixels
pub const W: i32 = 900;
pub const H: i32 = 600;

/// The parchment page of a menu of `w` x `h`: left, top, width, height
pub fn page_box(w: i32, h: i32) -> [i32; 4] {
    [208, 62, w - 232, h - 126]
}

pub const INK: u32 = 0x2C2038;
pub const SEPIA: u32 = 0x7B6147;
/// Red ink marks what the keyboard has selected.
pub const RUBRIC: u32 = 0xA22B2B;
/// From the brightest to the darkest
pub const GOLD: [u32; 5] = [0xFFF4CC, 0xF4D184, 0xCF9C45, 0x875A26, 0x3E2614];
pub const ICE: [u32; 5] = [0xFFFFFF, 0xC4F0FF, 0x66C6F2, 0x2B78C4, 0x15376F];
pub const STONE: [u32; 5] = [0xF0E8D6, 0xC9BCA2, 0x9C8D74, 0x6E604C, 0x3C332B];
pub const RUBY: [u32; 5] = [0xFFE0D0, 0xF08A78, 0xC43C3C, 0x852030, 0x3A0F1E];
pub const NIGHT: [u32; 5] = [0x343B78, 0x282E61, 0x1E234C, 0x161A3A, 0x0E1128];
pub const PAPER: [u32; 5] = [0xF3E8CF, 0xEADCBC, 0xDCC99F, 0xC4AA78, 0x9A7C4E];

/// Letters of a font that comes with the system, in plain on-off pixels.
pub struct Font(Vec<Glyph>);

/// The characters a font has pictures for, in the order of its glyphs: ASCII, Latin-1 (accents) and Cyrillic.
const RANGES: [(u32, u32); 3] = [(0x20, 0x7E), (0xA0, 0xFF), (0x400, 0x45F)];
pub const GLYPHS: usize = 95 + 96 + 96;

/// Where a character's picture is among `GLYPHS`, or nothing when the menu cannot draw it.
pub fn slot(c: char) -> Option<usize> {
    let c = c as u32;
    let mut base = 0;
    for (lo, hi) in RANGES {
        if (lo..=hi).contains(&c) {
            return Some(base + (c - lo) as usize);
        }
        base += (hi - lo + 1) as usize;
    }
    None
}

/// Every character in the order of `slot`.
pub fn letters() -> impl Iterator<Item = char> {
    RANGES.iter().flat_map(|&(lo, hi)| (lo..=hi).filter_map(char::from_u32))
}

struct Glyph {
    /// Where its picture starts, seen from the start of the letter and the line it stands on
    at: [i32; 2],
    /// One number per row; the highest bit is the leftmost pixel
    rows: Vec<u64>,
    next: i32,
}

impl Font {
    #[cfg(windows)]
    pub fn new(size: i32, bold: bool, italic: bool) -> Font {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let name = w!("Palatino Linotype");
            let quality = NONANTIALIASED_QUALITY.0 as u32;
            let font = CreateFontW(-size, 0, 0, 0, if bold { 700 } else { 400 }, italic as u32, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_TT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, quality, 0, name);
            let old = SelectObject(dc, font);
            let one = FIXED { value: 1, fract: 0 };
            let plain = MAT2 { eM11: one, eM22: one, ..Default::default() };
            let glyphs = letters().map(|c| {
                let (mut m, mut bits, mut next) = (GLYPHMETRICS::default(), [0u8; 1024], 0);
                _ = GetCharWidth32W(dc, c as u32, c as u32, &mut next);
                let got = GetGlyphOutlineW(dc, c as u32, GGO_BITMAP, &mut m, bits.len() as u32, Some(bits.as_mut_ptr().cast()), &plain) as usize;
                // A space has a width, but no picture.
                let rows = if got > bits.len() { &[][..] } else { &bits[..got] };
                // Rows are padded to whole groups of four bytes.
                let wide = (m.gmBlackBoxX as usize).div_ceil(32) * 4;
                let row = |r: &[u8]| (0..8).fold(0, |sum, i| sum << 8 | *r.get(i).unwrap_or(&0) as u64);
                Glyph { at: [m.gmptGlyphOrigin.x, -m.gmptGlyphOrigin.y], rows: rows.chunks_exact(wide.max(1)).map(row).collect(), next }
            });
            let all = Font(glyphs.collect());
            SelectObject(dc, old);
            _ = DeleteObject(font);
            _ = DeleteDC(dc);
            all
        }
    }

    fn glyph(&self, c: char) -> &Glyph {
        slot(c).and_then(|i| self.0.get(i)).unwrap_or(&self.0[slot('?').unwrap_or(0)])
    }

    pub fn wide(&self, s: &str) -> i32 {
        s.chars().map(|c| self.glyph(c).next).sum()
    }
}

/// A figure in on-off pixels. `Canvas::metal` turns it into something solid.
pub struct Shape {
    w: i32,
    h: i32,
    on: Vec<bool>,
}

impl Shape {
    pub fn new(w: i32, h: i32) -> Shape {
        Shape { w, h, on: vec![false; (w * h) as usize] }
    }

    pub fn art(rows: &[&str]) -> Shape {
        let w = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let on = rows.iter().flat_map(|r| (0..w).map(|x| r.as_bytes().get(x) == Some(&b'#'))).collect();
        Shape { w: w as i32, h: rows.len() as i32, on }
    }

    fn has(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h && self.on[(y * self.w + x) as usize]
    }

    fn put(&mut self, x: i32, y: i32, on: bool) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.on[(y * self.w + x) as usize] = on;
        }
    }

    /// Everything closer than `r` to a point.
    fn disc(&mut self, [cx, cy]: [f32; 2], r: f32, on: bool) {
        for y in (cy - r).floor() as i32..=(cy + r).ceil() as i32 {
            for x in (cx - r).floor() as i32..=(cx + r).ceil() as i32 {
                if (x as f32 - cx).hypot(y as f32 - cy) <= r {
                    self.put(x, y, on);
                }
            }
        }
    }

    /// A stroke that swings through all points. Each has a place and a thickness.
    fn curve(&mut self, points: &[[f32; 3]]) {
        for i in 0..points.len() - 1 {
            let at = |k: isize| points[(i as isize + k).clamp(0, points.len() as isize - 1) as usize];
            let [a, b, c, d] = [at(-1), at(0), at(1), at(2)];
            for n in 0..=60 {
                let t = n as f32 / 60.0;
                let [x, y, r] = from_fn(|k| {
                    let (a, b, c, d) = (a[k], b[k], c[k], d[k]);
                    0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t)
                });
                self.disc([x, y], r / 2.0, true);
            }
        }
    }

    /// A snow crystal, `r` from the middle to its tips.
    fn crystal(&mut self, [cx, cy]: [f32; 2], r: f32, thick: f32) {
        for arm in 0..6 {
            let (sin, cos) = (arm as f32 * std::f32::consts::TAU / 6.0).sin_cos();
            let at = |along: f32, off: f32| [cx + (along * sin + off * cos) * r, cy + (along * cos - off * sin) * r, thick];
            self.curve(&[at(0.0, 0.0), at(1.0, 0.0)]);
            for (from, long) in [(0.34, 0.2), (0.62, 0.22), (0.82, 0.12)] {
                for side in [-1.0, 1.0] {
                    self.curve(&[at(from, 0.0), at(from + long * 0.6, long * side)]);
                }
            }
        }
    }
}

/// From 0 to 1, in the pattern that makes two colors look like one in between.
fn weave(x: i32, y: i32) -> f32 {
    let (mut v, mut x, mut y) = (0, x, y);
    for _ in 0..3 {
        v = v << 2 | (((x & 1) << 1) ^ ((y & 1) * 3));
        (x, y) = (x >> 1, y >> 1);
    }
    (v as f32 + 0.5) / 64.0
}

/// The color `t` of the way through a row of them, woven from its two neighbors.
fn blend(colors: &[u32], t: f32, x: i32, y: i32) -> u32 {
    colors[((t.clamp(0.0, 1.0) * (colors.len() - 1) as f32 + weave(x, y)) as usize).min(colors.len() - 1)]
}

/// The picture the menu is drawn into: `W` x `H` pixels of 0x00RRGGBB.
/// For each of `to` px in a row: the first of the `from` px it covers, and the shares of that one and the next
/// two in 256ths. Good for any `to` of more than half of `from`.
fn shares(from: usize, to: usize) -> Vec<(usize, [u32; 3])> {
    (0..to)
        .map(|x| {
            // Counted in `to`ths of a px of the picture, this px reaches from a to b.
            let (a, b) = (x * from, (x + 1) * from);
            let first = a / to;
            let before = |i: usize| ((i * to).clamp(a, b) - a) * 256 / from;
            (first, [0, 1, 2].map(|k| (before(first + k + 1) - before(first + k)) as u32))
        })
        .collect()
}

/// A picture of `from` px at another size, `w` by `h` px. Each px is the average of the part of the picture that it stands for,
/// so the menu's own pixels stay sharp and all alike at any size.
pub fn resize(picture: &[u32], from: (usize, usize), w: usize, h: usize, out: &mut Vec<u32>) {
    let (across, down) = (shares(from.0, w), shares(from.1, h));
    out.clear();
    out.reserve(w * h);
    for &(top, high) in &down {
        for &(left, wide) in &across {
            let at = top * from.0 + left;
            // Most px lie inside one px of the picture.
            if wide[0] == 256 && high[0] == 256 {
                out.push(picture[at]);
                continue;
            }
            let mut sum = [32768u32; 3];
            for (y, &b) in high.iter().enumerate().filter(|s| *s.1 > 0) {
                for (x, &a) in wide.iter().enumerate().filter(|s| *s.1 > 0) {
                    let color = picture[at + y * from.0 + x];
                    for (c, sum) in sum.iter_mut().enumerate() {
                        *sum += (color >> (8 * c) & 0xFF) * a * b;
                    }
                }
            }
            out.push(sum[0] >> 16 | sum[1] >> 16 << 8 | sum[2] >> 16 << 16);
        }
    }
}

#[derive(Clone)]
pub struct Canvas {
    pub pixels: Vec<u32>,
    pub w: i32,
    pub h: i32,
}

impl Canvas {
    pub fn set(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.pixels[(y * self.w + x) as usize] = c;
        }
    }

    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for y in y.max(0)..(y + h).min(self.h) {
            self.pixels[(y * self.w + x.max(0)) as usize..(y * self.w + (x + w).min(self.w).max(x.max(0))) as usize].fill(c);
        }
    }

    pub fn frame(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        self.fill(x, y, w, 1, c);
        self.fill(x, y + h - 1, w, 1, c);
        self.fill(x, y, 1, h, c);
        self.fill(x + w - 1, y, 1, h, c);
    }

    /// Writes on the line `y`, starting at `x`. Returns where it ends.
    pub fn text(&mut self, font: &Font, x: i32, y: i32, s: &str, c: u32) -> i32 {
        self.write(font, x, y, s, |_| c)
    }

    fn write(&mut self, font: &Font, mut x: i32, y: i32, s: &str, color: impl Fn(i32) -> u32) -> i32 {
        for g in s.chars().map(|c| font.glyph(c)) {
            for (i, row) in g.rows.iter().enumerate() {
                let (mut row, y) = (*row, y + g.at[1] + i as i32);
                while row != 0 {
                    let bit = row.leading_zeros();
                    self.set(x + g.at[0] + bit as i32, y, color(y));
                    row &= !(1 << 63 >> bit);
                }
            }
            x += g.next;
        }
        x
    }

    pub fn centered(&mut self, font: &Font, mid: i32, y: i32, s: &str, c: u32) {
        self.text(font, mid - font.wide(s) / 2, y, s, c);
    }

    /// Golden letters with a dark edge, `high` px tall, starting at `x`.
    pub fn gilt(&mut self, font: &Font, x: i32, y: i32, s: &str, high: i32) {
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (1, 1), (1, 2), (0, 2)] {
            self.write(font, x + dx, y + dy, s, |_| NIGHT[4]);
        }
        // Bright above, dark in the middle, bright again below: that is how polished metal looks.
        self.write(font, x, y, s, |at| {
            let t = (at - y + high) as f32 / high as f32;
            GOLD[if t < 0.25 { 0 } else if t < 0.62 { 1 } else if t < 0.8 { 2 } else { 1 }]
        });
    }

    /// Draws a shape as if cast in metal, lit from the top left. `flip` mirrors it.
    pub fn metal(&mut self, s: &Shape, x: i32, y: i32, flip: [bool; 2], tones: &[u32; 5]) {
        let on = |i: i32, k: i32| s.has(if flip[0] { s.w - 1 - i } else { i }, if flip[1] { s.h - 1 - k } else { k });
        for k in -1..=s.h {
            for i in -1..=s.w {
                if !on(i, k) {
                    if on(i - 1, k) || on(i, k - 1) || on(i + 1, k) || on(i, k + 1) {
                        self.set(x + i, y + k, tones[4]);
                    }
                    continue;
                }
                let (lit, shut) = (!on(i - 1, k) || !on(i, k - 1), !on(i + 1, k) || !on(i, k + 1));
                self.set(x + i, y + k, tones[match (lit, shut) { (true, false) => 0, (true, true) => 1, (false, true) => 3, _ => 2 }]);
            }
        }
    }

    /// Draws a shape in one color.
    fn flat(&mut self, s: &Shape, x: i32, y: i32, c: u32) {
        for i in (0..s.on.len()).filter(|i| s.on[*i]) {
            self.set(x + i as i32 % s.w, y + i as i32 / s.w, c);
        }
    }

    /// A cut stone, `w` x `h` px, with its middle at `x`, `y`.
    pub fn gem(&mut self, x: i32, y: i32, w: i32, h: i32, tones: &[u32; 5]) {
        let (a, b) = (w as f32 / 2.0, h as f32 / 2.0);
        for dy in -h / 2 - 1..=h / 2 + 1 {
            for dx in -w / 2 - 1..=w / 2 + 1 {
                // Long stones have straight sides.
                let slack = (b / a - 1.0).max(0.0) * a;
                let far = |dx: i32, dy: i32| (dx as f32).abs() / a + ((dy as f32).abs() - slack * 0.8).max(0.0) / (b - slack * 0.8);
                let d = far(dx, dy);
                if d > 1.0 {
                    if [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(i, k)| far(dx + i, dy + k) <= 1.0) {
                        self.set(x + dx, y + dy, tones[4]);
                    }
                    continue;
                }
                // Four facets around a flat top
                let (left, up) = (dx < 0, dy < 0);
                let tone = if d < 0.5 { if dx + dy < 0 { 1 } else { 2 } } else { match (left, up) { (true, true) => 0, (false, true) => 1, (true, false) => 2, _ => 3 } };
                self.set(x + dx, y + dy, tones[tone]);
            }
        }
        self.set(x - w / 6 - 1, y - h / 5, tones[0]);
    }

    /// A raised golden edge around a box, with its corners cut off.
    pub fn edge(&mut self, x: i32, y: i32, w: i32, h: i32, tones: &[u32; 5]) {
        self.frame(x - 1, y - 1, w + 2, h + 2, tones[4]);
        self.frame(x, y, w, h, tones[2]);
        self.fill(x, y, w, 1, tones[1]);
        self.fill(x, y, 1, h, tones[1]);
        self.fill(x, y + h - 1, w, 1, tones[3]);
        self.fill(x + w - 1, y, 1, h, tones[3]);
        self.frame(x + 1, y + 1, w - 2, h - 2, tones[4]);
        for (cx, cy) in [(x, y), (x + w - 1, y), (x, y + h - 1), (x + w - 1, y + h - 1)] {
            self.set(cx, cy, tones[0]);
        }
    }

    /// Moves the colors in a box towards `c`: by nothing at `k` = 0, all the way at 1. Both ends fade out over `soft` px.
    pub fn tint(&mut self, [x, y, w, h]: [i32; 4], c: u32, k: f32, soft: i32) {
        for py in y.max(0)..(y + h).min(self.h) {
            for px in x.max(0)..(x + w).min(self.w) {
                let near = ((px - x + 1).min(x + w - px) as f32 / (soft + 1) as f32).min(1.0);
                if weave(px, py) < near {
                    let old = &mut self.pixels[(py * self.w + px) as usize];
                    *old = [16, 8, 0].iter().fold(0, |sum, s| {
                        let (a, b) = ((*old >> s & 255) as f32, (c >> s & 255) as f32);
                        sum | ((a + (b - a) * k) as u32) << s
                    });
                }
            }
        }
    }

    /// Fills a box with a color that runs from top to bottom through all of `colors`.
    pub fn fade(&mut self, x: i32, y: i32, w: i32, h: i32, colors: &[u32]) {
        for k in 0..h {
            for i in 0..w {
                self.set(x + i, y + k, blend(colors, k as f32 / (h - 1).max(1) as f32, x + i, y + k));
            }
        }
    }

    /// A crystal in the paper, as faint as a watermark.
    pub fn watermark(&mut self, x: i32, y: i32, r: i32) {
        let mut s = Shape::new(2 * r + 8, 2 * r + 8);
        s.crystal([r as f32 + 4.0; 2], r as f32, r as f32 * 0.032);
        for i in (0..s.on.len()).filter(|i| s.on[*i]) {
            let (px, py) = (x - r - 4 + i as i32 % s.w, y - r - 4 + i as i32 / s.w);
            self.set(px, py, blend(&[PAPER[1], PAPER[2]], 0.5, px, py));
        }
    }

    /// A golden ring with four small stones on it.
    pub fn halo(&mut self, x: i32, y: i32) {
        for dy in -18..=18i32 {
            for dx in -18..=18i32 {
                let far = (dx as f32).hypot(dy as f32);
                if (15.5..16.5).contains(&far) {
                    self.set(x + dx, y + dy, GOLD[if dx + dy < 0 { 2 } else { 3 }]);
                }
            }
        }
        for (dx, dy) in [(16, 0), (-16, 0), (0, 16), (0, -16)] {
            self.gem(x + dx, y + dy, 5, 5, &GOLD);
        }
    }

    /// Draws a chapter's picture around its middle.
    pub fn icon(&mut self, s: &Shape, x: i32, y: i32, tones: Option<&[u32; 5]>) {
        let (x, y) = (x - s.w / 2, y - s.h / 2);
        match tones {
            Some(tones) => self.metal(s, x, y, [false; 2], tones),
            None => self.flat(s, x, y, INK),
        }
    }

    /// A line with a small stone in the middle that thins out to both sides.
    pub fn rule(&mut self, x: i32, y: i32, w: i32, c: u32) {
        let mid = x + w / 2;
        for i in 0..w / 2 - 10 {
            let t = i as f32 / (w / 2 - 10) as f32;
            for side in [-1, 1] {
                let at = mid + side * (10 + i);
                if weave(at, y) > (t * 1.6 - 0.6).max(0.0) {
                    self.set(at, y, c);
                }
                if t < 0.3 {
                    self.set(at, y + 1, if i % 2 == 0 { c } else { PAPER[2] });
                }
            }
        }
        for side in [-1, 1] {
            self.gem(mid + side * 8, y, 3, 3, &[c, c, c, c, PAPER[1]]);
        }
        self.gem(mid, y, 7, 7, &ICE);
    }
}

/// A triangle that points to the right.
pub fn arrow(high: i32) -> Shape {
    let mut s = Shape::new(high / 2 + 1, high);
    (0..high).for_each(|y| (0..=y.min(high - 1 - y)).for_each(|x| s.put(x, y, true)));
    s
}

/// Everything that never changes: the cover, its fittings and the empty page.
/// Stars and specks are strewn over a field this big, of which a menu shows its own part: they stay where they are while it grows.
const FIELD: [f32; 2] = [5120.0, 2880.0];

pub fn book(title: &Font, w: i32, h: i32) -> Canvas {
    let mut c = Canvas { pixels: vec![0; (w * h) as usize], w, h };
    let mut rng = Rng::new(11);
    c.fade(0, 0, w, h, &NIGHT);
    // A clear winter night on the cover
    let written = [[w / 2 - 330, 8, 660, 48], [40, 70, 160, 460], [w / 2 - 180, h - 52, 540, 36]];
    for _ in 0..11_500 {
        let (x, y, bright) = (rng.f() * FIELD[0], rng.f() * FIELD[1], rng.f());
        let (x, y) = (x as i32, y as i32);
        // None where something is written: there they look like specks of dust.
        if x >= w || y >= h || written.iter().any(|[l, t, w, h]| x >= *l && x < l + w && y >= *t && y < t + h) {
            continue;
        }
        c.set(x, y, if bright > 0.7 { 0x9FB4EA } else { 0x4C5796 });
        if bright > 0.93 {
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                c.set(x + dx, y + dy, 0x5E6BB0);
            }
            c.set(x, y, 0xFFFFFF);
        }
    }

    page(&mut c, &mut rng);

    // The golden rim, a hairline inside it, and fittings on the corners
    c.fill(0, 0, w, 4, NIGHT[4]);
    c.fill(0, h - 4, w, 4, NIGHT[4]);
    c.fill(0, 0, 4, h, NIGHT[4]);
    c.fill(w - 4, 0, 4, h, NIGHT[4]);
    c.edge(4, 4, w - 8, h - 8, &GOLD);
    c.edge(5, 5, w - 10, h - 10, &GOLD);
    c.frame(10, 10, w - 20, h - 20, GOLD[3]);
    let corner = corner();
    for (x, y, flip) in [(2, 2, [false, false]), (w - 2 - corner.w, 2, [true, false]), (2, h - 2 - corner.h, [false, true]), (w - 2 - corner.w, h - 2 - corner.h, [true, true])] {
        c.metal(&corner, x, y, flip, &GOLD);
        let (gx, gy) = (if flip[0] { w - 16 } else { 15 }, if flip[1] { h - 16 } else { 15 });
        c.gem(gx, gy, 11, 11, &ICE);
    }

    let half = title.wide("Tiles Snow") / 2;
    c.gilt(title, w / 2 - half, 43, "Tiles Snow", 22);
    let swirl = flourish();
    c.metal(&swirl, w / 2 + half + 12, 16, [false, false], &GOLD);
    c.metal(&swirl, w / 2 - half - 12 - swirl.w, 16, [true, false], &GOLD);
    c
}

fn page(c: &mut Canvas, rng: &mut Rng) {
    let [x, y, w, h] = page_box(c.w, c.h);
    // Its shadow on the cover, and the edges of the pages below it
    c.fill(x + 4, y + 5, w + 3, h + 3, NIGHT[4]);
    for (n, tone) in [(4, PAPER[4]), (3, PAPER[3]), (2, PAPER[4]), (1, PAPER[2])] {
        c.fill(x + n, y + n, w, h, tone);
    }
    // The waves are worked out once for each column, row and slant, not for each px: a resized window needs a new page at once.
    let across: Vec<(f32, (f32, f32))> = (0..w).map(|i| (4.0 * (i as f32 * 0.021 + 1.0).sin(), (i as f32 * 0.013).sin_cos())).collect();
    let slant: Vec<f32> = (0..w + h).map(|n| 3.0 * (n as f32 * 0.05).sin()).collect();
    for k in 0..h {
        let down = 4.0 * (k as f32 * 0.027).sin();
        let (shift, turn) = (2.0 * (k as f32 * 0.009).sin()).sin_cos();
        for i in 0..w {
            // Old paper is darker towards its edges, and not evenly.
            let (wave, (sin, cos)) = across[i as usize];
            let near = (i.min(w - 1 - i)).min(k.min(h - 1 - k)) as f32 + wave + down + slant[(i + k) as usize];
            let t = if near < 30.0 { (1.0 - near / 30.0).min(1.0).powf(1.6) * 0.72 } else { 0.0 };
            let cloud = 0.10 + 0.08 * (sin * turn + cos * shift);
            c.set(x + i, y + k, blend(&PAPER, t.max(cloud), x + i, y + k));
        }
    }
    for _ in 0..6000 {
        let (i, k, long) = ((rng.f() * FIELD[0]) as i32, (rng.f() * FIELD[1]) as i32, (rng.f() * 4.0) as i32 + 1);
        if i < w - 4 && k < h {
            c.fill(x + i, y + k, long, 1, PAPER[2]);
        }
    }
    // A thin rule all round, with cut corners
    let (l, t, r, b) = (x + 8, y + 8, x + w - 9, y + h - 9);
    c.fill(l + 7, t, r - l - 13, 1, PAPER[4]);
    c.fill(l + 7, b, r - l - 13, 1, PAPER[4]);
    c.fill(l, t + 7, 1, b - t - 13, PAPER[4]);
    c.fill(r, t + 7, 1, b - t - 13, PAPER[4]);
    for (cx, cy) in [(l + 3, t + 3), (r - 3, t + 3), (l + 3, b - 3), (r - 3, b - 3)] {
        c.gem(cx, cy, 5, 5, &[GOLD[1], GOLD[2], GOLD[2], GOLD[3], PAPER[4]]);
    }
}

/// A stem that leaves a level branch, swings over to a circle and rolls up inside it. It enters at the top and turns clockwise, or, with
/// a negative radius, at the bottom and turns the other way. A stroke for `Shape::curve`.
fn vine(from: [f32; 2], [cx, cy]: [f32; 2], r: f32, thick: f32) -> Vec<[f32; 3]> {
    let swing = (0..4).map(|n| {
        let t = n as f32 / 4.0;
        [lerp(from[0], cx, t), lerp(from[1], cy - r, t * t * (3.0 - 2.0 * t)), thick * (0.6 + 0.4 * t)]
    });
    let roll = (0..=16).map(|n| {
        let t = n as f32 / 16.0;
        let ((sin, cos), r) = (((t * 1.45 - 0.25) * std::f32::consts::TAU).sin_cos(), r * (1.0 - 0.78 * t));
        [cx + r.abs() * cos, cy + r * sin, thick * (1.0 - 0.4 * t)]
    });
    swing.chain(roll).collect()
}

/// The fitting on the top left corner of the cover.
fn corner() -> Shape {
    let mut s = Shape::new(64, 64);
    for y in 0..28 {
        for x in 0..28 {
            // A plate with a round bite taken out of its inner corner
            s.put(x, y, (x as f32 - 29.0).hypot(y as f32 - 29.0) > 14.0);
        }
    }
    s.disc([13.0, 13.0], 8.2, false);
    let mut scroll = vine([22.0, 9.0], [48.0, 13.0], 8.0, 4.4);
    let mut leaf = vec![[29.0, 11.0, 1.0], [33.0, 14.5, 4.0], [34.0, 21.0, 0.8]];
    for _ in 0..2 {
        s.curve(&scroll);
        s.curve(&leaf);
        // The same once more, down the other side
        scroll.iter_mut().chain(&mut leaf).for_each(|p| p.swap(0, 1));
    }
    s
}

/// The ornament to the right of the title.
fn flourish() -> Shape {
    let mut s = Shape::new(200, 36);
    s.curve(&[[4.0, 18.0, 1.4], [30.0, 17.0, 2.0], [64.0, 19.0, 3.0], [104.0, 17.0, 2.8], [144.0, 19.0, 2.0], [192.0, 18.0, 1.2]]);
    for (from, to, r, thick) in [([26.0, 17.0], [74.0, 9.5], 7.0, 2.8), ([60.0, 19.0], [112.0, 26.5], -7.0, 2.8), ([98.0, 17.0], [144.0, 9.0], 5.2, 2.2)] {
        s.curve(&vine(from, to, r, thick));
    }
    for x in [4.0, 195.0] {
        s.disc([x, 18.0], 2.3, true);
    }
    s
}

/// One small picture for each chapter.
pub fn icons() -> [Shape; 9] {
    [
        Shape::art(&[
            "  ####     ####  ",
            " #    ## ##    # ",
            " #      #      # ",
            " # ###  #  ### # ",
            " #      #      # ",
            " # ###  #  ### # ",
            " #      #      # ",
            " # ###  #  ### # ",
            " #      #      # ",
            " # ###  #  ### # ",
            " #      #      # ",
            " #####  #  ##### ",
            "      ## ##      ",
            " ######   ###### ",
        ]),
        Shape::art(&[
            "        #        ",
            "      # # #      ",
            "       ###       ",
            "  #     #     #  ",
            "   #    #    #   ",
            " ####   #   #### ",
            "    ##  #  ##    ",
            "      # # #      ",
            "       ###       ",
            "      # # #      ",
            "    ##  #  ##    ",
            " ####   #   #### ",
            "   #    #    #   ",
            "  #     #     #  ",
            "       ###       ",
            "      # # #      ",
            "        #        ",
        ]),
        Shape::art(&[
            "        #        ",
            "   #    #    #   ",
            "    #       #    ",
            "      #####      ",
            "   ###     ###   ",
            "  #   #####   #  ",
            " #   ##  ###   # ",
            "#    #   ###    #",
            " #   #######   # ",
            "  #   #####   #  ",
            "   ###     ###   ",
            "      #####      ",
        ]),
        Shape::art(&[
            "      ####       ",
            "      ####       ",
            "      ####       ",
            "      ####   ##  ",
            "             ##  ",
            " #### #### ####  ",
            " #### #### ####  ",
            " #### #### ####  ",
            " #### #### ####  ",
            "                 ",
            "  ##  ####       ",
            "  ##  ####       ",
            "      ####       ",
            "      ####       ",
        ]),
        Shape::art(&[
            "         ###     ",
            "        #   #    ",
            "            #    ",
            "            #    ",
            " ###########  ## ",
            "             #  #",
            "                #",
            " ############### ",
            "                 ",
            " ##########      ",
            "           #     ",
            "           #     ",
            "       #   #     ",
            "        ###      ",
        ]),
        Shape::art(&[
            "       ####      ",
            "    ##########   ",
            "  #############  ",
            " ############### ",
            " ############### ",
            "                 ",
            " ############### ",
            " #             # ",
            " #             # ",
            " #             # ",
            " #             # ",
            " #             # ",
            " ############### ",
        ]),
        Shape::art(&[
            "  #          #   ",
            "  ##         #   ",
            "  ###      #####  ",
            "  ####       #   ",
            "  #####      #   ",
            "  ######         ",
            "  #######        ",
            "  ########       ",
            "  #########      ",
            "  ######         ",
            "  ## ###         ",
            "  #   ###        ",
            "      ###        ",
            "       ###       ",
            "       ##        ",
        ]),
        Shape::art(&[
            "       ###       ",
            "     ## # ##     ",
            "    #   #   #    ",
            "   #    #    #   ",
            "  #     #     #  ",
            "  #     #     #  ",
            "  #     #     #  ",
            "  #############  ",
            "  #     #     #  ",
            "  #     #     #  ",
            "  #     #     #  ",
            "  #     #     #  ",
            "  #############  ",
            " ############### ",
        ]),
        Shape::art(&[
            "   #####         ",
            "  ##   ##        ",
            " ##     ##       ",
            " ##     #########",
            " ##     #########",
            " ##     ##  ## ##",
            "  ##   ##   ## ##",
            "   #####       ##",
        ]),
    ]
}

/// Saves a picture for a person to look at.
#[cfg(test)]
pub fn save(name: &str, width: usize, bgra: &[u8]) {
    let folder = std::env::var("SNOW_PICTURES").expect("set SNOW_PICTURES to a folder");
    let (size, width, height) = (bgra.len() as i32, width as i32, (bgra.len() / 4 / width) as i32);
    let mut file = b"BM".to_vec();
    // A negative height means the first row is the top one.
    for n in [54 + size, 0, 54, 40, width, -height, 32 << 16 | 1, 0, 0, 0, 0, 0, 0] {
        file.extend(n.to_le_bytes());
    }
    file.extend(bgra);
    std::fs::write(format!("{folder}/{name}.bmp"), file).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resized_menu_keeps_its_colors_and_covers_all_of_the_picture() {
        let (w, h) = (W as usize, H as usize);
        // Every px of the picture tells its own place.
        let picture: Vec<u32> = (0..w * h).map(|i| i as u32).collect();
        let mut out = vec![];
        resize(&picture, (w, h), w * 2, h * 2, &mut out);
        assert!((0..out.len()).all(|i| out[i] == picture[i / (w * 2) / 2 * w + i % (w * 2) / 2]), "twice the size must repeat each px");
        // Black and white stripes, one px wide: whatever the size, half of it stays white and grays appear only between.
        let stripes: Vec<u32> = (0..w * h).map(|i| if i % 2 == 0 { 0xFFFFFF } else { 0 }).collect();
        for (to_w, to_h) in [(540, 360), (901, 601), (1350, 900), (2560, 1707)] {
            resize(&stripes, (w, h), to_w, to_h, &mut out);
            let light = out.iter().map(|c| (c & 0xFF) as f64 / 255.0).sum::<f64>() / out.len() as f64;
            assert!(out.len() == to_w * to_h && (light - 0.5).abs() < 0.01, "{light} at {to_w}");
            resize(&vec![0x3E2614; w * h], (w, h), to_w, to_h, &mut out);
            assert!(out.iter().all(|&c| c == 0x3E2614), "a plain color changed at {to_w}");
        }
    }

    #[test]
    fn letters_have_shapes_and_widths() {
        let font = Font::new(16, false, false);
        assert!(font.wide("Snow") > 25 && font.wide("Snow") < 60, "{}", font.wide("Snow"));
        assert!(font.glyph('W').rows.len() > 8 && font.glyph(' ').rows.is_empty() && font.glyph(' ').next > 1);
        // Anything outside of plain ASCII shows up as a question mark instead of failing.
        assert_eq!(font.wide("\u{4e2d}\u{7}"), 2 * font.wide("?"));
    }
}
