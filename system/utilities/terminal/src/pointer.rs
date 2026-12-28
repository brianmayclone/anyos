//! The mouse in the panes: focus, links, scroll bar, marked text, and the mouse
//! of programs that ask for it.

use anyos_std::{String, format, ipc, process};
use libanyui_client::{
    MOD_ALT, MOD_CTRL,
    MOD_SHIFT,
};
use libanyui_client as anyui;

use crate::{app, get_canvas, redraw};
use crate::foreground::paste;
use crate::render::{find_url_at, render_to_canvas};
use crate::selection::{Selection, extract_selected_text, pixel_to_cell_in_rect, word_at_cell};
use crate::style::{SCROLLBAR_WIDTH, TEXT_PAD};

/// A press focuses a pane, follows a link, moves the scroll bar or marks text.
pub(crate) fn pressed(x: i32, y: i32, button: u32) {
    // Clicking the canvas always reclaims keyboard focus.
    get_canvas().focus();
    let a = app();
    let mods = anyui::get_modifiers();

    // Forward mouse events to child process if mouse tracking is enabled
    if let Some(sess) = a.active_session_mut() {
        if sess.buf.mouse_mode > 0 {
            if let Some(ref fp) = sess.fg_proc {
                if fp.stdin_pipe != 0 {
                    let cell_x = ((x as u16).saturating_sub(TEXT_PAD) / sess.cell_w) as u32 + 1;
                    let cell_y = ((y as u16).saturating_sub(TEXT_PAD) / sess.cell_h) as u32 + 1;
                    let btn = button.saturating_sub(1); // 0=left, 1=mid, 2=right
                    if sess.buf.mouse_sgr {
                        let seq = format!("\x1b[<{};{};{}M", btn, cell_x, cell_y);
                        ipc::pipe_write(fp.stdin_pipe, seq.as_bytes());
                    } else {
                        let seq = [
                            0x1b,
                            b'[',
                            b'M',
                            btn as u8 + 32,
                            cell_x as u8 + 32,
                            cell_y as u8 + 32,
                        ];
                        ipc::pipe_write(fp.stdin_pipe, &seq);
                    }
                    return;
                }
            }
        }
    }

    if button == 1 && (mods & MOD_ALT) != 0 {
        // Alt+click: open file under cursor with 'open' command
        let area = a.content_area();
        let tab = &a.tabs[a.active_tab];
        let active_pane = tab.active_pane_id;
        let layout = tab.root.layout(area);
        let pane_rect = layout
            .iter()
            .find(|(id, _)| *id == active_pane)
            .map(|(_, r)| *r)
            .unwrap_or(area);
        if let Some(sess) = tab.root.find_session(active_pane) {
            let pos = pixel_to_cell_in_rect(
                x as u32,
                y as u32,
                &sess.buf,
                pane_rect,
                sess.cell_w,
                sess.cell_h,
            );
            let word = word_at_cell(&sess.buf, pos.row, pos.col);
            if !word.is_empty() {
                // Resolve path relative to cwd
                let filepath = if word.starts_with('/') {
                    word
                } else if sess.shell.cwd == "/" {
                    format!("/{}", word)
                } else {
                    format!("{}/{}", sess.shell.cwd, word)
                };
                let args = format!("open {}", filepath);
                process::spawn("/System/bin/open", &args);
            }
        }
        return;
    }
    // Ctrl+click: open URL under cursor
    if button == 1 && (mods & MOD_CTRL) != 0 {
        let area = a.content_area();
        let tab = &a.tabs[a.active_tab];
        let active_pane = tab.active_pane_id;
        let layout = tab.root.layout(area);
        let pane_rect = layout
            .iter()
            .find(|(id, _)| *id == active_pane)
            .map(|(_, r)| *r)
            .unwrap_or(area);
        if let Some(sess) = tab.root.find_session(active_pane) {
            let pos = pixel_to_cell_in_rect(
                x as u32,
                y as u32,
                &sess.buf,
                pane_rect,
                sess.cell_w,
                sess.cell_h,
            );
            if pos.row < sess.buf.lines.len() {
                let line = &sess.buf.lines[pos.row];
                // Check OSC 8 hyperlink first
                let mut opened = false;
                if pos.col < line.len() && line[pos.col].link_id != 0 {
                    if let Some(url) = sess.buf.get_hyperlink(line[pos.col].link_id) {
                        let args = format!("Surf {}", url);
                        process::launch_app_async("/Applications/Surf.app", &args);
                        opened = true;
                    }
                }
                if !opened {
                    if let Some((start, end)) = find_url_at(line, pos.col) {
                        let url: String = line[start..end].iter().map(|c| c.ch).collect();
                        let args = format!("Surf {}", url);
                        process::launch_app_async("/Applications/Surf.app", &args);
                    }
                }
            }
        }
        return;
    }
    if button == 1 {
        // Left click
        // Change active pane if needed
        let area = a.content_area();
        let tab = &mut a.tabs[a.active_tab];
        if let Some(clicked_pane) = tab.root.pane_at_point(area, x as u16, y as u16) {
            tab.active_pane_id = clicked_pane;
            let layout = tab.root.layout(area);
            let pane_rect = layout
                .iter()
                .find(|(id, _)| *id == clicked_pane)
                .map(|(_, r)| *r)
                .unwrap_or(area);

            // Check if click is on scrollbar track
            let scrollbar_x =
                (pane_rect.x + pane_rect.w).saturating_sub(SCROLLBAR_WIDTH as u16);
            if (x as u16) >= scrollbar_x {
                // Click on scrollbar — scroll to position
                if let Some(sess) = tab.root.find_session_mut(clicked_pane) {
                    let total = sess.buf.lines.len();
                    if total > sess.buf.visible_rows {
                        let rel_y = (y as u16).saturating_sub(pane_rect.y) as u32;
                        let track_h = pane_rect.h as u32;
                        let scrollable = total - sess.buf.visible_rows;
                        sess.buf.scroll_offset =
                            ((rel_y as usize * scrollable) / track_h as usize).min(scrollable);
                        sess.scrollbar_dragging = true;
                        sess.dirty = true;
                    }
                }
            } else {
                // Start text selection
                if let Some(sess) = tab.root.find_session_mut(clicked_pane) {
                    sess.scrollbar_dragging = false;
                    let pos = pixel_to_cell_in_rect(
                        x as u32,
                        y as u32,
                        &sess.buf,
                        pane_rect,
                        sess.cell_w,
                        sess.cell_h,
                    );
                    sess.selection = Some(Selection {
                        dragging: true,
                        anchor: pos,
                        active: pos,
                    });
                    sess.dirty = true;
                }
            }
        }
        redraw();
    } else if button == 2 {
        // Scroll up (button 2 = scroll up in anyui)
        if (mods & MOD_SHIFT) != 0 {
            // Shift+Scroll Up = increase font size
            let new_size = a.active_font_size() + 1;
            a.set_font_size(new_size);
            redraw();
        } else {
            if let Some(sess) = a.active_session_mut() {
                sess.buf.scroll_up(3);
                sess.dirty = true;
            }
            redraw();
        }
    } else if button == 3 {
        // Scroll down (button 3 = scroll down in anyui)
        if (mods & MOD_SHIFT) != 0 {
            // Shift+Scroll Down = decrease font size
            let new_size = a.active_font_size().saturating_sub(1);
            a.set_font_size(new_size);
            redraw();
        } else {
            if let Some(sess) = a.active_session_mut() {
                sess.buf.scroll_down(3);
                sess.dirty = true;
            }
            redraw();
        }
    } else if button == 4 {
        // Middle click paste
        if let Some(sess) = a.active_session_mut() {
            paste(sess);
        }
        redraw();
    }
}

/// Moving with the button held extends the marked text or scrolls.
pub(crate) fn moved(x: i32, y: i32) {
    let a = app();
    // Forward mouse move to child process if tracking button/any events
    if let Some(sess) = a.active_session_mut() {
        if sess.buf.mouse_mode >= 1002 {
            if let Some(ref fp) = sess.fg_proc {
                if fp.stdin_pipe != 0 {
                    let cell_x = ((x as u16).saturating_sub(TEXT_PAD) / sess.cell_w) as u32 + 1;
                    let cell_y = ((y as u16).saturating_sub(TEXT_PAD) / sess.cell_h) as u32 + 1;
                    if sess.buf.mouse_sgr {
                        let seq = format!("\x1b[<35;{};{}M", cell_x, cell_y);
                        ipc::pipe_write(fp.stdin_pipe, seq.as_bytes());
                    } else {
                        let seq = [
                            0x1b,
                            b'[',
                            b'M',
                            32 + 32,
                            cell_x as u8 + 32,
                            cell_y as u8 + 32,
                        ];
                        ipc::pipe_write(fp.stdin_pipe, &seq);
                    }
                    return;
                }
            }
        }
    }
    let active_pane = a.tabs[a.active_tab].active_pane_id;
    let area = a.content_area();
    let tab = &mut a.tabs[a.active_tab];
    let layout = tab.root.layout(area);
    let pane_rect = layout
        .iter()
        .find(|(id, _)| *id == active_pane)
        .map(|(_, r)| *r)
        .unwrap_or(area);
    if let Some(sess) = tab.root.find_session_mut(active_pane) {
        // Scrollbar drag
        if sess.scrollbar_dragging {
            let total = sess.buf.lines.len();
            if total > sess.buf.visible_rows {
                let rel_y = (y as u16).saturating_sub(pane_rect.y) as u32;
                let track_h = pane_rect.h as u32;
                let scrollable = total - sess.buf.visible_rows;
                sess.buf.scroll_offset =
                    ((rel_y as usize * scrollable) / track_h as usize).min(scrollable);
                sess.dirty = true;
                let canvas = get_canvas();
                render_to_canvas(app(), &canvas);
            }
            return;
        }
        // Text selection drag
        if let Some(ref mut sel) = sess.selection {
            if sel.dragging {
                sel.active = pixel_to_cell_in_rect(
                    x as u32,
                    y as u32,
                    &sess.buf,
                    pane_rect,
                    sess.cell_w,
                    sess.cell_h,
                );
                sess.dirty = true;
                let canvas = get_canvas();
                render_to_canvas(app(), &canvas);
            }
        }
    }
}

/// The marked text is complete.
pub(crate) fn released(_x: i32, _y: i32, _button: u32) {
    let a = app();
    // Forward mouse up to child process if mouse tracking enabled
    if let Some(sess) = a.active_session_mut() {
        if sess.buf.mouse_mode > 0 {
            if let Some(ref fp) = sess.fg_proc {
                if fp.stdin_pipe != 0 {
                    let cell_x =
                        ((_x as u16).saturating_sub(TEXT_PAD) / sess.cell_w) as u32 + 1;
                    let cell_y =
                        ((_y as u16).saturating_sub(TEXT_PAD) / sess.cell_h) as u32 + 1;
                    if sess.buf.mouse_sgr {
                        let btn = _button.saturating_sub(1);
                        let seq = format!("\x1b[<{};{};{}m", btn, cell_x, cell_y);
                        ipc::pipe_write(fp.stdin_pipe, seq.as_bytes());
                    } else {
                        let seq = [
                            0x1b,
                            b'[',
                            b'M',
                            3 + 32,
                            cell_x as u8 + 32,
                            cell_y as u8 + 32,
                        ];
                        ipc::pipe_write(fp.stdin_pipe, &seq);
                    }
                    return;
                }
            }
        }
    }
    if let Some(sess) = a.active_session_mut() {
        sess.scrollbar_dragging = false;
        if let Some(ref mut sel) = sess.selection {
            sel.dragging = false;
            let (s, e) = sel.ordered();
            if s.row == e.row && s.col == e.col {
                sess.selection = None;
            } else {
                let text = extract_selected_text(&sess.buf, sel);
                if !text.is_empty() {
                    anyui::clipboard_set(&text);
                }
            }
            sess.dirty = true;
        }
    }
    redraw();
}
