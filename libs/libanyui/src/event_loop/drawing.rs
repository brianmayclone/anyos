//! From changed controls to a frame on the screen: layout, transitions, painting
//! into the buffer of the window and handing it to the compositor.

use alloc::vec::Vec;
use crate::{compositor, control};
use crate::control::ControlId;
use crate::event_loop::callbacks::PendingCallback;
use crate::event_loop::FRAME_ACK_TIMEOUT_MS;
use crate::event_loop::damage::{
    blit_back_buffer_scroll, clear_back_buffer_rect, find_scroll_blit_damage,
    merge_pending_present_rect, scale_and_clamp_rect, scroll_chrome_rects, scroll_exposed_rects,
    sync_rendered_scroll_offsets,
};
use crate::event_loop::painting::render_tree;
use crate::event_loop::damage::changed_part;
use crate::event_loop::tree::clear_dirty;
use crate::state::AnyuiState;

/// Places the controls of all windows again if something changed that matters
/// for it.
pub(crate) fn lay_out(st: &mut AnyuiState) {
    if st.needs_layout {
        for wi in 0..st.windows.len() {
            crate::window_fit::before_layout(st, wi);
            let win_id = st.windows[wi];
            crate::layout::perform_layout(&mut st.controls, win_id);
        }

        // The ranges of scroll views follow from the new places.
        crate::controls::scroll_view::update_scroll_bounds(&mut st.controls);

        st.needs_layout = false;
    }
}

/// Lists that show other rows than before, if their program wants to know.
/// It runs before painting, so nobody sees rows that are not filled in yet.
pub(crate) fn scrolled_lists(st: &mut AnyuiState) -> Vec<PendingCallback> {
    let mut pending = Vec::new();
    if st.needs_repaint {
        for ctrl in &mut st.controls {
            let Some(slot) = ctrl.get_event_callback(control::EVENT_SCROLL) else { continue };
            let id = ctrl.id();
            let grid = control::cast_mut::<crate::controls::data_grid::DataGrid>(ctrl, control::ControlKind::DataGrid);
            if grid.is_some_and(|grid| grid.shows_other_rows()) {
                pending.push(PendingCallback { sample: None, id, event_type: control::EVENT_SCROLL, cb: slot.cb, userdata: slot.userdata });
            }
        }
    }
    pending
}

/// Moves all running transitions of controls on.
pub(crate) fn advance_motion(st: &mut AnyuiState, now: u32) {
    let due = st.motion_clock.wait_ms(now) == Some(0);
    if st.needs_repaint || due {
        let mut active = false;
        for ctrl in &mut st.controls {
            let (pending, _) = crate::controls::scroll_view::bar_state(ctrl);
            if !ctrl.visible() || (!due && !ctrl.base().dirty && !pending) {
                continue;
            }
            let step = ctrl.advance_motion(now);
            active |= step.active;
            if crate::controls::scroll_view::bar_state(ctrl).1 || changed_part(ctrl).is_some() {
                st.needs_repaint = true;
            }
            if step.changed {
                ctrl.base_mut().dirty = true;
                st.needs_repaint = true;
            }
        }
        st.motion_clock.finish(now, due, active);
    }
}

/// Paints what changed in a window and hands it to the compositor, unless the
/// last frame is still on its way to the screen.
pub(crate) fn draw_window(st: &mut AnyuiState, wi: usize) {
    let win_id = st.windows[wi];

    let now_ms = crate::syscall::uptime_ms();
    if st.comp_windows[wi].frame_presented
        && now_ms.wrapping_sub(st.comp_windows[wi].last_present_ms) > FRAME_ACK_TIMEOUT_MS
    {
        st.comp_windows[wi].frame_presented = false;
    }

    let frame_presented = st.comp_windows[wi].frame_presented;
    let needs_render = st.comp_windows[wi].dirty;
    let has_pending_present =
        st.comp_windows[wi].present_pending || st.comp_windows[wi].transition.is_some();

    // No new rendering work and nothing staged for upload.
    if !needs_render && !has_pending_present {
        return;
    }

    let surface_ptr = st.comp_windows[wi].surface;
    let sw = st.comp_windows[wi].width;
    let sh = st.comp_windows[wi].height;
    let comp_window_id = st.comp_windows[wi].window_id;
    let shm_id = st.comp_windows[wi].shm_id;

    if needs_render {
        paint_window(st, wi, win_id, sw, sh);
    }

    // Respect compositor ACK strictly: never overwrite the SHM surface while
    // the previous frame may still be in flight. New renders stay staged in
    // the persistent back buffer until EVT_FRAME_ACK arrives.
    if frame_presented
        || !st.comp_windows[wi].present_pending && st.comp_windows[wi].transition.is_none()
    {
        return;
    }

    let mut pending_rect = st.comp_windows[wi].pending_present_rect;
    if let Some(transition) = &st.comp_windows[wi].transition {
        let area = Some(transition.area);
        pending_rect = if st.comp_windows[wi].present_pending {
            merge_pending_present_rect(pending_rect, area)
        } else {
            area
        };
    }
    let back_buf = st.comp_windows[wi].back_buffer.as_ptr();

    copy_to_surface(st, wi, sw, sh, surface_ptr, back_buf, pending_rect);
    let cw = &mut st.comp_windows[wi];
    if let Some(transition) = &mut cw.transition {
        let position = transition.position(crate::syscall::uptime_ms());
        if position < 256 && cw.clip.is_none() {
            let len = cw.back_buffer.len().min(sw as usize * sh as usize);
            let out = unsafe { core::slice::from_raw_parts_mut(surface_ptr, len) };
            transition.compose(&cw.back_buffer, out, sw, position);
        } else {
            cw.transition = None;
        }
    }

    if let Some((dx, dy, dw, dh)) = pending_rect {
        compositor::present_rect(
            st.channel_id,
            comp_window_id,
            shm_id,
            dx as u32,
            dy as u32,
            dw,
            dh,
        );
    } else {
        compositor::present(st.channel_id, comp_window_id, shm_id);
    }
    st.comp_windows[wi].present_pending = false;
    st.comp_windows[wi].pending_present_rect = None;
    st.comp_windows[wi].frame_presented = true;
    st.comp_windows[wi].last_present_ms = crate::syscall::uptime_ms();
}

/// Paints the changed part of a window into its own buffer.
fn paint_window(st: &mut AnyuiState, wi: usize, win_id: ControlId, sw: u32, sh: u32) {
    let dirty_rect = st.comp_windows[wi].dirty_rect;
    let logical_w = st.comp_windows[wi].logical_width;
    let logical_h = st.comp_windows[wi].logical_height;
    let mut staged_rect = st.comp_windows[wi].pending_present_rect;

    // Clamp dirty rect in logical space (for render_tree intersection tests)
    let logical_dr = dirty_rect
        .map(|(dx, dy, dw, dh)| {
            let x0 = dx.max(0) as u32;
            let y0 = dy.max(0) as u32;
            let x1 = ((dx + dw as i32).max(0) as u32).min(logical_w);
            let y1 = ((dy + dh as i32).max(0) as u32).min(logical_h);
            (
                x0 as i32,
                y0 as i32,
                x1.saturating_sub(x0),
                y1.saturating_sub(y0),
            )
        })
        .filter(|&(_, _, w, h)| w > 0 && h > 0);

    // Double-buffered rendering: draw to a local back buffer first.
    let back_buf = st.comp_windows[wi].back_buffer.as_mut_ptr();
    let full_surf = crate::draw::Surface::new(back_buf, sw, sh);

    // Scrolling can only reuse pixels from an initialized frame.
    let scroll_blit = logical_dr
        .and_then(|_| find_scroll_blit_damage(&st.controls, win_id))
        .filter(|d| {
            // Fractional translations change the pixel phase of glyphs
            // and edges. Repaint the damaged viewport for this step.
            let s = crate::theme::scale_factor() as i64;
            (d.dx as i64 * s) % 100 == 0 && (d.dy as i64 * s) % 100 == 0
        });
    if let Some(scroll_damage) = scroll_blit {
        let mut scroll_present_rect = scale_and_clamp_rect(
            (
                scroll_damage.abs_x,
                scroll_damage.abs_y,
                scroll_damage.view_w,
                scroll_damage.view_h,
            ),
            sw,
            sh,
        );
        blit_back_buffer_scroll(back_buf, sw, sh, scroll_damage);

        for rect in scroll_exposed_rects(scroll_damage, sw, sh).iter().flatten() {
            if let Some((dx, dy, dw, dh)) = scale_and_clamp_rect(*rect, sw, sh) {
                clear_back_buffer_rect(back_buf, sw, sh, dx, dy, dw, dh);
                let surf = full_surf.with_clip(dx, dy, dw, dh);
                render_tree(&st.controls, win_id, &surf, 0, 0, Some(*rect));
                scroll_present_rect =
                    merge_pending_present_rect(scroll_present_rect, Some((dx, dy, dw, dh)));
            }
        }

        for rect in scroll_chrome_rects(&st.controls, scroll_damage)
            .iter()
            .flatten()
        {
            if let Some((dx, dy, dw, dh)) = scale_and_clamp_rect(*rect, sw, sh) {
                clear_back_buffer_rect(back_buf, sw, sh, dx, dy, dw, dh);
                let surf = full_surf.with_clip(dx, dy, dw, dh);
                // The strip shows the window behind the thumb. Paint
                // everything that covers it, not only the scrollbar.
                render_tree(&st.controls, win_id, &surf, 0, 0, Some(*rect));
                scroll_present_rect =
                    merge_pending_present_rect(scroll_present_rect, Some((dx, dy, dw, dh)));
            }
        }

        clear_dirty(&mut st.controls, win_id);
        sync_rendered_scroll_offsets(&mut st.controls, win_id);
        st.comp_windows[wi].dirty = false;
        st.comp_windows[wi].dirty_rect = None;
        staged_rect = if st.comp_windows[wi].present_pending {
            merge_pending_present_rect(staged_rect, scroll_present_rect)
        } else {
            scroll_present_rect
        };
        st.comp_windows[wi].present_pending = true;
        st.comp_windows[wi].pending_present_rect = staged_rect;
    } else {
        // Scale dirty rect to physical space (for Surface clip, SHM copy, present_rect)
        let physical_dr = logical_dr.and_then(|rect| scale_and_clamp_rect(rect, sw, sh));

        let surf = if let Some((dx, dy, dw, dh)) = physical_dr {
            full_surf.with_clip(dx, dy, dw, dh)
        } else {
            full_surf
        };

        if let Some((dx, dy, dw, dh)) = physical_dr {
            clear_back_buffer_rect(back_buf, sw, sh, dx, dy, dw, dh);
        } else {
            st.comp_windows[wi].back_buffer.fill(0x00000000);
        }

        render_tree(&st.controls, win_id, &surf, 0, 0, logical_dr);

        clear_dirty(&mut st.controls, win_id);
        sync_rendered_scroll_offsets(&mut st.controls, win_id);
        st.comp_windows[wi].dirty = false;
        st.comp_windows[wi].dirty_rect = None;
        staged_rect = if st.comp_windows[wi].present_pending {
            merge_pending_present_rect(staged_rect, physical_dr)
        } else {
            physical_dr
        };
        st.comp_windows[wi].present_pending = true;
        st.comp_windows[wi].pending_present_rect = staged_rect;
    }
}

/// Copies the painted part of a window to the memory shared with the compositor.
fn copy_to_surface(
    st: &mut AnyuiState,
    wi: usize,
    sw: u32,
    sh: u32,
    surface_ptr: *mut u32,
    back_buf: *const u32,
    pending_rect: Option<(i32, i32, u32, u32)>,
) {
    unsafe {
        if let Some((edges, source_scale)) = st.comp_windows[wi].clip {
            // Clip at publication, after child controls and scrolling. Keep
            // the original back buffer for a later unclipped presentation.
            let dest_scale = crate::theme::scale_factor() as u64;
            let scale = source_scale as u64;
            let [l, t, r, b] = edges.map(|v| {
                (v.max(0) as u64 * dest_scale + scale / 2) / scale
            });
            let (dx, dy, dw, dh) = pending_rect.unwrap_or((0, 0, sw, sh));
            let x0 = dx as usize;
            let x1 = x0 + dw as usize;
            let left = (l as usize).clamp(x0, x1);
            let right = (r as usize).clamp(left, x1);
            for y in dy as usize..dy as usize + dh as usize {
                let off = y * sw as usize;
                if y < t as usize || y >= b as usize || left == right {
                    core::ptr::write_bytes(surface_ptr.add(off + x0), 0, x1 - x0);
                } else {
                    core::ptr::write_bytes(surface_ptr.add(off + x0), 0, left - x0);
                    core::ptr::copy_nonoverlapping(
                        back_buf.add(off + left), surface_ptr.add(off + left), right - left,
                    );
                    core::ptr::write_bytes(surface_ptr.add(off + right), 0, x1 - right);
                }
            }
        } else if let Some((dx, dy, dw, dh)) = pending_rect {
            let dx = dx as usize;
            let dy = dy as usize;
            let dw = dw as usize;
            let stride = sw as usize;
            for row in 0..dh as usize {
                let off = (dy + row) * stride + dx;
                core::ptr::copy_nonoverlapping(back_buf.add(off), surface_ptr.add(off), dw);
            }
        } else {
            let pixel_count = (sw as usize) * (sh as usize);
            core::ptr::copy_nonoverlapping(back_buf, surface_ptr, pixel_count);
        }
    }
}

/// Paints the open menu or list. It is a window of its own.
pub(crate) fn draw_popup(st: &mut AnyuiState) {
    // Popup rendering is separate from regular windows because the popup
    // is not tracked in comp_windows. It has its own back buffer and SHM.
    // We use popup.dirty (not the control's dirty flag) because
    // drawing the windows already cleared the menu control's flag.
    let popup_render_info: Option<(control::ControlId, i32, u32, u32, *mut u32, u32, u32)> = {
        if let Some(ref popup) = st.popup {
            if popup.dirty {
                Some((
                    popup.menu_id,
                    popup.margin,
                    popup.width,
                    popup.height,
                    popup.surface,
                    popup.window_id,
                    popup.shm_id,
                ))
            } else {
                None
            }
        } else {
            None
        }
    };

    if let Some((menu_id, margin, pw, ph, surface, popup_win_id, shm_id)) = popup_render_info {
        // Clear dirty flag and back buffer
        if let Some(ref mut p) = st.popup {
            p.dirty = false;
            p.back_buffer.fill(0x00000000);
        }
        let back_ptr = st.popup.as_mut().unwrap().back_buffer.as_mut_ptr();
        let surf = crate::draw::Surface::new(back_ptr, pw, ph);

        // Render menu directly (bypasses render_tree visibility check)
        if let Some(idx) = control::find_idx(&st.controls, menu_id) {
            st.controls[idx].render(&surf, margin, margin);
        }

        // Copy back buffer → SHM
        unsafe {
            let pixel_count = (pw as usize) * (ph as usize);
            core::ptr::copy_nonoverlapping(back_ptr, surface, pixel_count);
        }

        // Present the popup
        compositor::present(st.channel_id, popup_win_id, shm_id);
    }
}
