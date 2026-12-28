//! Paints the tree of controls into the buffer of a window.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::control::{Control, ControlId, ControlKind, self};
use crate::event_loop::damage::rects_intersect;

/// Render the control tree, optionally skipping controls outside `dirty_rect`.
/// When `dirty_rect` is `Some`, only controls whose bounds intersect the dirty
/// region are rendered — all other controls retain their pixels from the
/// previous frame in the persistent back buffer.
pub(crate) fn render_tree(
    controls: &[Box<dyn Control>],
    id: ControlId,
    surface: &crate::draw::Surface,
    parent_abs_x: i32,
    parent_abs_y: i32,
    dirty_rect: Option<(i32, i32, u32, u32)>,
) {
    let idx = match control::find_idx(controls, id) {
        Some(i) => i,
        None => return,
    };

    if !controls[idx].visible() {
        return;
    }

    let (cx, cy) = controls[idx].position();
    let abs_x = parent_abs_x + cx;
    let abs_y = parent_abs_y + cy;
    let (cw, ch) = controls[idx].size();

    // Skip entire subtree if this control doesn't intersect the dirty rect.
    // The back buffer retains pixels from the previous frame, so unchanged
    // controls don't need to be redrawn.
    if let Some((dx, dy, dw, dh)) = dirty_rect {
        if !rects_intersect(abs_x, abs_y, cw, ch, dx, dy, dw, dh) {
            return;
        }
    }

    crate::theme::with_scheme(controls[idx].base().scheme, || {
        render_visible(controls, idx, surface, parent_abs_x, parent_abs_y, dirty_rect)
    });
}

fn render_visible(
    controls: &[Box<dyn Control>],
    idx: usize,
    surface: &crate::draw::Surface,
    parent_abs_x: i32,
    parent_abs_y: i32,
    dirty_rect: Option<(i32, i32, u32, u32)>,
) {
    let id = controls[idx].id();
    let (cx, cy) = controls[idx].position();
    let (abs_x, abs_y) = (parent_abs_x + cx, parent_abs_y + cy);
    let (cw, ch) = controls[idx].size();
    if controls[idx].kind() == ControlKind::AntiAliasFilterContainer {
        render_antialias_filter_container(
            controls,
            idx,
            surface,
            parent_abs_x,
            parent_abs_y,
            dirty_rect,
        );
        return;
    }

    // ScrollView: skip initial render — scrollbar is drawn after children
    // so it isn't painted over by content.
    if controls[idx].kind() != ControlKind::ScrollView {
        controls[idx].render(surface, parent_abs_x, parent_abs_y);
    } else if let Some(color) = crate::controls::scroll_view::background(controls, idx) {
        if color >> 24 != 0 {
            let p = crate::draw::scale_bounds(parent_abs_x, parent_abs_y, cx, cy, cw, ch);
            crate::draw::fill_rect(surface, p.x, p.y, p.w, p.h, color);
        }
    }

    let child_abs_x = abs_x;
    let child_abs_y = abs_y;

    let children: Vec<u32> = controls[idx].children().to_vec();
    // Skip children if this is a collapsed Expander
    if controls[idx].kind() == ControlKind::Expander && controls[idx].base().state == 0 {
        return;
    }
    // ScrollView: offset children by -scroll_y and clip to viewport
    // Expander: offset children by +HEADER_HEIGHT (below header)
    let (child_abs_x, child_abs_y, child_surface, sv_cull) = match controls[idx].kind() {
        ControlKind::Toolbar => {
            let p = crate::draw::scale_bounds(0, 0, abs_x, abs_y, cw, ch);
            (child_abs_x, child_abs_y, surface.with_clip(p.x, p.y, p.w, p.h),
                Some((abs_x, abs_y, cw as i32, ch as i32)))
        }
        ControlKind::ScrollView => {
            // Logical coords for the ScrollView viewport
            let sv_x = parent_abs_x + controls[idx].base().x;
            let sv_y = parent_abs_y + controls[idx].base().y;
            let (sv_w, sv_h) = crate::controls::scroll_view::viewport_size(controls, id);
            let (sx, sy) = crate::controls::scroll_view::scroll_offsets(controls, id);
            // Scale to physical for the Surface clip rect
            let p = crate::draw::scale_bounds(0, 0, sv_x, sv_y, sv_w, sv_h);
            (
                child_abs_x - sx,
                child_abs_y - sy,
                surface.with_clip(p.x, p.y, p.w, p.h),
                Some((sv_x, sv_y, sv_w as i32, sv_h as i32)),
            )
        }
        ControlKind::Expander => (
            child_abs_x,
            child_abs_y + crate::controls::expander::HEADER_HEIGHT as i32,
            *surface,
            None,
        ),
        _ => (child_abs_x, child_abs_y, *surface, None),
    };
    for &cid in &children {
        // Viewport culling: skip children completely outside the ScrollView viewport.
        if let Some((vis_left, vis_top, vis_w, vis_h)) = sv_cull {
            if let Some(ci) = control::find_idx(controls, cid) {
                let (cx, cy) = controls[ci].position();
                let (c_w, c_h) = controls[ci].size();
                let child_left = child_abs_x + cx;
                let child_right = child_left + c_w as i32;
                let child_top = child_abs_y + cy;
                let child_bottom = child_top + c_h as i32;
                let vis_right = vis_left + vis_w;
                let vis_bottom = vis_top + vis_h;
                if child_right < vis_left
                    || child_left > vis_right
                    || child_bottom < vis_top
                    || child_top > vis_bottom
                {
                    continue;
                }
            }
        }
        render_tree(
            controls,
            cid,
            &child_surface,
            child_abs_x,
            child_abs_y,
            dirty_rect,
        );
    }

    // ScrollView: render scrollbar AFTER children so it isn't painted over.
    // Clip to the ScrollView's own physical bounds so the scrollbar never
    // bleeds outside the container (e.g. over DOCK_BOTTOM siblings).
    if controls[idx].kind() == ControlKind::ScrollView {
        let (cx, cy) = controls[idx].position();
        let (cw, ch) = controls[idx].size();
        let p = crate::draw::scale_bounds(parent_abs_x, parent_abs_y, cx, cy, cw, ch);
        let sv_surface = surface.with_clip(p.x, p.y, p.w, p.h);
        controls[idx].render(&sv_surface, parent_abs_x, parent_abs_y);
    }
}

fn render_antialias_filter_container(
    controls: &[Box<dyn Control>],
    idx: usize,
    surface: &crate::draw::Surface,
    parent_abs_x: i32,
    parent_abs_y: i32,
    _dirty_rect: Option<(i32, i32, u32, u32)>,
) {
    let b = controls[idx].base();
    if b.w == 0 || b.h == 0 {
        return;
    }

    let p = crate::draw::scale_bounds(parent_abs_x, parent_abs_y, b.x, b.y, b.w, b.h);
    if p.w == 0 || p.h == 0 {
        return;
    }

    let pixel_count = (p.w as usize).saturating_mul(p.h as usize);
    if pixel_count == 0 || pixel_count > 16 * 1024 * 1024 {
        return;
    }

    let mut pixels = alloc::vec![0u32; pixel_count];
    let offscreen = crate::draw::Surface::new(pixels.as_mut_ptr(), p.w, p.h);

    // Render the container itself with its logical origin mapped to (0, 0).
    controls[idx].render(&offscreen, -b.x, -b.y);

    let children: Vec<u32> = controls[idx].children().to_vec();
    for &cid in &children {
        // The offscreen subtree must be complete; the outer dirty rect only
        // decides whether this container is rendered at all.
        render_tree(controls, cid, &offscreen, 0, 0, None);
    }

    let strength = if b.style.filter_strength == 0 {
        96
    } else {
        b.style.filter_strength.clamp(0, 255)
    };
    let quality = b.style.filter_quality.clamp(1, 3);
    if strength > 0 {
        for _ in 0..quality {
            antialias_edge_pass(&mut pixels, p.w as usize, p.h as usize, strength);
        }
    }

    crate::draw::blit_argb(surface, p.x, p.y, p.w, p.h, &pixels);
}

fn antialias_edge_pass(pixels: &mut [u32], w: usize, h: usize, strength: u32) {
    if w < 3 || h < 3 || pixels.len() < w.saturating_mul(h) {
        return;
    }

    let src = pixels.to_vec();
    let mix = strength.min(255);
    let keep = 255 - mix;

    for y in 1..h - 1 {
        let row = y * w;
        for x in 1..w - 1 {
            let i = row + x;
            let c = src[i];
            let a = (c >> 24) & 0xFF;
            let n0 = src[i - 1];
            let n1 = src[i + 1];
            let n2 = src[i - w];
            let n3 = src[i + w];
            let a0 = (n0 >> 24) & 0xFF;
            let a1 = (n1 >> 24) & 0xFF;
            let a2 = (n2 >> 24) & 0xFF;
            let a3 = (n3 >> 24) & 0xFF;
            let min_a = a.min(a0).min(a1).min(a2).min(a3);
            let max_a = a.max(a0).max(a1).max(a2).max(a3);

            if max_a - min_a < 96 {
                continue;
            }

            let avg_a = (a0 + a1 + a2 + a3) / 4;
            let avg_r = (((n0 >> 16) & 0xFF)
                + ((n1 >> 16) & 0xFF)
                + ((n2 >> 16) & 0xFF)
                + ((n3 >> 16) & 0xFF))
                / 4;
            let avg_g =
                (((n0 >> 8) & 0xFF) + ((n1 >> 8) & 0xFF) + ((n2 >> 8) & 0xFF) + ((n3 >> 8) & 0xFF))
                    / 4;
            let avg_b = ((n0 & 0xFF) + (n1 & 0xFF) + (n2 & 0xFF) + (n3 & 0xFF)) / 4;

            let r = ((c >> 16) & 0xFF) * keep + avg_r * mix;
            let g = ((c >> 8) & 0xFF) * keep + avg_g * mix;
            let b = (c & 0xFF) * keep + avg_b * mix;
            let out_a = a * keep + avg_a * mix;

            pixels[i] = ((out_a / 255) << 24) | ((r / 255) << 16) | ((g / 255) << 8) | (b / 255);
        }
    }
}
