//! The controls of the menu. They are drawn anew in every picture and tell
//! at once what happened to them.

use alloc::string::String;

use crate::block;
use crate::icons::{self, Icons};
use crate::paint::*;

/// What the player did since the last picture.
#[derive(Default)]
pub struct Input {
    pub mouse: (i32, i32),
    pub moved: bool,
    pub clicked: bool,
    pub held: bool,
    pub wheel: i32,
    pub up: bool,
    pub down: bool,
    pub enter: bool,
    pub adjust: i32,
    pub text: Option<char>,
    pub erase: bool,
    /// The key that deletes what is chosen.
    pub delete: bool,
    /// Text from another program.
    pub pasted: String,
}

pub struct View<'a> {
    pub p: Painter<'a>,
    pub icons: &'a Icons,
    pub input: Input,
    /// Number of the control the keyboard is at.
    pub focus: usize,
    /// Controls so far.
    pub count: usize,
    /// A text field has the focus and takes letters and spaces.
    pub writing: bool,
    pub blink: bool,
}

pub const ROW: i32 = 40;

/// What was done with a line that can be deleted.
#[derive(PartialEq)]
pub enum Pick {
    Nothing,
    Open,
    Delete,
}

impl View<'_> {
    /// Register a control. Returns whether it is chosen and was activated.
    fn control(&mut self, x: i32, y: i32, w: i32, h: i32) -> (bool, bool) {
        let me = self.count;
        self.count += 1;
        let (mx, my) = self.input.mouse;
        let over = (x..x + w).contains(&mx) && (y..y + h).contains(&my);
        if over && (self.input.moved || self.input.clicked) {
            self.focus = me;
        }
        let chosen = self.focus == me;
        (chosen, chosen && (self.input.enter || over && self.input.clicked))
    }

    /// A large line with a block, for the start page and the pause.
    pub fn entry(&mut self, x: i32, y: i32, w: i32, icon: crate::block::Id, title: &str, note: &str) -> bool {
        const H: i32 = 54;
        let (chosen, pressed) = self.control(x, y, w, H);
        let shift = if chosen { 6 } else { 0 };
        if chosen {
            self.p.panel(x, y, w, H, 8, 0x3CFFFFFF, 0x24FFFFFF);
            self.p.fill(x, y + 10, 3, H - 20, 1, ACCENT);
        }
        self.icon(x + 12 + shift, y + (H - icons::SIZE as i32) / 2, icon, false);
        let y = if note.is_empty() { y + 16 } else { y + 9 };
        self.p.text(x + 60 + shift, y, 18, if chosen { TEXT } else { 0xFFE6EAEC }, title);
        if !note.is_empty() {
            self.p.text(x + 60 + shift, y + 23, 12, QUIET, note);
        }
        pressed
    }

    pub fn icon(&self, x: i32, y: i32, id: block::Id, dim: bool) {
        self.p.image(x, y, icons::SIZE, self.icons.get(block::item(id)), dim);
    }

    pub fn button(&mut self, x: i32, y: i32, w: i32, text: &str, main: bool) -> bool {
        let (chosen, pressed) = self.control(x, y, w, 34);
        let (top, bottom) = match (main, chosen) {
            (true, true) => (0xFFFFC05C, 0xFFEE9A2C),
            (true, false) => (0xFFE79E3C, 0xFFCC7F22),
            (false, true) => (0x66FFFFFF, 0x4CFFFFFF),
            (false, false) => (0x30FFFFFF, 0x20FFFFFF),
        };
        self.p.panel(x, y, w, 34, 8, top, bottom);
        if main {
            let at = x + (w - width(text, 14)) / 2;
            self.p.canvas.draw_text(at, y + 8, 0xFF1C1408, 1, 14, text);
        } else {
            self.p.text_middle(x + w / 2, y + 8, 14, TEXT, text);
        }
        pressed
    }

    /// Name on the left and a stripe behind the chosen row.
    fn row(&mut self, x: i32, y: i32, w: i32, name: &str) -> (bool, bool) {
        let (chosen, pressed) = self.control(x, y, w, ROW - 4);
        if chosen {
            self.p.fill(x, y, w, ROW - 4, 8, 0x26FFFFFF);
        }
        self.p.text(x + 12, y + 9, 14, if chosen { TEXT } else { 0xFFE0E4E8 }, name);
        (chosen, pressed)
    }

    pub fn switch(&mut self, x: i32, y: i32, w: i32, name: &str, on: &mut bool) -> bool {
        let (chosen, pressed) = self.row(x, y, w, name);
        let turn = pressed || chosen && self.input.adjust != 0 && (self.input.adjust > 0) != *on;
        *on ^= turn;
        let (sx, sy) = (x + w - 54, y + 7);
        self.p.fill(sx, sy, 42, 22, 11, if *on { ACCENT } else { 0x50FFFFFF });
        self.p.fill(if *on { sx + 22 } else { sx + 2 }, sy + 2, 18, 18, 9, 0xFFFFFFFF);
        turn
    }

    /// One of several values, separated by `|`.
    pub fn choice(&mut self, x: i32, y: i32, w: i32, name: &str, values: &str, at: &mut u32) -> bool {
        const PART: i32 = 72;
        let (chosen, pressed) = self.row(x, y, w, name);
        let count = values.split('|').count() as i32;
        let left = x + w - 12 - count * PART;
        let old = *at;
        let mx = self.input.mouse.0 - left;
        if pressed && self.input.clicked && mx >= 0 {
            *at = (mx / PART).min(count - 1) as u32;
        } else if pressed && self.input.enter {
            *at = (*at + 1) % count as u32;
        } else if chosen {
            *at = (*at as i32 + self.input.adjust).clamp(0, count - 1) as u32;
        }
        self.p.fill(left, y + 5, count * PART, 26, 7, 0x40000000);
        for (i, value) in values.split('|').enumerate() {
            let px = left + i as i32 * PART;
            let on = i as u32 == *at;
            if on {
                self.p.fill(px + 2, y + 7, PART - 4, 22, 6, 0x5CFFFFFF);
            }
            self.p.text_middle(px + PART / 2, y + 10, 12, if on { TEXT } else { QUIET }, value);
        }
        *at != old
    }

    /// One of many values, with an arrow to the one before and to the next.
    pub fn pick(&mut self, x: i32, y: i32, w: i32, name: &str, values: &[String], at: &mut usize) -> bool {
        const LONG: i32 = 232;
        const ARROW: i32 = 40;
        let (chosen, pressed) = self.row(x, y, w, name);
        let left = x + w - 12 - LONG;
        let old = *at;
        let mx = self.input.mouse.0 - left;
        let step = if pressed && self.input.clicked && mx >= 0 {
            if mx < ARROW { -1 } else { 1 }
        } else if pressed && self.input.enter {
            1
        } else if chosen {
            self.input.adjust
        } else {
            0
        };
        *at = (*at as i32 + step).rem_euclid(values.len().max(1) as i32) as usize;
        self.p.fill(left, y + 5, LONG, 26, 7, 0x40000000);
        self.p.text_middle(left + ARROW / 2, y + 8, 16, TEXT, "‹");
        self.p.text_middle(left + LONG - ARROW / 2, y + 8, 16, TEXT, "›");
        self.p.text_middle(left + LONG / 2, y + 10, 13, TEXT, values.get(*at).map_or("", |v| v));
        *at != old
    }

    pub fn slider(&mut self, x: i32, y: i32, w: i32, name: &str, value: &mut u32) -> bool {
        const LONG: i32 = 204;
        let (chosen, _) = self.row(x, y, w, name);
        let left = x + w - 12 - LONG;
        let old = *value;
        let (mx, my) = self.input.mouse;
        if chosen && self.input.held && (y..y + ROW).contains(&my) && mx >= left - 10 {
            *value = ((mx - left) * 100 / LONG).clamp(0, 100) as u32;
        } else if chosen {
            *value = (*value as i32 + self.input.adjust * 5).clamp(0, 100) as u32;
        }
        let at = LONG * *value as i32 / 100;
        self.p.fill(left, y + 16, LONG, 4, 2, 0x50FFFFFF);
        self.p.fill(left, y + 16, at.max(4), 4, 2, ACCENT);
        self.p.fill(left + at - 8, y + 10, 16, 16, 8, 0xFFFFFFFF);
        *value != old
    }

    /// A line to write into. True when enter is pressed.
    pub fn field(&mut self, x: i32, y: i32, w: i32, hint: &str, text: &mut String, most: usize) -> bool {
        self.line(x, y, w, hint, text, most, false)
    }

    /// The same for a password: nobody can read along.
    pub fn secret(&mut self, x: i32, y: i32, w: i32, hint: &str, text: &mut String, most: usize) -> bool {
        self.line(x, y, w, hint, text, most, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn line(&mut self, x: i32, y: i32, w: i32, hint: &str, text: &mut String, most: usize, hidden: bool) -> bool {
        let (chosen, _) = self.control(x, y, w, 34);
        if chosen {
            self.writing = true;
            if self.input.erase {
                text.pop();
            }
            if let Some(c) = self.input.text.filter(|c| text.len() + c.len_utf8() <= most) {
                text.push(c);
            }
            for c in core::mem::take(&mut self.input.pasted).chars() {
                if text.len() + c.len_utf8() <= most {
                    text.push(c);
                }
            }
        }
        crate::touch::field([x, y, w, 34], chosen, text, most);
        self.p.fill(x, y, w, 34, 8, 0x70000000);
        self.p.frame(x, y, w, 34, 8, 1.0, if chosen { ACCENT } else { 0x48FFFFFF });
        let dots: String = if hidden { text.chars().map(|_| '•').collect() } else { String::new() };
        let mut shown = if hidden { dots.as_str() } else { text.as_str() };
        // The end stays in view.
        while width(shown, 14) > w - 26 {
            let mut rest = shown.chars();
            rest.next();
            shown = rest.as_str();
        }
        if text.is_empty() {
            self.p.text(x + 12, y + 8, 14, 0xFF8D969E, hint);
        } else {
            self.p.text(x + 12, y + 8, 14, TEXT, shown);
        }
        if chosen && self.blink {
            let end = if text.is_empty() { 0 } else { width(shown, 14) };
            self.p.fill(x + 13 + end, y + 8, 2, 18, 0, ACCENT);
        }
        chosen && self.input.enter
    }

    /// One line of a list, with a second smaller text.
    pub fn item(&mut self, x: i32, y: i32, w: i32, icon: crate::block::Id, title: &str, note: &str) -> bool {
        let (chosen, pressed) = self.control(x, y, w, 44);
        self.p.fill(x, y, w, 44, 8, if chosen { 0x3CFFFFFF } else { 0x18FFFFFF });
        self.icon(x + 8, y + 4, icon, false);
        self.p.text(x + 54, if note.is_empty() { y + 13 } else { y + 5 }, 14, TEXT, title);
        if !note.is_empty() {
            self.p.text(x + 54, y + 24, 11, QUIET, note);
        }
        pressed
    }

    /// The same with a bin at its right end. It is part of the line: the
    /// keyboard goes from line to line and uses the delete key.
    pub fn item_with_bin(&mut self, x: i32, y: i32, w: i32, icon: crate::block::Id, title: &str, note: &str) -> Pick {
        const BIN: i32 = 44;
        let me = self.count;
        let pressed = self.item(x, y, w, icon, title, note);
        let left = x + w - BIN;
        let (mx, my) = self.input.mouse;
        let over = (left..x + w).contains(&mx) && (y..y + 44).contains(&my);
        if over {
            self.p.fill(left + 4, y + 4, BIN - 8, 36, 7, 0x50E05040);
        }
        self.bin(left + 14, y + 13, if over { TEXT } else { QUIET });
        if self.focus == me && self.input.delete || pressed && self.input.clicked && over {
            Pick::Delete
        } else if pressed {
            Pick::Open
        } else {
            Pick::Nothing
        }
    }

    /// A bin, 16 wide and 18 high.
    fn bin(&self, x: i32, y: i32, color: u32) {
        self.p.fill(x + 5, y, 6, 2, 0, color);
        self.p.fill(x, y + 2, 16, 2, 0, color);
        self.p.fill(x + 2, y + 6, 2, 12, 0, color);
        self.p.fill(x + 12, y + 6, 2, 12, 0, color);
        self.p.fill(x + 4, y + 16, 8, 2, 0, color);
        self.p.fill(x + 6, y + 6, 1, 8, 0, color);
        self.p.fill(x + 9, y + 6, 1, 8, 0, color);
    }
}
