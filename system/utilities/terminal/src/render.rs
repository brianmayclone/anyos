//! Draws the panes: text, cursor, marks, search results, scroll bars, borders.

use anyos_std::{String, format};
use libanyui_client as anyui;
use libterminal::*;

use crate::{app, redraw};
use crate::panes::{COLOR_PANE_ACTIVE_BORDER, COLOR_PANE_BORDER, PANE_BORDER, PaneNode, Rect};
use crate::search::SearchState;
use crate::selection::Selection;
use crate::state::TerminalApp;
use crate::style::{
    COLOR_SEARCH_BG, COLOR_SEARCH_CURRENT_BG, DEFAULT_CELL_H, DEFAULT_FONT_SIZE, FONT_ID_MONO,
    SCROLLBAR_MIN_THUMB_H, SCROLLBAR_THUMB_COLOR, SCROLLBAR_WIDTH, TEXT_PAD,
};

/// Keep the PTY grid, selection and profile in logical coordinates, but
/// rasterize glyphs, highlights and the caret at the actual display DPI.
struct TerminalSurface<'a> {
    canvas: &'a anyui::Canvas,
    scale: u32,
    pixels: *mut u32,
    stride: u32,
    height: u32,
}

impl<'a> TerminalSurface<'a> {
    fn begin(canvas: &'a anyui::Canvas, background: u32) -> Option<Self> {
        let (w, h) = canvas.get_size();
        if w == 0 || h == 0 { return None; }
        let mut scale = anyui::theme::get_scale_factor().clamp(100, 300);
        let width = anyui::dpi::scale_size(w, scale);
        let height = anyui::dpi::scale_size(h, scale);
        if (canvas.get_stride(), canvas.get_height()) != (width, height)
            && !canvas.set_pixel_size(width, height)
        {
            // Older AnyUI versions track the logical widget size.
            canvas.set_pixel_size(0, 0);
            scale = 100;
        }
        canvas.clear(background);
        let pixels = canvas.get_buffer();
        if pixels.is_null() { return None; }
        Some(Self { canvas, scale, pixels, stride: canvas.get_stride(), height: canvas.get_height() })
    }

    fn fill(&self, x: i32, y: i32, w: u16, h: u16, color: u32) {
        let (x, width) = anyui::dpi::clip(x, w as u32, self.stride, self.scale);
        let (y, height) = anyui::dpi::clip(y, h as u32, self.height, self.scale);
        if width == 0 || height == 0 { return; }
        for row in y as u32..y as u32 + height {
            let start = (row * self.stride + x as u32) as usize;
            // begin() obtains the buffer after the last resize. No layout or
            // resize occurs during this synchronous paint. Both axes are clipped.
            unsafe {
                core::slice::from_raw_parts_mut(self.pixels.add(start), width as usize).fill(color);
            }
        }
    }

    fn draw_text(&self, x: i32, y: i32, color: u32, font: u32, size: u16, text: &str) {
        self.canvas.draw_text(
            anyui::dpi::edge(x, self.scale), anyui::dpi::edge(y, self.scale),
            color, font, anyui::dpi::scale_size(size as u32, self.scale) as u16, text,
        );
    }
}

/// Check if a cell is a search match and return (is_match, is_current_match).
fn is_search_match(search: &SearchState, line_idx: usize, col: usize) -> (bool, bool) {
    if !search.active || search.matches.is_empty() {
        return (false, false);
    }
    for (i, &(row, start, end)) in search.matches.iter().enumerate() {
        if row == line_idx && col >= start && col < end {
            return (true, i == search.current_match);
        }
    }
    (false, false)
}

/// Detect if a position is part of a URL. Returns the URL bounds if found.
pub(crate) fn find_url_at(line: &[Cell], col: usize) -> Option<(usize, usize)> {
    // Simple URL detection: find http:// or https:// and extend to word boundary
    let line_str: String = line.iter().map(|c| c.ch).collect();
    let bytes = line_str.as_bytes();
    let len = bytes.len();
    let mut pos = 0;
    while pos < len {
        let rest = &bytes[pos..];
        let is_url = (rest.len() >= 7 && &rest[..7] == b"http://")
            || (rest.len() >= 8 && &rest[..8] == b"https://");
        if is_url {
            let start = pos;
            let mut end = pos;
            while end < len
                && bytes[end] > b' '
                && bytes[end] != b'"'
                && bytes[end] != b'\''
                && bytes[end] != b'>'
                && bytes[end] != b')'
            {
                end += 1;
            }
            // Strip trailing punctuation
            while end > start
                && (bytes[end - 1] == b'.' || bytes[end - 1] == b',' || bytes[end - 1] == b';')
            {
                end -= 1;
            }
            if col >= start && col < end {
                return Some((start, end));
            }
            pos = end;
        } else {
            pos += 1;
        }
    }
    None
}

static POINTER_INSIDE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Show or hide the scrollbars when the pointer enters or leaves.
pub(crate) fn set_pointer_inside(inside: bool) {
    if POINTER_INSIDE.swap(inside, core::sync::atomic::Ordering::Relaxed) != inside {
        redraw();
    }
}

/// Render a scrollbar on the right edge of a pane.
fn render_scrollbar(canvas: &TerminalSurface, buf: &TerminalBuffer, rect: Rect, background: u32) {
    let total_lines = buf.lines.len();
    if total_lines <= buf.visible_rows {
        // No scrollbar needed — all content fits
        // The strip still belongs to the terminal surface
        let track_x = (rect.x + rect.w).saturating_sub(SCROLLBAR_WIDTH as u16);
        canvas.fill(
            track_x as i32,
            rect.y as i32,
            SCROLLBAR_WIDTH as u16,
            rect.h,
            background,
        );
        return;
    }

    let track_x = (rect.x + rect.w).saturating_sub(SCROLLBAR_WIDTH as u16);
    let track_h = rect.h as u32;

    // Draw track background
    canvas.fill(
        track_x as i32,
        rect.y as i32,
        SCROLLBAR_WIDTH as u16,
        rect.h,
        background,
    );

    // Calculate thumb size and position
    let thumb_h = ((buf.visible_rows as u32 * track_h) / total_lines as u32)
        .max(SCROLLBAR_MIN_THUMB_H)
        .min(track_h);
    let scrollable = total_lines - buf.visible_rows;
    let thumb_y = if scrollable > 0 {
        (buf.scroll_offset as u32 * (track_h - thumb_h)) / scrollable as u32
    } else {
        0
    };

    // The thumb only shows while the pointer is over the terminal
    if !POINTER_INSIDE.load(core::sync::atomic::Ordering::Relaxed) {
        return;
    }

    // Draw thumb with rounded appearance (2px margin on sides)
    let thumb_x = track_x as i32 + 2;
    let thumb_w = (SCROLLBAR_WIDTH as u16).saturating_sub(4);
    let thumb_py = rect.y as i32 + thumb_y as i32;
    // Rounded ends of a six pixel capsule
    for (inset, trim) in [(0, 2u16), (1, 1), (2, 0)] {
        canvas.fill(
            thumb_x + inset,
            thumb_py + trim as i32,
            thumb_w.saturating_sub(inset as u16 * 2),
            (thumb_h as u16).saturating_sub(trim * 2),
            SCROLLBAR_THUMB_COLOR,
        );
    }
}

/// Compute scrollbar geometry for hit-testing: returns (track_x, track_y, track_h, thumb_y, thumb_h).
fn scrollbar_geometry(buf: &TerminalBuffer, rect: Rect) -> (u16, u16, u32, u32, u32) {
    let track_x = (rect.x + rect.w).saturating_sub(SCROLLBAR_WIDTH as u16);
    let track_y = rect.y;
    let track_h = rect.h as u32;
    let total_lines = buf.lines.len();
    if total_lines <= buf.visible_rows {
        return (track_x, track_y, track_h, 0, track_h);
    }
    let thumb_h = ((buf.visible_rows as u32 * track_h) / total_lines as u32)
        .max(SCROLLBAR_MIN_THUMB_H)
        .min(track_h);
    let scrollable = total_lines - buf.visible_rows;
    let thumb_y = if scrollable > 0 {
        (buf.scroll_offset as u32 * (track_h - thumb_h)) / scrollable as u32
    } else {
        0
    };
    (track_x, track_y, track_h, thumb_y, thumb_h)
}

/// Render a single pane's terminal content into a Canvas pixel buffer.
fn render_pane_to_canvas(
    canvas: &TerminalSurface,
    buf: &TerminalBuffer,
    rect: Rect,
    sel: Option<&Selection>,
    is_active: bool,
    font_size: u16,
    cell_w: u16,
    cell_h: u16,
) {
    let a = app();
    let prof = &a.active_profile;
    let bg = prof.color_bg;
    let sel_bg = prof.color_select_bg;
    let sel_fg = prof.color_select_fg;

    // Clear pane background
    canvas.fill(
        rect.x as i32,
        rect.y as i32,
        rect.w,
        rect.h,
        bg,
    );

    let start_row = buf.scroll_offset;
    let end_row = (start_row + buf.visible_rows).min(buf.lines.len());
    let sel_range = sel.map(|s| s.ordered());

    for (screen_y, line_idx) in (start_row..end_row).enumerate() {
        let line = &buf.lines[line_idx];
        let py = rect.y as i32 + TEXT_PAD as i32 + (screen_y as i32) * cell_h as i32;

        // Batch characters into runs of the same color+bg for efficient rendering
        // run_len = bytes in run_buf, run_cols = number of terminal columns
        let mut run_start: usize = 0;
        let mut run_fg: u32 = 0;
        let mut run_bg: u32 = 0;
        let mut run_attr: u8 = 0;
        let mut run_buf = [0u8; 512];
        let mut run_len: usize = 0;
        let mut run_cols: usize = 0;

        let mut col = 0usize;
        while col < buf.cols.min(line.len()) {
            let cell = &line[col];

            // Skip continuation cells from wide characters
            if cell.width == 0 {
                col += 1;
                continue;
            }

            let ch = cell.ch;
            let cw = cell.width as usize; // 1 or 2
            let mut fg = cell.fg;
            let mut cell_bg = cell.bg;
            let attr = cell.attr;

            // Apply reverse video attribute
            if attr & ATTR_REVERSE != 0 {
                // 0 is the background of the window.
                (fg, cell_bg) = (if cell_bg == 0 { bg } else { cell_bg }, fg);
            }

            let selected = if let Some((ref s, ref e)) = sel_range {
                if line_idx > s.row && line_idx < e.row {
                    true
                } else if line_idx == s.row && line_idx == e.row {
                    col >= s.col && col <= e.col
                } else if line_idx == s.row {
                    col >= s.col
                } else if line_idx == e.row {
                    col <= e.col
                } else {
                    false
                }
            } else {
                false
            };

            let (is_match, is_current) = is_search_match(&a.search, line_idx, col);

            if selected || is_match {
                // Flush any pending run
                if run_len > 0 {
                    let rw = (run_cols as u16) * cell_w;
                    if run_bg != 0 {
                        let rpx =
                            rect.x as i32 + TEXT_PAD as i32 + (run_start as i32) * cell_w as i32;
                        canvas.fill(rpx, py, rw, cell_h, run_bg);
                    }
                    let px = rect.x as i32 + TEXT_PAD as i32 + (run_start as i32) * cell_w as i32;
                    canvas.draw_text(
                        px,
                        py,
                        run_fg,
                        FONT_ID_MONO,
                        font_size,
                        core::str::from_utf8(&run_buf[..run_len]).unwrap_or(""),
                    );
                    if run_attr & ATTR_UNDERLINE != 0 {
                        let uy = py + cell_h as i32 - 1;
                        canvas.fill(px, uy, rw, 1, run_fg);
                    }
                    if run_attr & ATTR_STRIKETHROUGH != 0 {
                        let sy = py + cell_h as i32 / 2;
                        canvas.fill(px, sy, rw, 1, run_fg);
                    }
                    run_len = 0;
                    run_cols = 0;
                }
                let highlight_bg = if selected {
                    sel_bg
                } else if is_current {
                    COLOR_SEARCH_CURRENT_BG
                } else {
                    COLOR_SEARCH_BG
                };
                let highlight_fg = if selected { sel_fg } else { 0xFF000000 };
                let px = rect.x as i32 + TEXT_PAD as i32 + (col as i32) * cell_w as i32;
                let char_px_w = (cw as u16) * cell_w;
                canvas.fill(
                    px,
                    py,
                    char_px_w,
                    cell_h,
                    highlight_bg,
                );
                let mut tmp = [0u8; 8];
                let mut tlen = ch.encode_utf8(&mut tmp).len();
                if cell.combining != '\0' {
                    let clen = cell.combining.encode_utf8(&mut tmp[tlen..]).len();
                    tlen += clen;
                }
                canvas.draw_text(
                    px,
                    py,
                    highlight_fg,
                    FONT_ID_MONO,
                    font_size,
                    core::str::from_utf8(&tmp[..tlen]).unwrap_or(""),
                );
            } else {
                let is_url = find_url_at(line, col).is_some() || cell.link_id != 0;
                let display_fg = if is_url { 0xFF5599FF } else { fg };
                let display_bg = if is_url { 0u32 } else { cell_bg };

                // Wide chars and chars with combining marks break runs (need individual draw)
                let is_special = cw == 2 || cell.combining != '\0';

                // Check if we need to break the run (different color, bg, attrs, or special char)
                if run_len > 0
                    && (display_fg != run_fg
                        || display_bg != run_bg
                        || attr != run_attr
                        || is_special)
                {
                    // Flush run
                    let rw = (run_cols as u16) * cell_w;
                    if run_bg != 0 {
                        let rpx =
                            rect.x as i32 + TEXT_PAD as i32 + (run_start as i32) * cell_w as i32;
                        canvas.fill(rpx, py, rw, cell_h, run_bg);
                    }
                    let px = rect.x as i32 + TEXT_PAD as i32 + (run_start as i32) * cell_w as i32;
                    canvas.draw_text(
                        px,
                        py,
                        run_fg,
                        FONT_ID_MONO,
                        font_size,
                        core::str::from_utf8(&run_buf[..run_len]).unwrap_or(""),
                    );
                    if run_attr & ATTR_UNDERLINE != 0 {
                        let uy = py + cell_h as i32 - 1;
                        canvas.fill(px, uy, rw, 1, run_fg);
                    }
                    if run_attr & ATTR_STRIKETHROUGH != 0 {
                        let sy = py + cell_h as i32 / 2;
                        canvas.fill(px, sy, rw, 1, run_fg);
                    }
                    run_len = 0;
                    run_cols = 0;
                }

                if is_special {
                    // Draw wide or combining character individually
                    let px = rect.x as i32 + TEXT_PAD as i32 + (col as i32) * cell_w as i32;
                    let char_px_w = (cw as u16) * cell_w;
                    if display_bg != 0 {
                        canvas.fill(px, py, char_px_w, cell_h, display_bg);
                    }
                    let mut tmp = [0u8; 8];
                    let mut tlen = ch.encode_utf8(&mut tmp).len();
                    if cell.combining != '\0' {
                        let clen = cell.combining.encode_utf8(&mut tmp[tlen..]).len();
                        tlen += clen;
                    }
                    canvas.draw_text(
                        px,
                        py,
                        display_fg,
                        FONT_ID_MONO,
                        font_size,
                        core::str::from_utf8(&tmp[..tlen]).unwrap_or(""),
                    );
                    if attr & ATTR_UNDERLINE != 0 {
                        let uy = py + cell_h as i32 - 1;
                        canvas.fill(px, uy, char_px_w, 1, display_fg);
                    }
                    if attr & ATTR_STRIKETHROUGH != 0 {
                        let sy = py + cell_h as i32 / 2;
                        canvas.fill(px, sy, char_px_w, 1, display_fg);
                    }
                } else {
                    if run_len == 0 {
                        run_start = col;
                        run_fg = display_fg;
                        run_bg = display_bg;
                        run_attr = attr;
                    }
                    // Encode character as UTF-8 into run buffer
                    let mut tmp = [0u8; 4];
                    let encoded = ch.encode_utf8(&mut tmp);
                    let elen = encoded.len();
                    if run_len + elen <= run_buf.len() {
                        run_buf[run_len..run_len + elen].copy_from_slice(&tmp[..elen]);
                        run_len += elen;
                        run_cols += 1;
                    }
                }

                // Draw underline for URLs
                if is_url {
                    let px = rect.x as i32 + TEXT_PAD as i32 + (col as i32) * cell_w as i32;
                    let uy = py + cell_h as i32 - 1;
                    let url_w = (cw as u16) * cell_w;
                    canvas.fill(px, uy, url_w, 1, 0xFF5599FF);
                }
            }
            col += cw;
        }

        // Flush remaining run
        if run_len > 0 {
            let rw = (run_cols as u16) * cell_w;
            if run_bg != 0 {
                let rpx = rect.x as i32 + TEXT_PAD as i32 + (run_start as i32) * cell_w as i32;
                canvas.fill(rpx, py, rw, cell_h, run_bg);
            }
            let px = rect.x as i32 + TEXT_PAD as i32 + (run_start as i32) * cell_w as i32;
            canvas.draw_text(
                px,
                py,
                run_fg,
                FONT_ID_MONO,
                font_size,
                core::str::from_utf8(&run_buf[..run_len]).unwrap_or(""),
            );
            if run_attr & ATTR_UNDERLINE != 0 {
                let uy = py + cell_h as i32 - 1;
                canvas.fill(px, uy, rw, 1, run_fg);
            }
            if run_attr & ATTR_STRIKETHROUGH != 0 {
                let sy = py + cell_h as i32 / 2;
                canvas.fill(px, sy, rw, 1, run_fg);
            }
        }

        // For multiline selections: highlight empty area after line end
        if let Some((ref s, ref e)) = sel_range {
            if line_idx > s.row && line_idx < e.row && line.len() < buf.cols {
                let rx = rect.x as i32 + TEXT_PAD as i32 + (line.len() as i32) * cell_w as i32;
                let rw = ((buf.cols - line.len()) as u16) * cell_w;
                canvas.fill(rx, py, rw, cell_h, sel_bg);
            }
        }
    }

    // Draw cursor (only for active pane, and only if cursor is visible + blink phase)
    if is_active && buf.cursor_visible && a.cursor_blink_on {
        let cursor_screen_row = buf.cursor_row as i32 - buf.scroll_offset as i32;
        if cursor_screen_row >= 0 && (cursor_screen_row as usize) < buf.visible_rows {
            let cx = rect.x as i32 + TEXT_PAD as i32 + (buf.cursor_col as i32) * cell_w as i32;
            let cy = rect.y as i32 + TEXT_PAD as i32 + cursor_screen_row * cell_h as i32;
            canvas.fill(cx, cy, cell_w, cell_h, prof.color_fg);
        }
    }

    // Draw scrollbar on right edge
    render_scrollbar(canvas, buf, rect, prof.color_bg);
}

/// Render pane borders for splits into the canvas.
fn render_pane_borders_to_canvas(canvas: &TerminalSurface, node: &PaneNode, area: Rect) {

    match node {
        PaneNode::Leaf { .. } => {}
        PaneNode::HSplit { left, right, ratio } => {
            let left_w = ((area.w as f32) * ratio) as u16;
            let border_x = area.x + left_w;
            canvas.fill(
                border_x as i32,
                area.y as i32,
                PANE_BORDER,
                area.h,
                COLOR_PANE_BORDER,
            );
            let right_w = area.w.saturating_sub(left_w + PANE_BORDER);
            render_pane_borders_to_canvas(
                canvas,
                left,
                Rect {
                    x: area.x,
                    y: area.y,
                    w: left_w,
                    h: area.h,
                },
            );
            render_pane_borders_to_canvas(
                canvas,
                right,
                Rect {
                    x: area.x + left_w + PANE_BORDER,
                    y: area.y,
                    w: right_w,
                    h: area.h,
                },
            );
        }
        PaneNode::VSplit { top, bottom, ratio } => {
            let top_h = ((area.h as f32) * ratio) as u16;
            let border_y = area.y + top_h;
            canvas.fill(
                area.x as i32,
                border_y as i32,
                area.w,
                PANE_BORDER,
                COLOR_PANE_BORDER,
            );
            let bottom_h = area.h.saturating_sub(top_h + PANE_BORDER);
            render_pane_borders_to_canvas(
                canvas,
                top,
                Rect {
                    x: area.x,
                    y: area.y,
                    w: area.w,
                    h: top_h,
                },
            );
            render_pane_borders_to_canvas(
                canvas,
                bottom,
                Rect {
                    x: area.x,
                    y: area.y + top_h + PANE_BORDER,
                    w: area.w,
                    h: bottom_h,
                },
            );
        }
    }
}

/// Full render: all panes in active tab to the canvas.
pub(crate) fn render_to_canvas(app: &TerminalApp, canvas: &anyui::Canvas) {
    let Some(ref canvas) = TerminalSurface::begin(canvas, app.active_profile.color_bg) else {
        return;
    };

    let area = app.content_area();
    let tab = &app.tabs[app.active_tab];
    let layout = tab.root.layout(area);


    // Track active pane's font metrics for search/status bars
    let mut active_cell_h: u16 = DEFAULT_CELL_H;
    let mut active_font_size: u16 = DEFAULT_FONT_SIZE;

    for (pane_id, rect) in &layout {
        if let Some(sess) = tab.root.find_session(*pane_id) {
            let is_active = *pane_id == tab.active_pane_id;
            if is_active {
                active_cell_h = sess.cell_h;
                active_font_size = sess.font_size;
            }
            render_pane_to_canvas(
                canvas,
                &sess.buf,
                *rect,
                sess.selection.as_ref(),
                is_active,
                sess.font_size,
                sess.cell_w,
                sess.cell_h,
            );

            // Draw active pane border highlight
            if is_active && layout.len() > 1 {
                canvas.fill(
                    rect.x as i32,
                    rect.y as i32,
                    rect.w,
                    1,
                    COLOR_PANE_ACTIVE_BORDER,
                );
                canvas.fill(
                    rect.x as i32,
                    (rect.y + rect.h - 1) as i32,
                    rect.w,
                    1,
                    COLOR_PANE_ACTIVE_BORDER,
                );
                canvas.fill(
                    rect.x as i32,
                    rect.y as i32,
                    1,
                    rect.h,
                    COLOR_PANE_ACTIVE_BORDER,
                );
                canvas.fill(
                    (rect.x + rect.w - 1) as i32,
                    rect.y as i32,
                    1,
                    rect.h,
                    COLOR_PANE_ACTIVE_BORDER,
                );
            }
        }
    }

    // Pane borders
    render_pane_borders_to_canvas(canvas, &tab.root, area);

    // Draw search bar if active
    if app.search.active {
        let bar_h = active_cell_h + 4;
        let bar_y = area.h.saturating_sub(bar_h);
        canvas.fill(
            0,
            bar_y as i32,
            area.w,
            bar_h,
            0xE0333333,
        );
        let label = anyos_std::i18n::tf("Find: {}  ({}/{})", &[&(app.search.query), &(if app.search.matches.is_empty() {
                0
            } else {
                app.search.current_match + 1
            }), &(app.search.matches.len())]);
        canvas.draw_text(
            4,
            bar_y as i32 + 2,
            0xFFFFFFFF,
            FONT_ID_MONO,
            active_font_size,
            &label,
        );
    }

    // Draw reverse search indicator if active
    if app.reverse_search.active {
        let bar_h = active_cell_h + 4;
        let bar_y = area.h.saturating_sub(bar_h);
        canvas.fill(
            0,
            bar_y as i32,
            area.w,
            bar_h,
            0xE0333355,
        );
        let result_str = app.reverse_search.result.as_deref().unwrap_or("");
        let label = format!(
            "(reverse-i-search)`{}': {}",
            app.reverse_search.query, result_str
        );
        canvas.draw_text(
            4,
            bar_y as i32 + 2,
            0xFFFFFFFF,
            FONT_ID_MONO,
            active_font_size,
            &label,
        );
    }
}
