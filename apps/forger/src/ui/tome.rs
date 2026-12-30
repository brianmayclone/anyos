//! An open book on the picture: two pages, or one where there is no room.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;

use crate::paint::{width, wrap, Painter};
use crate::state::GameState;
use crate::tome;

const INK: u32 = 0xFF33281C;
const FAINT: u32 = 0xFF8A7658;
/// Edge of a page around its writing.
const RIM: i32 = 34;
/// Room below the writing for the number of the page.
const FOOT: i32 = 34;

struct Layout {
    /// Place and size of the open book.
    book: [i32; 4],
    /// Pages beside each other, and the width of one.
    pages: usize,
    page: i32,
    size: u16,
}

fn layout(w: i32, h: i32) -> Layout {
    let pages = if w >= 760 { 2 } else { 1 };
    let page = ((w - 40) / pages as i32).min(470);
    let high = (h - 72).min(610);
    let wide = page * pages as i32;
    Layout { book: [(w - wide) / 2, (h - high) / 2, wide, high], pages, page, size: if high < 400 { 13 } else { 16 } }
}

/// One line of a page, and where it stands from the upper edge.
struct Line {
    text: String,
    y: i32,
    title: bool,
}

/// The writing on every page.
fn set(l: &Layout) -> Vec<Vec<Line>> {
    let (room, end) = (l.page - RIM * 2, l.book[3] - RIM - FOOT);
    let step = l.size as i32 + 7;
    let mut pages = alloc::vec![Vec::new()];
    let mut y = RIM;
    let mut put = |text: String, title: bool, tall: i32, pages: &mut Vec<Vec<Line>>, y: &mut i32| {
        if *y + tall > end {
            pages.push(Vec::new());
            *y = RIM;
        }
        if let Some(page) = pages.last_mut() {
            page.push(Line { text, y: *y, title });
        }
        *y += tall;
    };
    for line in wrap(t(tome::TITLE), l.size + 6, room) {
        put(line, true, l.size as i32 + 12, &mut pages, &mut y);
    }
    y += 12;
    for part in tome::words() {
        let lines = wrap(part, l.size, room);
        // A paragraph stays on one page if it can.
        let tall = lines.len() as i32 * step;
        if y + tall > end && tall <= end - RIM {
            pages.push(Vec::new());
            y = RIM;
        }
        for line in lines {
            put(line, false, step, &mut pages, &mut y);
        }
        y += step / 2;
    }
    pages
}

/// How often one can turn over.
pub fn spreads(w: i32, h: i32) -> usize {
    let l = layout(w, h);
    set(&l).len().div_ceil(l.pages).max(1)
}

/// The right half goes on, the left one back, beside the book it is put away.
pub fn click(s: &mut GameState, x: i32, y: i32) {
    let l = layout(s.canvas_w as i32, s.canvas_h as i32);
    let [bx, by, bw, bh] = l.book;
    if !(bx - 8..bx + bw + 8).contains(&x) || !(by - 8..by + bh + 8).contains(&y) {
        return tome::close(s);
    }
    tome::turn(s, x >= bx + bw / 2);
}

pub fn draw(s: &GameState, at: usize) {
    let p = Painter::new(&s.canvas);
    let (w, h) = (s.canvas_w as i32, s.canvas_h as i32);
    let l = layout(w, h);
    let [x, y, wide, high] = l.book;
    p.fill(0, 0, w, h, 0, 0x8A0A0806);
    // Leather, the edges of the pages, then what one reads.
    p.fill(x - 12, y - 10, wide + 24, high + 20, 9, 0xFF5B2A1E);
    p.frame(x - 12, y - 10, wide + 24, high + 20, 9, 1.0, 0x50FFD890);
    for i in (0..4).rev() {
        p.fill(x - i, y - i / 2, wide + i * 2, high + i, 4, if i % 2 == 0 { 0xFFE6D9B8 } else { 0xFFC9B98F });
    }
    let all = set(&l);
    for n in 0..l.pages {
        let left = x + n as i32 * l.page;
        // The paper bends into the middle.
        for k in 0..if l.pages == 2 { 26 } else { 0 } {
            let a = (26 - k) as u32 * 3;
            let col = if n == 0 { left + l.page - 1 - k } else { left + k };
            p.fill(col, y, 1, high, 0, a << 24 | 0x00503818);
        }
        let number = at * l.pages + n;
        let Some(page) = all.get(number) else { continue };
        for line in page {
            let size = if line.title { l.size + 6 } else { l.size };
            let at = if line.title { left + (l.page - width(&line.text, size)) / 2 } else { left + RIM };
            s.canvas.draw_text(at, y + line.y, INK, line.title as u32, size, &line.text);
        }
        let own = alloc::format!("{}", number + 1);
        s.canvas.draw_text(left + (l.page - width(&own, 12)) / 2, y + high - 26, FAINT, 0, 12, &own);
        if n + 1 == l.pages && number + 1 < all.len() {
            s.canvas.draw_text(left + l.page - 28, y + high - 30, FAINT, 1, 16, "›");
        }
        if n == 0 && at > 0 {
            s.canvas.draw_text(left + 20, y + high - 30, FAINT, 1, 16, "‹");
        }
    }
    p.key(x + wide - p.key_width("Esc"), y - 10 - 26, "Esc");
}
