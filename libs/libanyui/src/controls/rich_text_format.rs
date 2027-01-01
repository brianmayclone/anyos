//! Formats the selection of the `RichTextEditor` and tells its formatting.

use super::rich_text_doc::*;
use super::rich_text_editor::*;

/// One level of indent of a document in twips.
pub(super) const STEP: i32 = 720;

fn set_flag(st: &mut Style, flag: u8, on: bool) {
    if on {
        st.flags |= flag;
    } else {
        st.flags &= !flag;
    }
}

fn words(text: &[char]) -> usize {
    let mut count = 0;
    let mut inside = false;
    for letter in text {
        // Hyphens and apostrophes hold a word together.
        let part = letter.is_alphanumeric() || inside && matches!(*letter, '-' | '\'' | '\u{2019}' | '\u{ad}');
        count += (part && !inside) as usize;
        inside = part;
    }
    count
}

impl RichTextEditor {
    pub(super) fn para_span(&self) -> (usize, usize) {
        let (a, b) = self.sel_range();
        let pa = self.doc.para_index(a);
        let mut pb = self.doc.para_index(b);
        if b > a && b > 0 && self.doc.chars[b - 1] == '\n' && pb > pa {
            pb -= 1;
        }
        (pa, pb)
    }

    pub(crate) fn set_prop(&mut self, prop: u32, val: u32) {
        match prop {
            PROP_BOLD | PROP_ITALIC | PROP_UNDERLINE | PROP_STRIKE | PROP_COLOR | PROP_SIZE
            | PROP_FONT | PROP_BACKGROUND | PROP_HALF_POINTS | PROP_SUPER | PROP_SUB => {
                if self.plain {
                    return;
                }
                self.snapshot(EditKind::None);
                let apply = |st: &mut Style| match prop {
                    PROP_BOLD => set_flag(st, F_BOLD, val != 0),
                    PROP_ITALIC => set_flag(st, F_ITALIC, val != 0),
                    PROP_UNDERLINE => set_flag(st, F_UNDER, val != 0),
                    PROP_STRIKE => set_flag(st, F_STRIKE, val != 0),
                    PROP_COLOR => st.color = val,
                    PROP_SIZE => {
                        st.size = val.min(200) as u8;
                        st.half_points = 0;
                    }
                    PROP_BACKGROUND => st.back = val,
                    PROP_HALF_POINTS => st.half_points = val.min(3276) as u16,
                    PROP_SUPER | PROP_SUB => {
                        set_flag(st, F_SUPER, prop == PROP_SUPER && val != 0);
                        set_flag(st, F_SUB, prop == PROP_SUB && val != 0);
                    }
                    _ => st.font = if val == 1 { FONT_MONO } else { FONT_SANS },
                };
                if self.has_selection() {
                    let (a, b) = self.sel_range();
                    for st in &mut self.doc.styles[a..b] {
                        apply(st);
                    }
                }
                apply(&mut self.cur_style);
                // Newline styles define the height of empty paragraphs.
                self.touch();
                self.ensure_cursor_visible();
            }
            PROP_ALIGN | PROP_LIST | PROP_QUOTE | PROP_INDENT | PROP_LINE | PROP_BEFORE | PROP_AFTER => {
                if self.plain {
                    return;
                }
                self.snapshot(EditKind::None);
                let (pa, pb) = self.para_span();
                for pi in pa..=pb.min(self.doc.paras.len() - 1) {
                    let p = &mut self.doc.paras[pi];
                    match prop {
                        PROP_ALIGN => p.align = val.min(3) as u8,
                        PROP_LIST if val == 0 => p.leave_list(),
                        PROP_LIST => {
                            if p.list == 0 {
                                // The item gets its own measures.
                                p.left = 0;
                                p.first = 0;
                            }
                            p.list = val.min(MARKERS.len() as u32) as u8;
                            p.list_id = 0;
                        }
                        PROP_LINE => {
                            p.line = val.min(2400) as i32;
                            p.line_factor = true;
                        }
                        PROP_BEFORE => p.before = val.min(31680) as i32,
                        PROP_AFTER => p.after = val.min(31680) as i32,
                        PROP_QUOTE => p.quote = val.min(6) as u8,
                        _ => {
                            let level = val.min(6) as u8;
                            if p.list == 0 && self.document {
                                p.left = level as i32 * STEP;
                            } else {
                                if p.list != 0 && p.left > 0 {
                                    p.left = (p.left + (level as i32 - p.indent as i32) * STEP).max(0);
                                }
                                p.indent = level;
                            }
                        }
                    }
                }
                self.touch();
                self.ensure_cursor_visible();
            }
            PROP_DOCUMENT => {
                self.document = val != 0;
                self.plain = val == 2;
                self.touch();
            }
            _ => {}
        }
    }

    pub(crate) fn get_prop(&self, prop: u32) -> i32 {
        match prop {
            PROP_BOLD | PROP_ITALIC | PROP_UNDERLINE | PROP_STRIKE | PROP_SUPER | PROP_SUB => {
                let flag = match prop {
                    PROP_BOLD => F_BOLD,
                    PROP_ITALIC => F_ITALIC,
                    PROP_UNDERLINE => F_UNDER,
                    PROP_SUPER => F_SUPER,
                    PROP_SUB => F_SUB,
                    _ => F_STRIKE,
                };
                if self.has_selection() {
                    let (a, b) = self.sel_range();
                    let all = self.doc.styles[a..b]
                        .iter()
                        .zip(self.doc.chars[a..b].iter())
                        .filter(|(_, c)| **c != '\n')
                        .all(|(s, _)| s.flags & flag != 0);
                    all as i32
                } else {
                    (self.cur_style.flags & flag != 0) as i32
                }
            }
            PROP_COLOR => self.probe_style().color as i32,
            PROP_SIZE => match self.probe_style() {
                Style { half_points: 0, size: 0, .. } => self.base_size() as i32,
                Style { half_points: 0, size, .. } => size as i32,
                Style { half_points, .. } => half_points as i32 * 2 / 3,
            },
            PROP_HALF_POINTS => match self.probe_style() {
                Style { half_points: 0, size: 0, .. } => self.base_size() as i32 * 3 / 2,
                Style { half_points: 0, size, .. } => size as i32 * 3 / 2,
                Style { half_points, .. } => half_points as i32,
            },
            PROP_BACKGROUND => self.probe_style().back as i32,
            PROP_DOCUMENT => self.document as i32 + self.plain as i32,
            PROP_IN_TABLE => self.in_table() as i32,
            PROP_VERSION => self.ver.get() as i32,
            PROP_WORDS | PROP_LETTERS => {
                let (a, b) = if self.has_selection() { self.sel_range() } else { (0, self.doc.chars.len()) };
                let text = &self.doc.chars[a..b];
                if prop == PROP_LETTERS {
                    return text.iter().filter(|c| !matches!(**c, '\n' | LINE_BREAK | OBJ_CHAR)).count() as i32;
                }
                words(text) as i32
            }
            PROP_FONT => self.probe_style().font as i32,
            PROP_ALIGN | PROP_LIST | PROP_QUOTE | PROP_INDENT | PROP_LINE | PROP_BEFORE | PROP_AFTER => {
                let (pa, _) = self.para_span();
                let p = self.doc.paras[pa.min(self.doc.paras.len() - 1)];
                match prop {
                    PROP_ALIGN => p.align as i32,
                    PROP_LIST => p.list as i32,
                    PROP_QUOTE => p.quote as i32,
                    PROP_LINE if p.line_factor => p.line,
                    PROP_LINE => 0,
                    PROP_BEFORE => p.before,
                    PROP_AFTER => p.after,
                    _ if p.list == 0 && self.document => (p.left + STEP / 2) / STEP + p.indent as i32,
                    _ => p.indent as i32,
                }
            }
            PROP_HEIGHT => {
                self.ensure_layout();
                let scale = crate::theme::scale_i32(100).max(1);
                (self.layout.borrow().content_h * 100 + scale - 1) / scale
            }
            _ => 0,
        }
    }

    pub(super) fn probe_style(&self) -> Style {
        if self.has_selection() {
            let (a, _) = self.sel_range();
            self.doc.styles[a]
        } else {
            self.cur_style
        }
    }

    /// The font of the selection, the usual one for an empty name.
    pub(crate) fn set_font_name(&mut self, name: &str) {
        if self.plain {
            return;
        }
        self.snapshot(EditKind::None);
        let font = self.doc.font_id(name);
        if self.has_selection() {
            let (a, b) = self.sel_range();
            for style in &mut self.doc.styles[a..b] {
                style.font = font;
            }
        }
        self.cur_style.font = font;
        self.touch();
        self.ensure_cursor_visible();
    }

    pub(crate) fn font_name(&self) -> &str {
        match self.doc.font_name(self.probe_style().font) {
            "" => "Inter",
            name => name,
        }
    }

    pub(crate) fn clear_format(&mut self) {
        self.snapshot(EditKind::None);
        if self.has_selection() {
            let (a, b) = self.sel_range();
            for st in &mut self.doc.styles[a..b] {
                *st = Style {
                    image: st.image,
                    object: st.object,
                    ..Style::DEFAULT
                };
            }
        }
        self.cur_style = Style::DEFAULT;
        let (pa, pb) = self.para_span();
        if self.has_selection() {
            for pi in pa..=pb.min(self.doc.paras.len() - 1) {
                let Para { sig, cell, .. } = self.doc.paras[pi];
                self.doc.paras[pi] = Para { sig, cell, ..Para::DEFAULT };
            }
        }
        self.touch();
    }
}
