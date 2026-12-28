//! The note that appears when the pointer rests on a control.

use alloc::vec::Vec;

use crate::control;
use crate::control::ControlId;
use crate::event_loop::tree::find_top_window;
use crate::state::AnyuiState;

// A click or shortcut can hide a panel or replace the window surface
// without another pointer move. Never carry its tooltip to the next page.
pub(crate) fn dismiss_tooltip(st: &mut crate::AnyuiState) {
    st.tooltip_pending_id = None;
    if let Some(i) = st.active_tooltip.and_then(|id| control::find_idx(&st.controls, id)) {
        if st.controls[i].visible() {
            st.controls[i].set_visible(false);
            st.controls[i].base_mut().mark_dirty();
        }
    }
}

/// Breaks long tooltip lines between words. Very long texts end with an ellipsis.
fn wrap_tooltip(text: &[u8], fits: impl Fn(&[u8]) -> bool) -> Vec<u8> {
    const LINES: usize = 16;
    let mut out: Vec<u8> = Vec::with_capacity(text.len());
    let mut lines = 0;
    for source in text.split(|&b| b == b'\n') {
        let mut start = out.len();
        for word in source.split(|&b| b == b' ') {
            let before = out.len();
            if before > start {
                out.push(b' ');
            }
            out.extend_from_slice(word);
            if before > start && !fits(&out[start..]) {
                out[before] = b'\n';
                start = before + 1;
                lines += 1;
            }
            if lines >= LINES {
                break;
            }
        }
        lines += 1;
        if lines >= LINES {
            out.extend_from_slice("\n…".as_bytes());
            return out;
        }
        out.push(b'\n');
    }
    out.pop();
    out
}

#[cfg(test)]
mod tooltip_tests {
    #[test]
    fn wraps_between_words() {
        let wrap = |t: &str| super::wrap_tooltip(t.as_bytes(), |l| l.len() <= 10);
        assert_eq!(wrap("Save"), b"Save");
        assert_eq!(wrap("one two three four"), b"one two\nthree four");
        assert_eq!(wrap("a\n\nb"), b"a\n\nb");
        assert_eq!(wrap("indivisible_word x"), b"indivisible_word\nx");
        assert!(wrap(&"line\n".repeat(40)).ends_with("\n…".as_bytes()));
    }
}

/// Show the tooltip for the given control (called after hover delay).
pub(crate) fn show_tooltip(st: &mut crate::AnyuiState, ctrl_id: ControlId) {
    let idx2 = match control::find_idx(&st.controls, ctrl_id) {
        Some(i) => i,
        None => return,
    };
    if st.controls[idx2].base().tooltip_text.is_empty() {
        return;
    }
    let text = st.controls[idx2].base().tooltip_text.clone();
    let Some(win_id) = find_top_window(&st.controls, ctrl_id) else { return };
    let Some(wi) = control::find_idx(&st.controls, win_id) else { return };
    let (win_w, win_h) = st.controls[wi].size();
    let (ax, ay) = control::abs_position(&st.controls, ctrl_id);
    let ctrl_h = st.controls[idx2].base().h;
    // Lazily create the tooltip or reuse existing one
    let tip_id = if let Some(tid) = st.active_tooltip {
        tid
    } else {
        let tid = st.next_id;
        st.next_id += 1;
        let ctrl = crate::controls::create_control(
            control::ControlKind::Tooltip,
            tid,
            win_id,
            0,
            0,
            200,
            28,
            &text,
        );
        st.controls.push(ctrl);
        // Add tooltip as child of the top-level window
        st.controls[wi].add_child(tid);
        st.active_tooltip = Some(tid);
        tid
    };

    if let Some(ti) = control::find_idx(&st.controls, tip_id) {
        let old_win = st.controls[ti].base().parent;
        if old_win != win_id {
            if let Some(old) = control::find_idx(&st.controls, old_win) {
                st.controls[old].remove_child(tip_id);
            }
            st.controls[wi].add_child(tip_id);
            st.controls[ti].base_mut().parent = win_id;
        }
        let Some(tb) = st.controls[ti].text_base_mut() else { return };
        let font = crate::draw::scale_font(tb.text_style.font_size);
        let limit = win_w.saturating_sub(26).clamp(40, 480);
        let text = wrap_tooltip(&text, |line| {
            crate::theme::unscale_u32(crate::draw::text_size_at(line, font).0) <= limit
        });
        let (width, height) = crate::draw::text_size_at(&text, font);
        let tip_w = (crate::theme::unscale_u32(width) + 18).max(40).min(win_w.saturating_sub(8));
        let tip_h = (crate::theme::unscale_u32(height) + 10).max(28);
        tb.text = text;
        // Position near mouse cursor for large controls (Canvas, etc.) so the
        // tooltip stays visible and close to the point of interest.  For small
        // controls (e.g. buttons) fall back to just below the widget.
        let (tx, ty) = if ctrl_h > 50 {
            (st.last_mouse_x + 16, st.last_mouse_y + 16)
        } else {
            (ax, ay + ctrl_h as i32 + 4)
        };
        // Keep right-aligned tools and bottom bars readable at any DPI.
        let tx = tx.clamp(4, win_w.saturating_sub(tip_w + 4).max(4) as i32);
        let ty = if ty + tip_h as i32 + 4 > win_h as i32 {
            let top = if ctrl_h > 50 { st.last_mouse_y } else { ay };
            (top - tip_h as i32 - 4).max(4)
        } else {
            ty
        };
        st.controls[ti].set_position(tx, ty);
        st.controls[ti].base_mut().w = tip_w;
        st.controls[ti].base_mut().h = tip_h;
        st.controls[ti].base_mut().visible = true;
        // A new control is dirty from the start and would not ask for this.
        st.controls[ti].base_mut().dirty = true;
        st.needs_repaint = true;
    }
}

/// Shows the note once the pointer has rested long enough.
pub(crate) fn show_due_tooltip(st: &mut AnyuiState) {
    const TOOLTIP_DELAY_MS: u32 = 500;
    if let Some(pending_id) = st.tooltip_pending_id {
        let now = crate::syscall::uptime_ms();
        if now.wrapping_sub(st.tooltip_hover_start) >= TOOLTIP_DELAY_MS {
            // Still hovering the same control?
            if st.hovered == Some(pending_id) {
                st.tooltip_pending_id = None;
                show_tooltip(st, pending_id);
            } else {
                st.tooltip_pending_id = None;
            }
        }
    }
}
