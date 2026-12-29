// SPDX-License-Identifier: MIT
//! Use the same pane for the HTML zoom and the plain text fallback.

use super::{app, html_view, msgpane, msgview};

pub(crate) fn key(c: u32) -> Option<i16> {
    match char::from_u32(c)? {
        '+' | '=' => Some(10),
        '-' => Some(-10),
        '0' => Some(0),
        _ => None,
    }
}

pub(super) fn active(delta: i16) -> u16 {
    let pane = msgview::active_pane().unwrap_or_else(|| app().preview_pane);
    adjust(pane, delta)
}

pub(crate) fn adjust(pane: usize, delta: i16) -> u16 {
    let current = html_view::zoom(pane) as i16;
    let next = if delta == 0 { 100 } else { (current + delta).clamp(50, 200) } as u16;
    html_view::set_zoom(pane, next);
    msgpane::set_font_size(pane, (13u32 * next as u32 / 100).clamp(8, 26));
    next
}
