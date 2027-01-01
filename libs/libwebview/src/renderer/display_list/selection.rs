// Text selection: geometric mapping between document points and the glyph
// runs of the display list. A selection is stored as two document-space
// points (anchor and focus), so it stays valid when the list is rebuilt.

/// Selection highlight (translucent so glyphs and backgrounds stay legible).
const SELECTION_COLOR: u32 = 0x804A90E2;

/// Two document-space points; `anchor` is where the drag started.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct TextSelection {
    pub(crate) ax: i32,
    pub(crate) ay: i32,
    pub(crate) fx: i32,
    pub(crate) fy: i32,
}

impl TextSelection {
    pub(crate) fn is_empty(&self) -> bool {
        self.ax == self.fx && self.ay == self.fy
    }

    /// Points ordered in reading order: (start, end).
    fn ordered(&self) -> ((i32, i32), (i32, i32)) {
        let a = (self.ax, self.ay);
        let f = (self.fx, self.fy);
        // A text line is a horizontal band; compare by band first.
        if f.1 < a.1 || (f.1 == a.1 && f.0 < a.0) { (f, a) } else { (a, f) }
    }

    pub(crate) fn y_extent(&self) -> (i32, i32) {
        (self.ay.min(self.fy), self.ay.max(self.fy))
    }
}

/// Which side of the selection a point constrains.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    Start,
    End,
}

impl DisplayList {
    /// Width of the first `chars` characters of a text run in document pixels.
    pub(crate) fn run_prefix_width(kind: &DrawKind, text: &str, byte_end: usize) -> i32 {
        let DrawKind::Text { font_id, font_size, scale_x_percent, letter_spacing, .. } = kind else { return 0 };
        let prefix = &text[..byte_end];
        let extent = crate::layout::letter_spacing_extent(*letter_spacing, prefix);
        if crate::is_ahem_font_id(*font_id) {
            return prefix.chars().count() as i32 * font_size.px().max(1) + extent;
        }
        let shaped = match kind {
            DrawKind::Text { visual: Some(v), .. } if v.paint.is_some() => Some(v.measure_prefix(byte_end)),
            _ => None,
        };
        let (w, _) = libfont_client::measure(*font_id, font_size.face(), shaped.as_deref().unwrap_or(prefix));
        let mut w = w as i32;
        if *scale_x_percent != 100 {
            w = w * *scale_x_percent / 100;
        }
        w + extent
    }

    /// Byte offset in `text` of the character boundary nearest to `rel_x`.
    fn run_offset_at(cmd: &DrawCmd, text: &str, rel_x: i32) -> usize {
        if rel_x <= 0 || text.is_empty() {
            return 0;
        }
        if rel_x >= cmd.src_w {
            return text.len();
        }
        let bounds: Vec<usize> = text
            .char_indices()
            .map(|(i, _)| i)
            .chain(core::iter::once(text.len()))
            .collect();
        // Largest boundary whose prefix still ends before the point.
        let (mut lo, mut hi) = (0usize, bounds.len() - 1);
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            if Self::run_prefix_width(&cmd.kind, text, bounds[mid]) <= rel_x {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        if lo + 1 < bounds.len() {
            let left = Self::run_prefix_width(&cmd.kind, text, bounds[lo]);
            let right = Self::run_prefix_width(&cmd.kind, text, bounds[lo + 1]);
            if rel_x - left > right - rel_x {
                return bounds[lo + 1];
            }
        }
        bounds[lo]
    }

    /// Byte offset in this run that `point` maps to for the given edge.
    /// Returns `None` when the run lies entirely outside the selection on
    /// that side (before the start / after the end).
    fn run_edge_offset(cmd: &DrawCmd, text: &str, point: (i32, i32), edge: Edge, rtl: bool) -> Option<usize> {
        let top = cmd.src_y;
        let bottom = cmd.src_y + cmd.src_h;
        if point.1 < top {
            // Point is above the run: run follows the start / is past the end.
            return match edge {
                Edge::Start => Some(if rtl { text.len() } else { 0 }),
                Edge::End => None,
            };
        }
        if point.1 >= bottom {
            return match edge {
                Edge::Start => None,
                Edge::End => Some(if rtl { 0 } else { text.len() }),
            };
        }
        Some(Self::run_offset_at(cmd, text, point.0 - cmd.src_x))
    }

    /// Selected byte range of a text command, if any.
    fn selected_range(cmd: &DrawCmd, sel: &TextSelection) -> Option<(usize, usize)> {
        let DrawKind::Text { text: logical, visual, rtl, .. } = &cmd.kind else { return None };
        let text = super::bidi::shown(logical, visual.as_deref());
        if cmd.rotation.is_some() || text.is_empty() || cmd.src_h <= 0 {
            return None;
        }
        let (start, end) = sel.ordered();
        // On a line crossed by the selection, continue to the paragraph's
        // inline end and resume at its inline start. Painting and copying
        // both need increasing visual offsets, including for a reverse drag.
        let s = Self::run_edge_offset(cmd, text, start, Edge::Start, *rtl)?;
        let e = Self::run_edge_offset(cmd, text, end, Edge::End, *rtl)?;
        (s != e).then_some((s.min(e), s.max(e)))
    }

    /// Paint the selection highlight beneath a text command.
    fn paint_selection_highlight(
        &self,
        logical_cmd: &DrawCmd,
        cmd: &DrawCmd,
        buf: *mut u32,
        stride: u32,
        buf_h: u32,
        tile_y_start: i32,
        clip: (i32, i32, i32, i32),
    ) {
        let Some(sel) = self.selection.as_ref() else { return };
        let Some((s, e)) = Self::selected_range(logical_cmd, sel) else { return };
        let DrawKind::Text { text: logical, visual, .. } = &cmd.kind else { return };
        let text = super::bidi::shown(logical, visual.as_deref());
        let x0 = cmd.src_x + Self::run_prefix_width(&cmd.kind, text, s);
        let x1 = cmd.src_x + Self::run_prefix_width(&cmd.kind, text, e);
        // Intersect with the command clip (already in tile coordinates).
        let (cx, cy, cw, ch) = clip;
        let rx0 = x0.max(cx);
        let rx1 = x1.min(cx + cw);
        let ry0 = (cmd.src_y - tile_y_start).max(cy);
        let ry1 = (cmd.src_y + cmd.src_h - tile_y_start).min(cy + ch);
        if rx1 > rx0 && ry1 > ry0 {
            super::raster::fill_rect_buf(buf, stride, buf_h, rx0, ry0, rx1 - rx0, ry1 - ry0, SELECTION_COLOR);
        }
    }

    /// Selected text in reading order. Runs on the same line are joined
    /// directly (with a space across a visible gap), lines with `\n`.
    pub(crate) fn selected_text(&self, sel: &TextSelection) -> String {
        // (line top, left x, right x, text)
        let mut runs: Vec<(i32, i32, i32, String)> = Vec::new();
        for cmd in &self.cmds {
            let Some((s, e)) = Self::selected_range(cmd, sel) else { continue };
            let DrawKind::Text { text: logical, visual, logical_dx, .. } = &cmd.kind else { continue };
            let text = super::bidi::shown(logical, visual.as_deref());
            // Restore pre-reorder positions for copying and gap detection.
            let left = cmd.src_x + *logical_dx;
            let right = left + cmd.src_w;
            let selected = visual.as_ref().map_or_else(
                || String::from(&text[s..e]), |v| v.copy(logical, s, e),
            );
            runs.push((cmd.src_y, left, right, selected));
        }
        runs.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut out = String::new();
        let mut prev: Option<(i32, i32)> = None; // (y, right x)
        for (y, left, right, text) in &runs {
            match prev {
                Some((py, pr)) if (y - py).abs() < 6 => {
                    if *left > pr + 2 && !out.ends_with(' ') && !text.starts_with(' ') {
                        out.push(' ');
                    }
                }
                Some(_) => {
                    while out.ends_with(' ') {
                        out.pop();
                    }
                    out.push('\n');
                }
                None => {}
            }
            out.push_str(text);
            prev = Some((*y, *right));
        }
        out
    }

    /// Text and place of the run at the start of the selection.
    pub(crate) fn first_selected(&self, sel: &TextSelection) -> Option<(&str, i32, i32)> {
        let runs = self.cmds.iter().filter(|cmd| Self::selected_range(cmd, sel).is_some());
        let first = runs.min_by_key(|cmd| (cmd.src_y, cmd.src_x))?;
        let DrawKind::Text { text, .. } = &first.kind else { return None };
        Some((text, first.src_x, first.src_y))
    }

    /// Where runs with this text are.
    pub(crate) fn places_of(&self, wanted: &str) -> Vec<(i32, i32)> {
        let is_wanted = |cmd: &&DrawCmd| matches!(&cmd.kind, DrawKind::Text { text, .. } if **text == *wanted);
        self.cmds.iter().filter(is_wanted).map(|cmd| (cmd.src_x, cmd.src_y)).collect()
    }

    /// Topmost text run under the point.
    fn run_at(&self, x: i32, y: i32) -> Option<&DrawCmd> {
        self.cmds.iter().rev().find(|c| {
            matches!(&c.kind, DrawKind::Text { text, .. } if !text.is_empty())
                && c.rotation.is_none()
                && y >= c.src_y
                && y < c.src_y + c.src_h
                && x >= c.src_x
                && x <= c.src_x + c.src_w
        })
    }

    /// Selection covering the word under the point.
    pub(crate) fn word_selection_at(&self, x: i32, y: i32) -> Option<TextSelection> {
        let cmd = self.run_at(x, y)?;
        let DrawKind::Text { text: logical, visual, .. } = &cmd.kind else { return None };
        let text = super::bidi::shown(logical, visual.as_deref());
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let off = Self::run_offset_at(cmd, text, x - cmd.src_x);
        let before: Vec<(usize, char)> = text[..off].char_indices().collect();
        let mut start = off;
        for &(i, c) in before.iter().rev() {
            if is_word(c) { start = i } else { break }
        }
        let mut end = off;
        for (i, c) in text[off..].char_indices() {
            if is_word(c) { end = off + i + c.len_utf8() } else { break }
        }
        if start == end {
            // On whitespace/punctuation: select just that character.
            let c = text[off..].chars().next().or_else(|| text[..off].chars().next_back())?;
            if off < text.len() { end = off + c.len_utf8() } else { start = off - c.len_utf8() }
        }
        let mid = cmd.src_y + cmd.src_h / 2;
        Some(TextSelection {
            ax: cmd.src_x + Self::run_prefix_width(&cmd.kind, text, start),
            ay: mid,
            fx: cmd.src_x + Self::run_prefix_width(&cmd.kind, text, end),
            fy: mid,
        })
    }

    /// Selection covering the whole text line under the point.
    pub(crate) fn line_selection_at(&self, x: i32, y: i32) -> Option<TextSelection> {
        let hit = self.run_at(x, y)?;
        let mid = hit.src_y + hit.src_h / 2;
        let mut lo = i32::MAX;
        let mut hi = i32::MIN;
        for c in &self.cmds {
            if matches!(&c.kind, DrawKind::Text { text, .. } if !text.is_empty())
                && c.rotation.is_none()
                && mid >= c.src_y
                && mid < c.src_y + c.src_h
            {
                lo = lo.min(c.src_x);
                hi = hi.max(c.src_x + c.src_w);
            }
        }
        (lo < hi).then_some(TextSelection { ax: lo - 1, ay: mid, fx: hi + 1, fy: mid })
    }
}

#[cfg(test)]
mod direction_tests {
    use super::{DisplayList, DrawKind, TextSelection};

    #[test]
    fn multiline_selection_follows_inline_edges_in_both_directions() {
        for (dir, first, last, start, end, expected) in [
            ("rtl", "אבג", "דהו", 2, 1, "בג\nדה"),
            ("ltr", "abc", "def", 1, 2, "bc\nde"),
            // One glyph per run, so no reordered string is needed.
            ("rtl", "א", "ב", 1, 0, "א\nב"),
        ] {
            let mut page = crate::WebView::new_headless(400, 200);
            page.set_html_no_js(&alloc::format!(
                "<body style='margin:0'><div dir={dir}>{first}<br>{last}</div></body>"
            ));
            let mut list = DisplayList::new();
            list.rebuild(page.layout_root_ref().unwrap(), None);
            let point = |line: &str, chars: usize| {
                list.cmds.iter().find_map(|cmd| {
                    let DrawKind::Text { text, visual, .. } = &cmd.kind else { return None };
                    if text != line { return None }
                    let shown = super::super::bidi::shown(text, visual.as_deref());
                    let at = shown.char_indices().nth(chars).map_or(shown.len(), |(i, _)| i);
                    let x = cmd.src_x + DisplayList::run_prefix_width(&cmd.kind, shown, at);
                    Some((x, cmd.src_y + cmd.src_h / 2))
                }).unwrap()
            };
            let (ax, ay) = point(first, start);
            let (fx, fy) = point(last, end);
            assert!(ay < fy);
            assert_eq!(list.selected_text(&TextSelection { ax, ay, fx, fy }), expected);
            let reverse = TextSelection { ax: fx, ay: fy, fx: ax, fy: ay };
            assert_eq!(list.selected_text(&reverse), expected);
        }
    }
}
