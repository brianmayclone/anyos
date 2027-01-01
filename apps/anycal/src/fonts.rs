//! The fonts of the system for the cells.
use libfont_client as font;
use libsheetview::{Face, Letters};

/// What the system has, as it stands in the list of fonts.
pub const NAMES: [&str; 4] = ["Inter", "EB Garamond", "JetBrains Mono", "DejaVu Sans"];

const INTER: u32 = 0;
const BOLD: u32 = 1;
const ITALIC: u32 = 3;
const MONO: u32 = 4;
pub const DEJAVU: u32 = 6;
/// Chinese and Japanese.
pub const EAST: u32 = 8;
const SERIF: u32 = 7;

pub struct Fonts;

/// The font that comes nearest to the one a file names.
pub fn number(face: &Face) -> u32 {
    let has = |parts: &[&str]| parts.iter().any(|p| face.name.as_bytes().windows(p.len()).any(|w| w.eq_ignore_ascii_case(p.as_bytes())));
    // The same letters, only heavier where the file has them
    let heavy = |font: u32| if face.bold { font::cut(font, 700, 100).unwrap_or(font) } else { font };
    if has(&["mono", "courier", "consolas"]) {
        return heavy(MONO);
    }
    if has(&["dejavu"]) {
        return heavy(DEJAVU);
    }
    if has(&["garamond", "times", "georgia", "cambria", "book antiqua", "palatino", "liberation serif"]) {
        return heavy(SERIF);
    }
    match (face.bold, face.italic) {
        (true, true) => font::cut(ITALIC, 700, 100).unwrap_or(ITALIC),
        (true, false) => BOLD,
        (false, true) => ITALIC,
        _ => INTER,
    }
}
fn size(face: &Face) -> u16 {
    font::exact_size(face.size)
}

impl Letters for Fonts {
    fn width(&self, face: Face, text: &str) -> i32 {
        (font::measure_fine(number(&face), size(&face), text).0 + 255) / 256
    }
    fn height(&self, face: Face) -> i32 {
        font::line_height(number(&face), size(&face)) as i32
    }
    fn ascent(&self, face: Face) -> i32 {
        let (number, size) = (number(&face), size(&face));
        font::ascent(number, size).unwrap_or(font::line_height(number, size) * 4 / 5) as i32
    }
    fn draw(&self, pixels: &mut [u32], (width, height): (u32, u32), at: (i32, i32), colour: u32, face: Face, text: &str) {
        // The library writes through a pointer, so the size has to be right.
        if pixels.len() >= width as usize * height as usize {
            font::draw_string_buf(pixels.as_mut_ptr(), width, height, at.0, at.1, colour, number(&face), size(&face), text);
        }
    }
}
