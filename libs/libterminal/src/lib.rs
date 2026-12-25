//! The emulator behind terminal windows: takes the bytes of a program and keeps
//! the lines, colours and cursor to draw. Used by Terminal and anyOS Studio.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::{string::String, vec::Vec};

pub mod activity;

pub const MAX_SCROLLBACK: usize = 10000;
pub const COLOR_FG: u32 = 0xFFCCCCCC;

/// The eight normal and the eight bright colours.
pub type Palette = ([u32; 8], [u32; 8]);

/// Attributes packed into a u8 bitfield.
pub const ATTR_BOLD: u8 = 0x01;
pub const ATTR_ITALIC: u8 = 0x02;
pub const ATTR_UNDERLINE: u8 = 0x04;
pub const ATTR_BLINK: u8 = 0x08;
pub const ATTR_REVERSE: u8 = 0x10;
pub const ATTR_STRIKETHROUGH: u8 = 0x20;

#[derive(Clone, Copy)]
pub struct Cell {
    pub ch: char,
    pub fg: u32,
    pub bg: u32,
    pub attr: u8,
    /// Cell display width: 0 = continuation of wide char, 1 = normal, 2 = wide (CJK)
    pub width: u8,
    /// Combining/diacritical character (0 = none)
    pub combining: char,
    /// Hyperlink ID: 0 = no link, >0 = index into hyperlink table
    pub link_id: u16,
}

impl Cell {
    pub fn blank(fg: u32, bg: u32) -> Self {
        Cell {
            ch: ' ',
            fg,
            bg,
            attr: 0,
            width: 1,
            combining: '\0',
            link_id: 0,
        }
    }
}

/// Determine the display width of a Unicode character.
/// Returns 2 for CJK wide characters, 0 for combining/zero-width, 1 otherwise.
pub fn char_width(c: char) -> u8 {
    let cp = c as u32;
    // Zero-width and combining characters
    if is_combining(c) || cp == 0x200B || cp == 0x200C || cp == 0x200D || cp == 0xFEFF {
        return 0;
    }
    // CJK wide character ranges
    if (cp >= 0x1100 && cp <= 0x115F)   // Hangul Jamo
        || cp == 0x2329 || cp == 0x232A  // Angle brackets
        || (cp >= 0x2E80 && cp <= 0x303E) // CJK Radicals, Kangxi, Ideographic Description, CJK Symbols
        || (cp >= 0x3040 && cp <= 0x33BF) // Hiragana, Katakana, Bopomofo, Hangul Compat Jamo, Kanbun, CJK Strokes
        || (cp >= 0x3400 && cp <= 0x4DBF) // CJK Unified Ext A
        || (cp >= 0x4E00 && cp <= 0xA4CF) // CJK Unified, Yi Syllables/Radicals
        || (cp >= 0xA960 && cp <= 0xA97C) // Hangul Jamo Extended-A
        || (cp >= 0xAC00 && cp <= 0xD7A3) // Hangul Syllables
        || (cp >= 0xF900 && cp <= 0xFAFF) // CJK Compatibility Ideographs
        || (cp >= 0xFE10 && cp <= 0xFE6F) // Vertical forms, CJK Compat Forms, Small Form Variants
        || (cp >= 0xFF01 && cp <= 0xFF60) // Fullwidth Forms
        || (cp >= 0xFFE0 && cp <= 0xFFE6) // Fullwidth Signs
        || (cp >= 0x1F300 && cp <= 0x1F9FF) // Emoji (Miscellaneous Symbols, Emoticons, etc.)
        || (cp >= 0x20000 && cp <= 0x2FA1F) // CJK Unified Ext B-F, Compat Supplement
        || (cp >= 0x30000 && cp <= 0x323AF)
    // CJK Unified Ext G-I
    {
        return 2;
    }
    1
}

/// Check if a character is a Unicode combining character (zero-width).
pub fn is_combining(c: char) -> bool {
    let cp = c as u32;
    (cp >= 0x0300 && cp <= 0x036F)   // Combining Diacritical Marks
    || (cp >= 0x0483 && cp <= 0x0489) // Cyrillic combining
    || (cp >= 0x0591 && cp <= 0x05BD) // Hebrew combining
    || (cp >= 0x05BF && cp <= 0x05BF)
    || (cp >= 0x05C1 && cp <= 0x05C2)
    || (cp >= 0x05C4 && cp <= 0x05C5)
    || (cp >= 0x05C7 && cp <= 0x05C7)
    || (cp >= 0x0610 && cp <= 0x061A) // Arabic combining
    || (cp >= 0x064B && cp <= 0x065F)
    || cp == 0x0670
    || (cp >= 0x06D6 && cp <= 0x06DC)
    || (cp >= 0x06DF && cp <= 0x06E4)
    || (cp >= 0x06E7 && cp <= 0x06E8)
    || (cp >= 0x06EA && cp <= 0x06ED)
    || (cp >= 0x0730 && cp <= 0x074A) // Syriac combining
    || (cp >= 0x07A6 && cp <= 0x07B0) // Thaana combining
    || (cp >= 0x0900 && cp <= 0x0903) // Devanagari combining
    || (cp >= 0x093A && cp <= 0x094F)
    || (cp >= 0x0951 && cp <= 0x0957)
    || (cp >= 0x0962 && cp <= 0x0963)
    || (cp >= 0x0E31 && cp <= 0x0E31) // Thai combining
    || (cp >= 0x0E34 && cp <= 0x0E3A)
    || (cp >= 0x0E47 && cp <= 0x0E4E)
    || (cp >= 0x1AB0 && cp <= 0x1AFF) // Combining Diacritical Marks Extended
    || (cp >= 0x1DC0 && cp <= 0x1DFF) // Combining Diacritical Marks Supplement
    || (cp >= 0x20D0 && cp <= 0x20FF) // Combining Diacritical Marks for Symbols
    || (cp >= 0xFE00 && cp <= 0xFE0F) // Variation Selectors
    || (cp >= 0xFE20 && cp <= 0xFE2F) // Combining Half Marks
    || (cp >= 0xE0100 && cp <= 0xE01EF) // Variation Selectors Supplement
}

/// Convert a 256-color index to an ARGB color.
pub fn color_256(idx: u32, colors: &[u32; 8], bright: &[u32; 8]) -> u32 {
    if idx < 8 {
        colors[idx as usize]
    } else if idx < 16 {
        bright[(idx - 8) as usize]
    } else if idx < 232 {
        // 216 color cube: 6×6×6
        let i = idx - 16;
        let r = (i / 36) % 6;
        let g = (i / 6) % 6;
        let b = i % 6;
        let r = if r == 0 { 0u8 } else { (r * 40 + 55) as u8 };
        let g = if g == 0 { 0u8 } else { (g * 40 + 55) as u8 };
        let b = if b == 0 { 0u8 } else { (b * 40 + 55) as u8 };
        0xFF000000 | (r as u32) << 16 | (g as u32) << 8 | b as u32
    } else {
        // Grayscale: 24 shades from 8 to 238
        let s = ((idx - 232) * 10 + 8).min(255) as u8;
        0xFF000000 | (s as u32) << 16 | (s as u32) << 8 | s as u32
    }
}


// ─── Terminal Buffer ─────────────────────────────────────────────────────────

pub struct TerminalBuffer {
    pub lines: Vec<Vec<Cell>>,
    pub soft_wraps: Vec<bool>,
    pub cols: usize,
    pub visible_rows: usize,
    pub cursor_row: usize,
    pub cursor_col: usize,
    pub scroll_offset: usize,
    pub current_fg: u32,
    pub current_bg: u32,
    pub current_attr: u8,
    // ANSI escape sequence parser state
    // 0=Normal, 1=Escape(\x1B), 2=CSI([), 3=OSC(]), 4=CSI ? prefix, 5=charset,
    // 6=end of OSC, 7=CSI to ignore, 8=string to ignore
    pub ansi_state: u8,
    pub ansi_params: [u8; 64],
    pub ansi_param_len: usize,
    // Capture mode: when set, write_char appends to this instead of terminal lines
    pub capture: Option<String>,
    // Cursor visibility
    pub cursor_visible: bool,
    saved_cursor: SavedCursor,
    // Alternate screen buffer
    pub alt_lines: Option<Vec<Vec<Cell>>>,
    pub alt_soft_wraps: Option<Vec<bool>>,
    pub alt_cursor_row: usize,
    pub alt_cursor_col: usize,
    pub alt_scroll_offset: usize,
    // Scroll region (top, bottom) — 0-based inclusive
    pub scroll_top: usize,
    pub scroll_bottom: usize, // 0 means "use visible_rows - 1"
    // OSC sequence accumulator
    pub osc_buf: Vec<u8>,
    pub activity: activity::Activity,
    pub child_output: bool,
    pub auto_wrap: bool,
    utf8_tail: Vec<u8>,
    pub record: Vec<u8>,
    pub passthrough: bool,
    pub cwd_title: Option<String>,
    // Bracketed paste mode
    pub bracketed_paste: bool,
    /// Text that a program copied (OSC 52). The app takes it to the clipboard.
    pub copied: Option<String>,
    // Mouse tracking mode: 0=off, 1000=basic, 1002=button, 1003=any, 1006=SGR
    pub mouse_mode: u16,
    pub mouse_sgr: bool,
    // Maximum number of lines to keep in scrollback history
    pub max_scrollback: usize,
    // Hyperlinks (OSC 8)
    pub hyperlinks: Vec<String>, // index 0 unused, 1..N = URLs
    pub current_link_id: u16,
    pub palette: fn() -> Palette,
    /// Cursor keys send their application codes (DECCKM).
    pub app_cursor: bool,
    /// What the program asked for, to be written to its input.
    pub replies: Vec<u8>,
    /// Columns and rows that the program asked for (CSI 8 t).
    pub wanted_size: Option<(usize, usize)>,
}

/// ESC 7: where the cursor is on the screen, and how text looks there.
#[derive(Clone, Copy)]
struct SavedCursor {
    row: usize,
    col: usize,
    fg: u32,
    bg: u32,
    attr: u8,
}

impl Default for SavedCursor {
    fn default() -> Self {
        SavedCursor { row: 0, col: 0, fg: COLOR_FG, bg: 0, attr: 0 }
    }
}

impl TerminalBuffer {
    pub fn new(cols: usize, rows: usize, palette: fn() -> Palette) -> Self {
        let mut lines = Vec::new();
        lines.push(Vec::new());
        let mut soft_wraps = Vec::new();
        soft_wraps.push(false);
        TerminalBuffer {
            lines,
            soft_wraps,
            cols,
            visible_rows: rows,
            cursor_row: 0,
            cursor_col: 0,
            scroll_offset: 0,
            current_fg: COLOR_FG,
            current_bg: 0,
            current_attr: 0,
            ansi_state: 0,
            ansi_params: [0; 64],
            ansi_param_len: 0,
            capture: None,
            cursor_visible: true,
            saved_cursor: SavedCursor::default(),
            alt_lines: None,
            alt_soft_wraps: None,
            alt_cursor_row: 0,
            alt_cursor_col: 0,
            alt_scroll_offset: 0,
            scroll_top: 0,
            scroll_bottom: 0,
            osc_buf: Vec::new(),
            activity: activity::Activity::new(),
            child_output: false,
            auto_wrap: true,
            utf8_tail: Vec::new(),
            record: Vec::new(),
            passthrough: false,
            cwd_title: None,
            bracketed_paste: false,
            copied: None,
            mouse_mode: 0,
            mouse_sgr: false,
            max_scrollback: MAX_SCROLLBACK,
            hyperlinks: Vec::new(),
            current_link_id: 0,
            palette,
            app_cursor: false,
            replies: Vec::new(),
            wanted_size: None,
        }
    }

    pub fn ensure_line(&mut self, row: usize) {
        while self.lines.len() <= row {
            self.lines.push(Vec::new());
            self.soft_wraps.push(false);
        }
        while self.soft_wraps.len() < self.lines.len() {
            self.soft_wraps.push(false);
        }
    }

    pub fn set_soft_wrap(&mut self, row: usize, wrapped: bool) {
        self.ensure_line(row);
        if row < self.soft_wraps.len() {
            self.soft_wraps[row] = wrapped;
        }
    }

    pub fn clear_soft_wrap(&mut self, row: usize) {
        if row < self.soft_wraps.len() {
            self.soft_wraps[row] = false;
        }
    }

    pub fn clear_soft_wrap_tail(&mut self, row: usize) {
        let mut r = row;
        while self.soft_wraps.get(r).copied().unwrap_or(false) {
            self.soft_wraps[r] = false;
            r += 1;
            if r < self.lines.len() {
                self.lines[r].clear();
            }
        }
    }

    pub fn cursor_up(&mut self, n: usize) {
        if self.alt_lines.is_some() {
            self.cursor_row = self.cursor_row.saturating_sub(n);
            return;
        }

        for _ in 0..n {
            if self.cursor_row == 0 {
                break;
            }
            self.cursor_row -= 1;
            while self.cursor_row > 0
                && self
                    .soft_wraps
                    .get(self.cursor_row - 1)
                    .copied()
                    .unwrap_or(false)
            {
                self.cursor_row -= 1;
            }
        }
    }

    /// Get effective scroll bottom (0 means end of visible area).
    pub fn effective_scroll_bottom(&self) -> usize {
        if self.scroll_bottom == 0 {
            self.visible_rows.saturating_sub(1)
        } else {
            self.scroll_bottom
        }
    }

    /// Scroll lines within the scroll region up by one.
    pub fn scroll_region_up(&mut self) {
        let top = self.scroll_top + self.scroll_offset;
        let bot = self.effective_scroll_bottom() + self.scroll_offset;
        if top < self.lines.len() && bot < self.lines.len() && top < bot {
            self.lines.remove(top);
            if top < self.soft_wraps.len() {
                self.soft_wraps.remove(top);
            }
            while self.lines.len() <= bot {
                self.lines.push(Vec::new());
                self.soft_wraps.push(false);
            }
            self.lines.insert(bot, Vec::new());
            self.soft_wraps.insert(bot, false);
        }
    }

    /// Scroll lines within the scroll region down by one.
    pub fn scroll_region_down(&mut self) {
        let top = self.scroll_top + self.scroll_offset;
        let bot = self.effective_scroll_bottom() + self.scroll_offset;
        if top < self.lines.len() && bot < self.lines.len() && top < bot {
            if bot < self.lines.len() {
                self.lines.remove(bot);
                if bot < self.soft_wraps.len() {
                    self.soft_wraps.remove(bot);
                }
            }
            self.lines.insert(top, Vec::new());
            self.soft_wraps.insert(top, false);
        }
    }

    /// Enter alternate screen buffer.
    pub fn enter_alt_screen(&mut self) {
        if self.alt_lines.is_some() {
            return;
        }
        self.alt_cursor_row = self.cursor_row;
        self.alt_cursor_col = self.cursor_col;
        self.alt_scroll_offset = self.scroll_offset;
        let saved = core::mem::replace(&mut self.lines, Vec::new());
        let saved_soft_wraps = core::mem::replace(&mut self.soft_wraps, Vec::new());
        self.alt_lines = Some(saved);
        self.alt_soft_wraps = Some(saved_soft_wraps);
        // Initialize alt screen with empty lines
        for _ in 0..self.visible_rows {
            self.lines.push(Vec::new());
            self.soft_wraps.push(false);
        }
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.scroll_offset = 0;
    }

    /// Leave alternate screen buffer, restoring the main buffer.
    pub fn leave_alt_screen(&mut self) {
        if let Some(saved) = self.alt_lines.take() {
            self.lines = saved;
            self.soft_wraps = self.alt_soft_wraps.take().unwrap_or_else(Vec::new);
            self.cursor_row = self.alt_cursor_row;
            self.cursor_col = self.alt_cursor_col;
            self.scroll_offset = self.alt_scroll_offset;
            while self.soft_wraps.len() < self.lines.len() {
                self.soft_wraps.push(false);
            }
        }
    }

    pub fn write_char(&mut self, ch: char) {
        // Capture mode: redirect output to capture buffer
        if let Some(ref mut cap) = self.capture {
            match self.ansi_state {
                1 => {
                    match ch {
                        '[' => {
                            self.ansi_state = 2;
                        }
                        ']' => {
                            self.ansi_state = 3;
                        }
                        _ => {
                            self.ansi_state = 0;
                        }
                    }
                    return;
                }
                2 | 4 => {
                    let c = ch as u32;
                    if (0x20..0x40).contains(&c) {
                        return;
                    }
                    self.ansi_state = 0;
                    return;
                }
                3 => {
                    // OSC in capture mode: discard until BEL or ST
                    if ch == '\x07' {
                        self.ansi_state = 0;
                    }
                    return;
                }
                _ => {}
            }
            match ch {
                '\x1B' => {
                    self.ansi_state = 1;
                }
                '\n' => {
                    cap.push('\n');
                }
                '\r' => {}
                '\x07' => {} // BEL
                _ => {
                    cap.push(ch);
                }
            }
            return;
        }

        // ANSI escape sequence state machine
        match self.ansi_state {
            1 => {
                // Saw \x1B
                match ch {
                    '[' => {
                        self.ansi_state = 2;
                        self.ansi_param_len = 0;
                    }
                    ']' => {
                        self.ansi_state = 3; // OSC
                        self.osc_buf.clear();
                    }
                    '(' | ')' | '*' | '+' => {
                        self.ansi_state = 5; // charset designation, eat next char
                    }
                    '7' => {
                        self.save_cursor();
                        self.ansi_state = 0;
                    }
                    '8' => {
                        self.restore_cursor();
                        self.ansi_state = 0;
                    }
                    'M' => {
                        // Reverse index (scroll down / cursor up)
                        if self.cursor_row > self.scroll_top + self.scroll_offset {
                            self.cursor_row -= 1;
                        } else {
                            self.scroll_region_down();
                        }
                        self.ansi_state = 0;
                    }
                    'P' | 'X' | '^' | '_' => {
                        self.ansi_state = 8; // until ESC \
                    }
                    'c' => {
                        // RIS — full reset
                        self.auto_wrap = true;
                        self.current_fg = COLOR_FG;
                        self.current_bg = 0;
                        self.current_attr = 0;
                        self.cursor_visible = true;
                        self.scroll_top = 0;
                        self.scroll_bottom = 0;
                        self.ansi_state = 0;
                    }
                    _ => {
                        self.ansi_state = 0;
                    }
                }
                return;
            }
            2 => {
                // Inside CSI sequence
                if ch == '?' {
                    self.ansi_state = 4; // DEC private mode prefix
                    self.ansi_param_len = 0;
                    return;
                }
                if matches!(ch, ' '..='/' | '<'..='>') {
                    // Keyboard protocols, cursor shapes and the like.
                    self.ansi_state = 7;
                    return;
                }
                if matches!(ch, '0'..='9' | ';' | ':') {
                    if self.ansi_param_len < self.ansi_params.len() {
                        self.ansi_params[self.ansi_param_len] = ch as u8;
                        self.ansi_param_len += 1;
                    }
                    return;
                }
                self.ansi_state = 0;
                self.dispatch_csi(ch);
                return;
            }
            3 => {
                // OSC sequence — collect until BEL (\x07) or ST (\x1B\\)
                if ch == '\x07' {
                    self.ansi_state = 0;
                    self.dispatch_osc();
                } else if ch == '\x1B' {
                    self.ansi_state = 6;
                } else if self.osc_buf.len() < MAX_OSC {
                    self.osc_buf
                        .extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
                }
                return;
            }
            6 => {
                self.ansi_state = 0;
                if ch == '\\' {
                    self.dispatch_osc();
                }
                return;
            }
            7 => {
                if !matches!(ch, ' '..='?') {
                    self.ansi_state = 0;
                }
                return;
            }
            8 => {
                if ch == '\x1B' {
                    self.ansi_state = 1;
                }
                return;
            }
            4 => {
                // DEC private mode CSI ? ... h/l
                if matches!(ch, ' '..='/') {
                    self.ansi_state = 7;
                    return;
                }
                let c = ch as u32;
                if (c >= b'0' as u32 && c <= b'9' as u32) || c == b';' as u32 {
                    if self.ansi_param_len < self.ansi_params.len() {
                        self.ansi_params[self.ansi_param_len] = ch as u8;
                        self.ansi_param_len += 1;
                    }
                    return;
                }
                self.ansi_state = 0;
                self.dispatch_dec_private(ch);
                return;
            }
            5 => {
                // Charset designation — eat one char
                self.ansi_state = 0;
                return;
            }
            _ => {}
        }

        if self.child_output && self.alt_lines.is_none() {
            self.activity.visible(ch);
        }
        // Normal character processing
        match ch {
            '\x1B' => {
                self.ansi_state = 1;
            }
            '\x07' => {
                // BEL — could trigger visual bell, for now ignore
            }
            '\t' => {
                // Tab: advance to next 8-column stop
                let next_tab = (self.cursor_col + 8) & !7;
                let next_tab = next_tab.min(self.cols.saturating_sub(1));
                self.cursor_col = next_tab;
            }
            '\n' | '\x0B' | '\x0C' => {
                self.line_feed();
                self.cursor_col = 0;
            }
            '\r' => {
                self.cursor_col = 0;
            }
            '\x08' => {
                self.leave_wrap();
                if self.cursor_col > 0 {
                    self.cursor_col -= 1;
                }
            }
            '\0'..='\x1F' | '\x7F' => {} // no other control character shows
            _ => {
                let cw = char_width(ch);

                // Combining character: attach to previous cell
                if cw == 0 && is_combining(ch) {
                    if self.cursor_col > 0 {
                        self.ensure_line(self.cursor_row);
                        let line = &mut self.lines[self.cursor_row];
                        if self.cursor_col - 1 < line.len() {
                            let prev = &mut line[self.cursor_col - 1];
                            if prev.combining == '\0' {
                                prev.combining = ch;
                            }
                        }
                    }
                    return;
                }

                // Zero-width non-combining chars (ZWJ, ZWNJ, etc.): ignore
                if cw == 0 {
                    return;
                }

                if !self.auto_wrap {
                    self.cursor_col = self.cursor_col.min(self.cols.saturating_sub(1));
                    if self.cursor_col + cw as usize > self.cols {
                        return;
                    }
                }

                if self.auto_wrap && self.cursor_col >= self.cols {
                    self.wrap_line();
                }

                // Wide character: check if we have room for 2 cells
                if cw == 2 && self.cursor_col + 1 >= self.cols {
                    // Not enough room on this line — wrap to next line
                    // Fill remaining cell with space
                    self.ensure_line(self.cursor_row);
                    let line = &mut self.lines[self.cursor_row];
                    let blank = Cell::blank(self.current_fg, 0);
                    while line.len() <= self.cursor_col {
                        line.push(blank);
                    }
                    line[self.cursor_col] = Cell::blank(self.current_fg, self.current_bg);
                    self.wrap_line();
                }

                self.ensure_line(self.cursor_row);
                let line = &mut self.lines[self.cursor_row];
                let blank = Cell::blank(self.current_fg, 0);
                while line.len() <= self.cursor_col {
                    line.push(blank);
                }
                line[self.cursor_col] = Cell {
                    ch,
                    fg: self.current_fg,
                    bg: self.current_bg,
                    attr: self.current_attr,
                    width: cw,
                    combining: '\0',
                    link_id: self.current_link_id,
                };
                self.cursor_col += 1;

                // Wide character: place continuation cell
                if cw == 2 {
                    let line = &mut self.lines[self.cursor_row];
                    while line.len() <= self.cursor_col {
                        line.push(blank);
                    }
                    line[self.cursor_col] = Cell {
                        ch: '\0',
                        fg: self.current_fg,
                        bg: self.current_bg,
                        attr: self.current_attr,
                        width: 0,
                        combining: '\0',
                        link_id: 0,
                    };
                    self.cursor_col += 1;
                }

                if !self.auto_wrap {
                    self.cursor_col = self.cursor_col.min(self.cols.saturating_sub(1));
                }
            }
        }
    }

    /// One line down, scrolling at the end of the screen or of the region.
    fn line_feed(&mut self) {
        let bot = self.effective_scroll_bottom() + self.scroll_offset;
        if self.cursor_row == bot {
            if self.scroll_top == 0 && self.alt_lines.is_none() {
                // Full-screen (no custom scroll region, not alt screen):
                // Grow the buffer — keep old top line as scrollback.
                self.scroll_offset += 1;
                self.cursor_row = bot + 1; // = new visible bottom
                self.ensure_line(self.cursor_row);
                self.lines[self.cursor_row].clear();
            } else {
                // Custom scroll region or alt screen: rotate in-place (no scrollback).
                self.scroll_region_up();
            }
        } else {
            self.cursor_row += 1;
            self.ensure_line(self.cursor_row);
            if self.cursor_row >= self.scroll_offset + self.visible_rows {
                self.scroll_offset = self.cursor_row - self.visible_rows + 1;
            }
        }
        if self.alt_lines.is_none() && self.lines.len() > self.max_scrollback {
            let excess = self.lines.len() - self.max_scrollback;
            self.lines.drain(0..excess);
            if self.soft_wraps.len() >= excess {
                self.soft_wraps.drain(0..excess);
            } else {
                self.soft_wraps.clear();
            }
            self.cursor_row = self.cursor_row.saturating_sub(excess);
            self.scroll_offset = self.scroll_offset.saturating_sub(excess);
        }
    }

    /// The line goes on in the next one.
    fn wrap_line(&mut self) {
        self.set_soft_wrap(self.cursor_row, true);
        self.line_feed();
        self.cursor_col = 0;
    }

    /// After the last column the cursor waits behind it: only the next
    /// character starts a new line. All else happens in the last column.
    fn leave_wrap(&mut self) {
        self.cursor_col = self.cursor_col.min(self.cols.saturating_sub(1));
    }

    fn save_cursor(&mut self) {
        self.saved_cursor = SavedCursor {
            row: self.cursor_row.saturating_sub(self.scroll_offset),
            col: self.cursor_col,
            fg: self.current_fg,
            bg: self.current_bg,
            attr: self.current_attr,
        };
    }

    fn restore_cursor(&mut self) {
        let saved = self.saved_cursor;
        self.cursor_row = self.scroll_offset + saved.row.min(self.visible_rows.saturating_sub(1));
        self.cursor_col = saved.col.min(self.cols);
        self.ensure_line(self.cursor_row);
        (self.current_fg, self.current_bg, self.current_attr) = (saved.fg, saved.bg, saved.attr);
    }

    /// Parse CSI numeric params from the raw byte buffer.
    pub fn parse_csi_params(&self) -> (Vec<u32>, usize) {
        let params = core::str::from_utf8(&self.ansi_params[..self.ansi_param_len]).unwrap_or("");
        let number = |text: &str| text.parse().unwrap_or(0);
        let mut nums = Vec::new();
        for param in params.split(';') {
            // Colours also come as 38:2::r:g:b. Other details behind a colon,
            // like the kind of an underline, are left out.
            let mut parts = param.split(':');
            let first = number(parts.next().unwrap_or(""));
            nums.push(first);
            if matches!(first, 38 | 48) {
                nums.extend(parts.filter(|part| !part.is_empty()).map(number));
            }
        }
        let count = nums.len();
        (nums, count)
    }

    /// Dispatch a CSI escape sequence command.
    pub fn dispatch_csi(&mut self, cmd: char) {
        let (nums, num_count) = self.parse_csi_params();
        if cmd != 'm' {
            self.leave_wrap();
        }

        // Theme-aware ANSI color palettes
        let (colors, bright) = (self.palette)();

        match cmd {
            'J' => {
                let mode = if num_count > 0 { nums[0] } else { 0 };
                match mode {
                    0 => {
                        // Erase from cursor to end of screen
                        self.ensure_line(self.cursor_row);
                        let line = &mut self.lines[self.cursor_row];
                        line.truncate(self.cursor_col);
                        self.clear_soft_wrap(self.cursor_row);
                        let last = self.lines.len();
                        if self.cursor_row + 1 < last {
                            for r in (self.cursor_row + 1)..last {
                                self.lines[r].clear();
                                self.clear_soft_wrap(r);
                            }
                        }
                    }
                    1 => {
                        // Erase from start to cursor
                        let blank = Cell::blank(self.current_fg, 0);
                        for r in 0..self.cursor_row {
                            if r < self.lines.len() {
                                self.lines[r].clear();
                                self.clear_soft_wrap(r);
                            }
                        }
                        self.ensure_line(self.cursor_row);
                        let line = &mut self.lines[self.cursor_row];
                        for i in 0..=self.cursor_col.min(line.len().saturating_sub(1)) {
                            if i < line.len() {
                                line[i] = blank;
                            }
                        }
                    }
                    2 | 3 => {
                        if self.alt_lines.is_some() {
                            // In alt screen, just clear visible area
                            for line in &mut self.lines {
                                line.clear();
                            }
                            for wrapped in &mut self.soft_wraps {
                                *wrapped = false;
                            }
                            self.cursor_row = self.scroll_offset;
                            self.cursor_col = 0;
                        } else {
                            self.lines.clear();
                            self.lines.push(Vec::new());
                            self.soft_wraps.clear();
                            self.soft_wraps.push(false);
                            self.cursor_row = 0;
                            self.cursor_col = 0;
                            self.scroll_offset = 0;
                        }
                    }
                    _ => {}
                }
            }
            'H' | 'f' => {
                let row = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize - 1
                } else {
                    0
                };
                let col = if num_count > 1 && nums[1] > 0 {
                    nums[1] as usize - 1
                } else {
                    0
                };
                self.cursor_row = self.scroll_offset + row;
                self.cursor_col = col.min(self.cols.saturating_sub(1));
                self.ensure_line(self.cursor_row);
            }
            'K' => {
                let mode = if num_count > 0 { nums[0] } else { 0 };
                self.ensure_line(self.cursor_row);
                let blank = Cell::blank(self.current_fg, 0);
                let line = &mut self.lines[self.cursor_row];
                match mode {
                    0 => {
                        line.truncate(self.cursor_col);
                        self.clear_soft_wrap_tail(self.cursor_row);
                    }
                    1 => {
                        for i in 0..=self.cursor_col.min(line.len().saturating_sub(1)) {
                            if i < line.len() {
                                line[i] = blank;
                            }
                        }
                    }
                    2 => {
                        line.clear();
                        self.clear_soft_wrap_tail(self.cursor_row);
                    }
                    _ => {}
                }
            }
            'A' => {
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                self.cursor_up(n);
            }
            'B' => {
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                self.cursor_row += n;
                self.ensure_line(self.cursor_row);
            }
            'C' => {
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                self.cursor_col = (self.cursor_col + n).min(self.cols.saturating_sub(1));
            }
            'D' => {
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                self.cursor_col = self.cursor_col.saturating_sub(n);
            }
            'E' => {
                // Cursor Next Line
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                self.cursor_row += n;
                self.cursor_col = 0;
                self.ensure_line(self.cursor_row);
            }
            'F' => {
                // Cursor Previous Line
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                self.cursor_up(n);
                self.cursor_col = 0;
            }
            'G' => {
                // Cursor Horizontal Absolute
                let col = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize - 1
                } else {
                    0
                };
                self.cursor_col = col.min(self.cols.saturating_sub(1));
            }
            'd' => {
                // Vertical Line Position Absolute (VPA)
                let row = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize - 1
                } else {
                    0
                };
                self.cursor_row = self.scroll_offset + row;
                self.ensure_line(self.cursor_row);
            }
            'L' => {
                // Insert Lines
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                let bot = self.effective_scroll_bottom() + self.scroll_offset;
                for _ in 0..n {
                    if bot < self.lines.len() {
                        self.lines.remove(bot);
                        if bot < self.soft_wraps.len() {
                            self.soft_wraps.remove(bot);
                        }
                    }
                    if self.cursor_row <= self.lines.len() {
                        self.lines.insert(self.cursor_row, Vec::new());
                        self.soft_wraps.insert(self.cursor_row, false);
                    }
                }
                self.cursor_col = 0;
            }
            'M' => {
                // Delete Lines
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                let bot = self.effective_scroll_bottom() + self.scroll_offset;
                for _ in 0..n {
                    if self.cursor_row < self.lines.len() {
                        self.lines.remove(self.cursor_row);
                        if self.cursor_row < self.soft_wraps.len() {
                            self.soft_wraps.remove(self.cursor_row);
                        }
                    }
                    while self.lines.len() <= bot {
                        self.lines.push(Vec::new());
                        self.soft_wraps.push(false);
                    }
                    self.lines.insert(bot, Vec::new());
                    self.soft_wraps.insert(bot, false);
                }
                self.cursor_col = 0;
            }
            '@' => {
                // Insert Characters (ICH)
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                self.ensure_line(self.cursor_row);
                let blank = Cell::blank(self.current_fg, 0);
                let line = &mut self.lines[self.cursor_row];
                for _ in 0..n {
                    if self.cursor_col < line.len() {
                        line.insert(self.cursor_col, blank);
                    }
                }
                line.truncate(self.cols);
            }
            'P' => {
                // Delete Characters (DCH)
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                self.ensure_line(self.cursor_row);
                let line = &mut self.lines[self.cursor_row];
                for _ in 0..n {
                    if self.cursor_col < line.len() {
                        line.remove(self.cursor_col);
                    }
                }
            }
            'X' => {
                // Erase Characters (ECH)
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                self.ensure_line(self.cursor_row);
                let blank = Cell::blank(self.current_fg, 0);
                let line = &mut self.lines[self.cursor_row];
                for i in 0..n {
                    let col = self.cursor_col + i;
                    if col < line.len() {
                        line[col] = blank;
                    }
                }
            }
            'S' => {
                // Scroll Up
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                for _ in 0..n {
                    self.scroll_region_up();
                }
            }
            'T' => {
                // Scroll Down
                let n = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize
                } else {
                    1
                };
                for _ in 0..n {
                    self.scroll_region_down();
                }
            }
            'r' => {
                // DECSTBM — Set Scrolling Region
                let top = if num_count > 0 && nums[0] > 0 {
                    nums[0] as usize - 1
                } else {
                    0
                };
                let bot = if num_count > 1 && nums[1] > 0 {
                    nums[1] as usize - 1
                } else {
                    0
                };
                self.scroll_top = top;
                self.scroll_bottom = bot;
                // Move cursor to home
                self.cursor_row = self.scroll_offset;
                self.cursor_col = 0;
            }
            'm' => {
                // SGR (Select Graphic Rendition) — full color + attribute support
                if num_count == 0 || (num_count == 1 && nums[0] == 0) {
                    self.current_fg = COLOR_FG;
                    self.current_bg = 0;
                    self.current_attr = 0;
                } else {
                    let mut idx = 0;
                    while idx < num_count {
                        match nums[idx] {
                            0 => {
                                self.current_fg = COLOR_FG;
                                self.current_bg = 0;
                                self.current_attr = 0;
                            }
                            1 => {
                                self.current_attr |= ATTR_BOLD;
                            }
                            3 => {
                                self.current_attr |= ATTR_ITALIC;
                            }
                            4 => {
                                self.current_attr |= ATTR_UNDERLINE;
                            }
                            5 => {
                                self.current_attr |= ATTR_BLINK;
                            }
                            7 => {
                                self.current_attr |= ATTR_REVERSE;
                            }
                            9 => {
                                self.current_attr |= ATTR_STRIKETHROUGH;
                            }
                            22 => {
                                self.current_attr &= !ATTR_BOLD;
                            }
                            23 => {
                                self.current_attr &= !ATTR_ITALIC;
                            }
                            24 => {
                                self.current_attr &= !ATTR_UNDERLINE;
                            }
                            25 => {
                                self.current_attr &= !ATTR_BLINK;
                            }
                            27 => {
                                self.current_attr &= !ATTR_REVERSE;
                            }
                            29 => {
                                self.current_attr &= !ATTR_STRIKETHROUGH;
                            }
                            // Foreground colors
                            30..=37 => {
                                let c = (nums[idx] - 30) as usize;
                                self.current_fg = if self.current_attr & ATTR_BOLD != 0 {
                                    bright[c]
                                } else {
                                    colors[c]
                                };
                            }
                            38 => {
                                // Extended foreground: 38;5;N (256-color) or 38;2;R;G;B (true-color)
                                if idx + 1 < num_count {
                                    if nums[idx + 1] == 5 && idx + 2 < num_count {
                                        self.current_fg =
                                            color_256(nums[idx + 2], &colors, &bright);
                                        idx += 2;
                                    } else if nums[idx + 1] == 2 && idx + 4 < num_count {
                                        let r = nums[idx + 2].min(255) as u8;
                                        let g = nums[idx + 3].min(255) as u8;
                                        let b = nums[idx + 4].min(255) as u8;
                                        self.current_fg = 0xFF000000
                                            | (r as u32) << 16
                                            | (g as u32) << 8
                                            | b as u32;
                                        idx += 4;
                                    }
                                }
                            }
                            39 => {
                                self.current_fg = COLOR_FG;
                            }
                            // Background colors
                            40..=47 => {
                                let c = (nums[idx] - 40) as usize;
                                self.current_bg = colors[c];
                            }
                            48 => {
                                // Extended background: 48;5;N or 48;2;R;G;B
                                if idx + 1 < num_count {
                                    if nums[idx + 1] == 5 && idx + 2 < num_count {
                                        self.current_bg =
                                            color_256(nums[idx + 2], &colors, &bright);
                                        idx += 2;
                                    } else if nums[idx + 1] == 2 && idx + 4 < num_count {
                                        let r = nums[idx + 2].min(255) as u8;
                                        let g = nums[idx + 3].min(255) as u8;
                                        let b = nums[idx + 4].min(255) as u8;
                                        self.current_bg = 0xFF000000
                                            | (r as u32) << 16
                                            | (g as u32) << 8
                                            | b as u32;
                                        idx += 4;
                                    }
                                }
                            }
                            49 => {
                                self.current_bg = 0;
                            }
                            // Bright foreground
                            90..=97 => {
                                self.current_fg = bright[(nums[idx] - 90) as usize];
                            }
                            // Bright background
                            100..=107 => {
                                self.current_bg = bright[(nums[idx] - 100) as usize];
                            }
                            _ => {}
                        }
                        idx += 1;
                    }
                }
            }
            'n' => {
                // Device Status Report: alive, or where the cursor is.
                match self.parse_csi_params().0.first() {
                    Some(5) => self.replies.extend_from_slice(b"\x1b[0n"),
                    Some(6) => {
                        let top = self.lines.len().saturating_sub(self.visible_rows);
                        let row = self.cursor_row.saturating_sub(top) + 1;
                        let place = alloc::format!("\x1b[{};{}R", row, self.cursor_col + 1);
                        self.replies.extend_from_slice(place.as_bytes());
                    }
                    _ => {}
                }
            }
            'c' => {
                // Device Attributes: a VT100 with advanced video.
                self.replies.extend_from_slice(b"\x1b[?1;2c");
            }
            't' => {
                // Window operation 8: resize the text area to rows and columns.
                if let [8, rows @ 1..=200, cols @ 1..=400] = nums[..num_count] {
                    self.wanted_size = Some((cols as usize, rows as usize));
                }
            }
            's' => self.save_cursor(),
            'u' => self.restore_cursor(),
            'h' | 'l' => {
                // Set/Reset Mode (non-DEC) — ignore most
            }
            _ => {} // Unknown CSI command, ignore
        }
    }

    /// Dispatch DEC private mode sequences (CSI ? ... h/l).
    pub fn dispatch_dec_private(&mut self, cmd: char) {
        if !matches!(cmd, 'h' | 'l') {
            return;
        }
        let (nums, num_count) = self.parse_csi_params();
        let set = cmd == 'h'; // h=set, l=reset

        for i in 0..num_count {
            match nums[i] {
                25 => {
                    // DECTCEM — cursor visibility
                    self.cursor_visible = set;
                }
                1049 => {
                    // Alternate screen buffer + save/restore cursor
                    if set {
                        self.enter_alt_screen();
                    } else {
                        self.leave_alt_screen();
                    }
                }
                1047 | 47 => {
                    // Alternate screen buffer (without cursor save)
                    if set {
                        self.enter_alt_screen();
                    } else {
                        self.leave_alt_screen();
                    }
                }
                1000 => {
                    // Mouse tracking (basic)
                    self.mouse_mode = if set { 1000 } else { 0 };
                }
                1002 => {
                    // Mouse tracking (button events)
                    self.mouse_mode = if set { 1002 } else { 0 };
                }
                1003 => {
                    // Mouse tracking (all events)
                    self.mouse_mode = if set { 1003 } else { 0 };
                }
                1006 => {
                    // SGR mouse mode
                    self.mouse_sgr = set;
                }
                2004 => {
                    // Bracketed paste mode
                    self.bracketed_paste = set;
                }
                7 => {
                    // DECAWM, including single-line progress bars after resizing.
                    self.auto_wrap = set;
                }
                1 => {
                    // DECCKM — cursor key mode
                    self.app_cursor = set;
                }
                12 => {
                    // Blinking cursor — ignore
                }
                _ => {} // Unknown DEC private mode
            }
        }
    }

    /// Dispatch OSC (Operating System Command) sequence.
    pub fn dispatch_osc(&mut self) {
        // OSC format: "code;data"
        let buf = &self.osc_buf;
        // Half a link or half a text is worse than none.
        if buf.is_empty() || buf.len() >= MAX_OSC {
            return;
        }
        // Find the semicolon separator
        let mut sep = 0;
        for i in 0..buf.len() {
            if buf[i] == b';' {
                sep = i;
                break;
            }
        }
        if sep == 0 {
            return;
        }
        let Some(cmd_num) = core::str::from_utf8(&buf[..sep])
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
        else {
            return;
        };
        let data = &buf[sep + 1..];
        match cmd_num {
            0 | 1 | 2 | 9 if self.child_output => self.activity.osc(cmd_num, data),
            8 => {
                // OSC 8 — Hyperlinks: \x1B]8;params;url\x07
                // data format: "params;url"
                // If url is empty, close the hyperlink
                if let Ok(data_str) = core::str::from_utf8(data) {
                    // Find the semicolon between params and url
                    if let Some(semi) = data_str.find(';') {
                        let url = &data_str[semi + 1..];
                        if url.is_empty() {
                            // Close hyperlink
                            self.current_link_id = 0;
                        } else {
                            // Open hyperlink — add URL to table
                            if self.hyperlinks.is_empty() {
                                self.hyperlinks.push(String::new()); // index 0 = no link
                            }
                            let id = self.hyperlinks.len() as u16;
                            self.hyperlinks.push(String::from(url));
                            self.current_link_id = id;
                        }
                    } else if data_str.is_empty() {
                        self.current_link_id = 0;
                    }
                }
            }
            // Only copying. A program that asks for the clipboard ("?") gets no
            // answer, because it could read what the user copied elsewhere.
            52 => {
                let text = data.iter().position(|&b| b == b';').map(|i| &data[i + 1..]);
                if let Some(text) = text.and_then(decode_base64).and_then(|t| String::from_utf8(t).ok()) {
                    if !text.is_empty() {
                        self.copied = Some(text);
                    }
                }
            }
            _ => {} // Unknown OSC
        }
    }

    /// Get the URL for a given link_id, if any.
    pub fn get_hyperlink(&self, link_id: u16) -> Option<&str> {
        if link_id == 0 {
            return None;
        }
        self.hyperlinks.get(link_id as usize).map(|s| s.as_str())
    }

    /// What a program receives when the user pastes. Programs that ask for it
    /// get marks around the text, which the text itself cannot end.
    pub fn paste(&self, text: &str) -> Vec<u8> {
        if !self.bracketed_paste {
            return text.as_bytes().to_vec();
        }
        let text = text.replace("\r\n", "\n").replace('\n', "\r").replace('\x1b', "");
        [b"\x1b[200~", text.as_bytes(), b"\x1b[201~"].concat()
    }

    /// Handle partial UTF-8 and machine records across arbitrary pipe reads.
    /// A nonmatching prefix is flushed immediately, including prompts without LF.
    pub fn child_bytes(&mut self, bytes: &[u8], filter: bool) {
        let mut output = Vec::new();
        if filter {
            for &byte in bytes {
                if self.passthrough {
                    output.push(byte);
                } else {
                    self.record.push(byte);
                    if byte == b'\n' {
                        if !self.activity.record(&self.record) {
                            output.append(&mut self.record);
                        }
                        self.record.clear();
                    } else if self.record.len() > 96
                        || (!b"LXE-PROGRESS ".starts_with(&self.record)
                            && !self.record.starts_with(b"LXE-PROGRESS "))
                    {
                        output.append(&mut self.record);
                        self.passthrough = true;
                    }
                }
                if byte == b'\n' {
                    self.passthrough = false;
                }
            }
        }
        let bytes = if filter { output.as_slice() } else { bytes };
        self.current_fg = COLOR_FG;
        self.child_output = true;
        self.feed(bytes);
        self.child_output = false;
    }

    /// Output of a program. A character may be split between two calls.
    pub fn feed(&mut self, bytes: &[u8]) {
        let mut tail = core::mem::take(&mut self.utf8_tail);
        let mut data = if tail.is_empty() {
            bytes
        } else {
            tail.extend_from_slice(bytes);
            &tail
        };
        while !data.is_empty() {
            match core::str::from_utf8(data) {
                Ok(s) => {
                    self.write_str(s);
                    break;
                }
                Err(e) => {
                    let (valid, rest) = data.split_at(e.valid_up_to());
                    if let Ok(s) = core::str::from_utf8(valid) {
                        self.write_str(s);
                    }
                    if let Some(n) = e.error_len() {
                        self.write_char('�');
                        data = &rest[n..];
                    } else {
                        self.utf8_tail.extend_from_slice(rest);
                        break;
                    }
                }
            }
        }
    }

    pub fn finish_child(&mut self, failed: bool, now: u32) {
        let record = core::mem::take(&mut self.record);
        self.child_bytes(&record, false);
        if !self.utf8_tail.is_empty() {
            self.write_char('�');
            self.utf8_tail.clear();
        }
        self.passthrough = false;
        self.ansi_state = 0;
        self.auto_wrap = true;
        self.activity.finish(failed, now);
    }

    pub fn write_str(&mut self, s: &str) {
        for ch in s.chars() {
            self.write_char(ch);
        }
    }

    pub fn backspace(&mut self) {
        if self.cursor_col > 0 {
            self.cursor_col -= 1;
            if self.cursor_row < self.lines.len() {
                let line = &mut self.lines[self.cursor_row];
                if self.cursor_col < line.len() {
                    line.remove(self.cursor_col);
                }
            }
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.lines.push(Vec::new());
        self.soft_wraps.clear();
        self.soft_wraps.push(false);
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.scroll_offset = 0;
    }

    pub fn scroll_up(&mut self, lines: usize) {
        self.scroll_offset = self.scroll_offset.saturating_sub(lines);
    }

    pub fn scroll_down(&mut self, lines: usize) {
        let max_offset = self.lines.len().saturating_sub(self.visible_rows);
        self.scroll_offset = (self.scroll_offset + lines).min(max_offset);
    }

    /// Clamp scroll_offset so cursor is visible and no blank space at bottom.
    pub fn clamp_scroll(&mut self) {
        // Ensure cursor is within visible window
        if self.cursor_row >= self.scroll_offset + self.visible_rows {
            self.scroll_offset = self.cursor_row.saturating_sub(self.visible_rows - 1);
        }
        // Don't scroll past content
        let max_offset = self.lines.len().saturating_sub(self.visible_rows);
        if self.scroll_offset > max_offset {
            self.scroll_offset = max_offset;
        }
    }
}

/// Longest control string, enough for 64 KiB of copied text
const MAX_OSC: usize = 90 * 1024;

fn decode_base64(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 2);
    let (mut bits, mut count) = (0u32, 0);
    for &c in text {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(parts: &[&[u8]]) -> TerminalBuffer {
        let mut t = TerminalBuffer::new(20, 5, || ([1, 2, 3, 4, 5, 6, 7, 8], [9; 8]));
        for part in parts {
            t.feed(part);
        }
        t
    }

    fn line(t: &TerminalBuffer, row: usize) -> String {
        t.lines[row].iter().map(|c| c.ch).collect()
    }

    #[test]
    fn colours_and_characters_survive_split_output() {
        let text = "\x1b[31mGrüße\x1b[0m ok".as_bytes();
        for at in 0..=text.len() {
            let t = screen(&[&text[..at], &text[at..]]);
            assert_eq!(line(&t, 0), "Grüße ok");
            assert_eq!((t.lines[0][0].fg, t.lines[0][4].fg, t.lines[0][6].fg), (2, 2, COLOR_FG));
        }
    }

    #[test]
    fn programs_copy_but_do_not_read_the_clipboard() {
        let copied = |bytes: &[u8]| {
            let mut t = screen(&[]);
            t.child_bytes(bytes, false);
            (t.copied.take(), t.replies.len(), line(&t, 0).trim_end().to_string())
        };
        assert_eq!(copied(b"\x1b]52;c;R3LDvMOfZQ==\x07a"), (Some("Grüße".into()), 0, "a".into()));
        assert_eq!(copied(b"\x1b]52;;aGk\x1b\\a"), (Some("hi".into()), 0, "a".into()));
        for wrong in [&b"\x1b]52;c;?\x07a"[..], b"\x1b]52;c;a*b=\x07a", b"\x1b]52;c;\x07a", b"\x1b]52\x07a", b"\x1b]52;c;/w==\x07a"] {
            assert_eq!(copied(wrong), (None, 0, "a".into()));
        }
        let long = |n: usize| [b"\x1b]52;c;", "QUFB".repeat(n).as_bytes(), b"\x07a"].concat();
        assert_eq!(copied(&long(10_000)).0.map(|t| t.len()), Some(30_000));
        assert_eq!(copied(&long(MAX_OSC)), (None, 0, "a".into()));
    }

    #[test]
    fn long_links_stay_complete() {
        let url = "https://example.org/?q=".to_string() + &"x".repeat(900);
        let t = screen(&[format!("\x1b]8;;{url}\x07a\x1b]8;;\x07").as_bytes()]);
        assert_eq!(t.get_hyperlink(t.lines[0][0].link_id), Some(url.as_str()));
    }

    #[test]
    fn pasted_text_cannot_end_the_paste() {
        let mut t = screen(&[]);
        assert_eq!(t.paste("a\nb"), b"a\nb");
        t.feed(b"\x1b[?2004h");
        assert_eq!(t.paste("a\r\nb\x1b[201~c"), b"\x1b[200~a\rb[201~c\x1b[201~");
    }

    #[test]
    fn programs_get_answers() {
        let t = screen(&[b"ab\r\ncd\x1b[6n\x1b[5n\x1b[c\x1b[?1h"]);
        assert_eq!(t.replies, b"\x1b[2;3R\x1b[0n\x1b[?1;2c");
        assert!(t.app_cursor);
    }

    #[test]
    fn full_screen_programs_give_the_screen_back() {
        let mut t = screen(&[b"before\x1b[?1049h\x1b[2J\x1b[Hinside"]);
        assert_eq!(line(&t, t.cursor_row).trim_end(), "inside");
        t.feed(b"\x1b[?1049l");
        assert_eq!(line(&t, 0), "before");
    }

    #[test]
    fn a_full_line_wraps_with_the_next_character() {
        let full = "x".repeat(20);
        let t = screen(&[full.as_bytes(), b"\r\nnext"]);
        assert_eq!((line(&t, 0), line(&t, 1), t.lines.len()), (full.clone(), "next".into(), 2));
        assert!(!t.soft_wraps[0]);
        let t = screen(&[full.as_bytes(), b"\x1b[0my"]);
        assert_eq!((line(&t, 1), t.soft_wraps[0]), ("y".into(), true));
        // The cursor is still in the last column.
        assert_eq!(screen(&[full.as_bytes(), b"\x1b[6n"]).replies, b"\x1b[1;20R");
        assert_eq!(line(&screen(&[full.as_bytes(), b"\x08ab"]), 0), "x".repeat(18) + "ab");
    }

    #[test]
    fn long_lines_scroll_the_screen() {
        for alt in ["", "\x1b[?1049h"] {
            let t = screen(&[alt.as_bytes(), "0123456789".repeat(11).as_bytes(), b"end"]);
            assert_eq!(line(&t, t.cursor_row).trim_end(), "0123456789end");
            assert_eq!(t.cursor_row, t.scroll_offset + 4);
        }
    }

    #[test]
    fn the_cursor_is_saved_and_restored() {
        // How Claude Code leaves the terminal, with the region reset last.
        let end = b"\x1b[?25h\x1b(B\x0f\x1b[0m\x1b[?1016l\x1b[>4m\x1b[?1004l\x1b[<u\x1b7\x1b[r\x1b8";
        let t = screen(&[b"one\r\ntwo\r\n", end, b"$"]);
        assert_eq!((line(&t, 0), line(&t, 1), line(&t, 2)), ("one".into(), "two".into(), "$".into()));
        let t = screen(&[b"a\r\nb\r\nc\r\nd\r\ne\r\nf\x1b[s\x1b[H\x1b[31m\x1b[ug"]);
        assert_eq!(line(&t, 5), "fg");
    }

    #[test]
    fn unknown_sequences_leave_no_text() {
        let t = screen(&[b"a\x1b[>1u\x1b[=5;1u\x1b[2 q\x1b[?2026$p\x1b[>0q\x1bP+q544e\x1b\\\x1b_x\x1b\\\x1b[4:3mb"]);
        assert_eq!(line(&t, 0), "ab");
        let mut t = screen(&[b"\x1b[?2004h\x1b[?2004$p\x1b[?2004u"]);
        assert!(t.bracketed_paste);
        t.feed(b"\x1b[38:2::1:2:3mx\x1b[38;2;1;2;3my");
        assert_eq!((t.lines[0][0].fg, t.lines[0][1].fg), (0xFF010203, 0xFF010203));
    }
}
