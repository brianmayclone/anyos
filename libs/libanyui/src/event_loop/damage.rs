//! What changed since the last frame. Only these parts are painted again, and
//! content that was scrolled is moved instead of painted.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::control;
use crate::control::{Control, ControlId, ControlKind};
use crate::state::AnyuiState;

#[derive(Clone, Copy)]
pub(crate) struct ScrollBlitDamage {
    id: ControlId,
    parent_abs_x: i32,
    parent_abs_y: i32,
    pub(crate) abs_x: i32,
    pub(crate) abs_y: i32,
    pub(crate) view_w: u32,
    pub(crate) view_h: u32,
    pub(crate) dx: i32,
    pub(crate) dy: i32,
}

/// Union two rects: expand `existing` to also cover `(x, y, w, h)`.
pub(crate) fn union_rect(
    existing: Option<(i32, i32, u32, u32)>,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
) -> (i32, i32, u32, u32) {
    if w == 0 || h == 0 {
        return existing.unwrap_or((x, y, w, h));
    }
    match existing {
        None => (x, y, w, h),
        Some((ex, ey, ew, eh)) => {
            let x0 = ex.min(x);
            let y0 = ey.min(y);
            let x1 = (ex + ew as i32).max(x + w as i32);
            let y1 = (ey + eh as i32).max(y + h as i32);
            (x0, y0, (x1 - x0).max(0) as u32, (y1 - y0).max(0) as u32)
        }
    }
}

/// Merge two pending physical present rects.
/// `None` means "full window", which dominates any partial rect.
pub(crate) fn merge_pending_present_rect(
    existing: Option<(i32, i32, u32, u32)>,
    next: Option<(i32, i32, u32, u32)>,
) -> Option<(i32, i32, u32, u32)> {
    match (existing, next) {
        (None, _) | (_, None) => None,
        (Some((ex, ey, ew, eh)), Some((nx, ny, nw, nh))) => {
            Some(union_rect(Some((ex, ey, ew, eh)), nx, ny, nw, nh))
        }
    }
}

/// Check if two rectangles intersect.
pub(crate) fn rects_intersect(ax: i32, ay: i32, aw: u32, ah: u32, bx: i32, by: i32, bw: u32, bh: u32) -> bool {
    ax < bx + bw as i32 && ax + aw as i32 > bx && ay < by + bh as i32 && ay + ah as i32 > by
}

pub(crate) fn scale_and_clamp_rect(
    rect: (i32, i32, u32, u32),
    sw: u32,
    sh: u32,
) -> Option<(i32, i32, u32, u32)> {
    let (x, y, w, h) = rect;
    let scale = crate::theme::scale_factor();
    let (px, pw) = crate::dpi::clip(x, w, sw, scale);
    let (py, ph) = crate::dpi::clip(y, h, sh, scale);
    if pw == 0 || ph == 0 {
        return None;
    }
    Some((px, py, pw, ph))
}

pub(crate) fn find_scroll_blit_damage(
    controls: &[Box<dyn Control>],
    root_id: ControlId,
) -> Option<ScrollBlitDamage> {
    let mut found = None;
    let mut rejected = false;
    let all = (i32::MIN, i32::MIN, i32::MAX, i32::MAX);
    find_scroll_blit_damage_walk(controls, root_id, 0, 0, all, &mut found, &mut rejected);
    if rejected {
        None
    } else {
        found
    }
}

fn find_scroll_blit_damage_walk(
    controls: &[Box<dyn Control>],
    id: ControlId,
    parent_abs_x: i32,
    parent_abs_y: i32,
    // The part that all parents show: left, top, right, bottom
    seen: (i32, i32, i32, i32),
    found: &mut Option<ScrollBlitDamage>,
    rejected: &mut bool,
) {
    if *rejected {
        return;
    }
    let Some(idx) = control::find_idx(controls, id) else {
        return;
    };
    let b = controls[idx].base();
    let abs_x = parent_abs_x + b.x;
    let abs_y = parent_abs_y + b.y;

    if b.dirty {
        if controls[idx].kind() != ControlKind::ScrollView || found.is_some() {
            *rejected = true;
            return;
        }
        if b.prev_x != b.x || b.prev_y != b.y || b.prev_w != b.w || b.prev_h != b.h {
            *rejected = true;
            return;
        }
        let Some(sv) = control::cast_ref::<crate::controls::scroll_view::ScrollView>(
            &controls[idx],
            ControlKind::ScrollView,
        ) else {
            *rejected = true;
            return;
        };
        let (sx, sy) = sv.scroll_offsets();
        let (rendered_sx, rendered_sy) = sv.rendered_scroll_offsets();
        let dx = sx - rendered_sx;
        let dy = sy - rendered_sy;
        let (view_w, view_h) = sv.viewport_size();
        if abs_x < seen.0
            || abs_y < seen.1
            || abs_x + view_w as i32 > seen.2
            || abs_y + view_h as i32 > seen.3
        {
            // A view inside another one can reach below its edge. The strip
            // that scrolling exposes would then be painted out of sight.
            *rejected = true;
            return;
        }
        if subtree_has_dirty_in_rect(
            controls,
            id,
            abs_x - sx,
            abs_y - sy,
            (abs_x, abs_y, view_w, view_h),
        ) {
            *rejected = true;
            return;
        }
        if sv.content_changed
            || (dx == 0 && dy == 0)
            || view_w == 0
            || view_h == 0
            || dx.abs() as u32 >= view_w
            || dy.abs() as u32 >= view_h
        {
            *rejected = true;
            return;
        }
        *found = Some(ScrollBlitDamage {
            id,
            parent_abs_x,
            parent_abs_y,
            abs_x,
            abs_y,
            view_w,
            view_h,
            dx,
            dy,
        });
        return;
    }

    if changed_part(&controls[idx]).is_some() || crate::controls::scroll_view::bar_state(&controls[idx]).1 {
        // A part of a control has news, or another view's scrollbar is fading. The fast path paints only the
        // strips of the scrolled view.
        *rejected = true;
        return;
    }

    let (child_abs_x, child_abs_y) = match controls[idx].kind() {
        ControlKind::ScrollView => {
            let (sx, sy) =
                crate::controls::scroll_view::scroll_offsets(controls, controls[idx].id());
            (abs_x - sx, abs_y - sy)
        }
        ControlKind::Expander => (
            abs_x,
            abs_y + crate::controls::expander::HEADER_HEIGHT as i32,
        ),
        _ => (abs_x, abs_y),
    };
    let (w, h) = match control::cast_ref::<crate::controls::scroll_view::ScrollView>(
        &controls[idx], ControlKind::ScrollView,
    ) {
        Some(view) => view.viewport_size(),
        None => (b.w, b.h),
    };
    let seen = (
        seen.0.max(abs_x),
        seen.1.max(abs_y),
        seen.2.min(abs_x.saturating_add(w as i32)),
        seen.3.min(abs_y.saturating_add(h as i32)),
    );
    for &cid in controls[idx].children() {
        find_scroll_blit_damage_walk(controls, cid, child_abs_x, child_abs_y, seen, found, rejected);
        if *rejected {
            return;
        }
    }
}

fn subtree_has_dirty_in_rect(
    controls: &[Box<dyn Control>],
    id: ControlId,
    parent_abs_x: i32,
    parent_abs_y: i32,
    rect: (i32, i32, u32, u32),
) -> bool {
    let Some(idx) = control::find_idx(controls, id) else {
        return false;
    };
    for &cid in controls[idx].children() {
        if let Some(child_idx) = control::find_idx(controls, cid) {
            let b = controls[child_idx].base();
            let abs_x = parent_abs_x + b.x;
            let abs_y = parent_abs_y + b.y;
            if (b.dirty || changed_part(&controls[child_idx]).is_some())
                && rects_intersect(abs_x, abs_y, b.w, b.h, rect.0, rect.1, rect.2, rect.3) {
                return true;
            }
            let (child_abs_x, child_abs_y) = match controls[child_idx].kind() {
                ControlKind::ScrollView => {
                    let (sx, sy) = crate::controls::scroll_view::scroll_offsets(
                        controls,
                        controls[child_idx].id(),
                    );
                    (abs_x - sx, abs_y - sy)
                }
                ControlKind::Expander => (
                    abs_x,
                    abs_y + crate::controls::expander::HEADER_HEIGHT as i32,
                ),
                _ => (abs_x, abs_y),
            };
            if subtree_has_dirty_in_rect(controls, cid, child_abs_x, child_abs_y, rect) {
                return true;
            }
        }
    }
    false
}

pub(crate) fn scroll_exposed_rects(d: ScrollBlitDamage) -> [Option<(i32, i32, u32, u32)>; 2] {
    let mut rects = [None, None];
    if d.dy > 0 {
        let h = (d.dy as u32).min(d.view_h);
        rects[0] = Some((d.abs_x, d.abs_y + d.view_h as i32 - h as i32, d.view_w, h));
    } else if d.dy < 0 {
        let h = ((-d.dy) as u32).min(d.view_h);
        rects[0] = Some((d.abs_x, d.abs_y, d.view_w, h));
    }
    if d.dx > 0 {
        let w = (d.dx as u32).min(d.view_w);
        rects[1] = Some((d.abs_x + d.view_w as i32 - w as i32, d.abs_y, w, d.view_h));
    } else if d.dx < 0 {
        let w = ((-d.dx) as u32).min(d.view_w);
        rects[1] = Some((d.abs_x, d.abs_y, w, d.view_h));
    }
    rects
}

pub(crate) fn scroll_chrome_rects(
    controls: &[Box<dyn Control>],
    d: ScrollBlitDamage,
) -> [Option<(i32, i32, u32, u32)>; 2] {
    let mut rects = [None, None];
    let Some(idx) = control::find_idx(controls, d.id) else {
        return rects;
    };
    let Some(sv) = control::cast_ref::<crate::controls::scroll_view::ScrollView>(
        &controls[idx],
        ControlKind::ScrollView,
    ) else {
        return rects;
    };
    if let Some((x, y, w, h)) = sv.vertical_bar_rect() {
        rects[0] = Some((d.abs_x + x, d.abs_y + y, w, h));
    }
    if let Some((x, y, w, h)) = sv.horizontal_bar_rect() {
        rects[1] = Some((d.abs_x + x, d.abs_y + y, w, h));
    }
    rects
}

pub(crate) fn blit_back_buffer_scroll(back_buf: *mut u32, stride: u32, height: u32, d: ScrollBlitDamage) {
    if back_buf.is_null() || stride == 0 || height == 0 {
        return;
    }

    let scale = crate::theme::scale_factor();
    let (vx, vw) = crate::dpi::clip(d.abs_x, d.view_w, stride, scale);
    let (vy, vh) = crate::dpi::clip(d.abs_y, d.view_h, height, scale);
    let dx = crate::theme::scale_i32(d.dx);
    let dy = crate::theme::scale_i32(d.dy);
    let abs_dx = dx.abs() as u32;
    let abs_dy = dy.abs() as u32;
    if vw == 0 || vh == 0 || abs_dx >= vw || abs_dy >= vh {
        return;
    }

    let copy_w = vw - abs_dx;
    let copy_h = vh - abs_dy;
    let (src_x, dst_x) = if dx > 0 { (vx + dx, vx) } else { (vx, vx - dx) };
    let (src_y, dst_y) = if dy > 0 { (vy + dy, vy) } else { (vy, vy - dy) };

    unsafe {
        if dst_y > src_y {
            for row in (0..copy_h).rev() {
                let src = (src_y as u32 + row) as usize * stride as usize + src_x as usize;
                let dst = (dst_y as u32 + row) as usize * stride as usize + dst_x as usize;
                core::ptr::copy(back_buf.add(src), back_buf.add(dst), copy_w as usize);
            }
        } else {
            for row in 0..copy_h {
                let src = (src_y as u32 + row) as usize * stride as usize + src_x as usize;
                let dst = (dst_y as u32 + row) as usize * stride as usize + dst_x as usize;
                core::ptr::copy(back_buf.add(src), back_buf.add(dst), copy_w as usize);
            }
        }
    }
}

pub(crate) fn sync_rendered_scroll_offsets(controls: &mut [Box<dyn Control>], id: ControlId) {
    let Some(idx) = control::find_idx(controls, id) else {
        return;
    };
    if controls[idx].kind() == ControlKind::ScrollView {
        if let Some(sv) = control::cast_mut::<crate::controls::scroll_view::ScrollView>(
            &mut controls[idx],
            ControlKind::ScrollView,
        ) {
            sv.sync_rendered_scroll_offsets();
        }
    }
    let children: Vec<u32> = controls[idx].children().to_vec();
    for &cid in &children {
        sync_rendered_scroll_offsets(controls, cid);
    }
}

/// Walk the control tree, compute absolute positions, and union dirty controls'
/// bounding rects into `cw.dirty_rect`. If the root Window control itself is dirty,
/// forces a full-window redraw (dirty_rect = None).
pub(crate) fn collect_dirty_rects(
    controls: &[Box<dyn Control>],
    id: ControlId,
    parent_abs_x: i32,
    parent_abs_y: i32,
    cw: &mut crate::CompWindow,
) {
    let idx = match control::find_idx(controls, id) {
        Some(i) => i,
        None => return,
    };
    let b = controls[idx].base();
    let abs_x = parent_abs_x + b.x;
    let abs_y = parent_abs_y + b.y;

    if b.dirty {
        cw.dirty = true;

        // If the top-level Window control itself is dirty, force full redraw
        // (covers resize, theme changes, initial render).
        if controls[idx].kind() == ControlKind::Window {
            cw.dirty_rect = None;
            return; // No need to recurse — full render
        }

        // Union current bounds with dirty rect
        cw.dirty_rect = Some(union_rect(cw.dirty_rect, abs_x, abs_y, b.w, b.h));

        // If position or size changed, also union the old bounds to repaint the vacated area.
        if b.prev_x != b.x || b.prev_y != b.y || b.prev_w != b.w || b.prev_h != b.h {
            let prev_abs_x = parent_abs_x + b.prev_x;
            let prev_abs_y = parent_abs_y + b.prev_y;
            cw.dirty_rect = Some(union_rect(
                cw.dirty_rect,
                prev_abs_x,
                prev_abs_y,
                b.prev_w,
                b.prev_h,
            ));
        }
    }

    // A control can shrink or move and then hide before the next frame.
    // Repaint both bounds above, but skip its contents and children.
    if !controls[idx].visible() {
        return;
    }

    if !b.dirty {
        if let Some((x, y, w, h)) = changed_part(&controls[idx]) {
            cw.dirty = true;
            cw.dirty_rect = Some(union_rect(cw.dirty_rect, abs_x + x, abs_y + y, w, h));
        }
        if let Some(sv) = control::cast_ref::<crate::controls::scroll_view::ScrollView>(
            &controls[idx],
            ControlKind::ScrollView,
        )
        .filter(|sv| sv.bars_changed)
        {
            for (x, y, w, h) in [sv.vertical_bar_rect(), sv.horizontal_bar_rect()]
                .into_iter()
                .flatten()
            {
                cw.dirty = true;
                cw.dirty_rect = Some(union_rect(cw.dirty_rect, abs_x + x, abs_y + y, w, h));
            }
        }
    }

    let children: Vec<u32> = controls[idx].children().to_vec();

    // Handle ScrollView offset for child absolute positions
    let (child_abs_x, child_abs_y) = match controls[idx].kind() {
        ControlKind::ScrollView => {
            let (sx, sy) =
                crate::controls::scroll_view::scroll_offsets(controls, controls[idx].id());
            (abs_x - sx, abs_y - sy)
        }
        ControlKind::Expander => (
            abs_x,
            abs_y + crate::controls::expander::HEADER_HEIGHT as i32,
        ),
        _ => (abs_x, abs_y),
    };

    for &cid in &children {
        collect_dirty_rects(controls, cid, child_abs_x, child_abs_y, cw);
    }
}

/// Part of a control that changed while the rest is up to date: what a program
/// painted on a canvas, or the rings of busy tabs.
pub(crate) fn changed_part(control: &Box<dyn Control>) -> Option<(i32, i32, u32, u32)> {
    if let Some(bar) = control::cast_ref::<crate::controls::tabbar::TabBar>(control, ControlKind::TabBar) {
        return bar.busy.changed_part();
    }
    control::cast_ref::<crate::controls::canvas::Canvas>(control, ControlKind::Canvas)?.changed_part()
}

pub(crate) fn clear_back_buffer_rect(
    back_buf: *mut u32,
    stride: u32,
    height: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
) {
    if back_buf.is_null() || w == 0 || h == 0 || stride == 0 || height == 0 {
        return;
    }
    let x0 = x.max(0) as u32;
    let y0 = y.max(0) as u32;
    let x1 = (x + w as i32).max(0) as u32;
    let y1 = (y + h as i32).max(0) as u32;
    let x1 = x1.min(stride);
    let y1 = y1.min(height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for row in y0..y1 {
        let off = row as usize * stride as usize + x0 as usize;
        let count = (x1 - x0) as usize;
        unsafe {
            core::ptr::write_bytes(back_buf.add(off), 0, count);
        }
    }
}

/// Finds out which part of every window has to be painted again. Walks the
/// controls only after one of them was marked.
pub(crate) fn collect_damage(st: &mut AnyuiState) {
    if st.needs_repaint {
        for wi in 0..st.windows.len() {
            let win_id = st.windows[wi];
            let cw = &mut st.comp_windows[wi];
            // New/replaced surfaces start empty. A control invalidated in
            // this event batch must not narrow that first full repaint.
            // Drawing consumes and clears damage only after painting.
            if cw.dirty && cw.dirty_rect.is_none() {
                continue;
            }
            collect_dirty_rects(&st.controls, win_id, 0, 0, cw);
        }
        st.needs_repaint = false;
    }
}
