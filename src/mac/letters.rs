//! Draws the letters of the menu with a font that comes with the Mac.

use super::{Font, Glyph};
use objc2_core_foundation::{CFString, CGPoint, CGSize};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo};
use objc2_core_text::{CTFont, CTFontOrientation};
use std::ptr::{NonNull, null};

/// Side of the square a letter is drawn into, and where in it the letter starts, from the left and from below
const SIDE: usize = 64;
const START: [usize; 2] = [8, 20];

impl Font {
    pub fn new(size: i32, bold: bool, italic: bool) -> Font {
        let name = if bold { "Palatino-Bold" } else if italic { "Palatino-Italic" } else { "Palatino-Roman" };
        let font = unsafe { CTFont::with_name(&CFString::from_str(name), size as f64, null()) };
        let gray = CGColorSpace::new_device_gray();
        let glyphs = crate::art::letters().map(|c| {
            let mut px = [0u8; SIDE * SIDE];
            let (mut letter, mut id, mut wide) = (c as u16, 0, CGSize::ZERO);
            let mut at = CGPoint::new(START[0] as f64, START[1] as f64);
            unsafe {
                let to = CGBitmapContextCreate(px.as_mut_ptr().cast(), SIDE, SIDE, 8, SIDE, gray.as_deref(), CGImageAlphaInfo::None.0);
                CGContext::set_gray_fill_color(to.as_deref(), 1.0, 1.0);
                CGContext::set_should_smooth_fonts(to.as_deref(), false);
                // Without gray edges, thin strokes of bold letters vanish, such as the bar of the e.
                CGContext::set_should_antialias(to.as_deref(), bold);
                font.glyphs_for_characters(NonNull::from(&mut letter), NonNull::from(&mut id), 1);
                font.advances_for_glyphs(CTFontOrientation::Horizontal, NonNull::from(&mut id), &mut wide, 1);
                if let Some(to) = to {
                    font.draw_glyphs(NonNull::from(&mut id), NonNull::from(&mut at), 1, &to);
                }
            }
            let rows: Vec<u64> = px.chunks(SIDE).map(|row| row.iter().fold(0, |sum, &v| sum << 1 | (v > 115) as u64)).collect();
            let next = wide.width.round() as i32;
            // A space has a width, but no picture.
            let Some(top) = rows.iter().position(|&r| r != 0) else { return Glyph { at: [0; 2], rows: vec![], next } };
            let end = rows.iter().rposition(|&r| r != 0).unwrap_or(top);
            let left = rows.iter().fold(0, |all, r| all | r).leading_zeros();
            Glyph {
                at: [left as i32 - START[0] as i32, top as i32 - (SIDE - START[1]) as i32],
                rows: rows[top..=end].iter().map(|r| r << left).collect(),
                next,
            }
        });
        Font(glyphs.collect())
    }
}
