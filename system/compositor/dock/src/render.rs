//! Dock rendering, hit testing, magnification, and position-aware layout.

use alloc::vec;
use alloc::vec::Vec;

use crate::framebuffer::Framebuffer;
use crate::settings::{DockSettings, POS_BOTTOM, POS_LEFT};
use crate::theme::*;
use crate::types::DockItem;

/// Drag-and-drop state passed to the renderer.
pub struct DragInfo {
    pub source_idx: usize,
    pub mouse_x: i32,
    pub mouse_y: i32,
}

/// Render state passed from main loop to renderer each frame.
pub struct RenderState<'a> {
    pub window: &'a libanyui_client::Window,
    pub last_glass: &'a core::cell::Cell<(i32, i32, u32, u32, u32)>,
    pub hover_idx: Option<usize>,
    pub bounce_items: &'a [(usize, u32)],
    pub progress: &'a crate::progress::Tasks,
    pub now: u32,
    pub drag: Option<DragInfo>,
    /// Mouse position along the dock axis (X for bottom, Y for left/right).
    pub mouse_along: i32,
    /// Magnification progress 0..1000 (animated ramp-in/out).
    pub mag_progress: i32,
    pub settings: &'a DockSettings,
    /// Whether the dock is in keyboard focus mode (draws focus ring on hover_idx).
    pub kb_focus: bool,
    pub pressed: bool,
}

fn draw_progress(fb: &mut Framebuffer, rs: &RenderState, item: &DockItem, x: i32, y: i32, size: u32) {
    use anyos_std::dock::Progress;
    if !item.running { return; }
    let progress = rs.progress.visible(item.tid);
    let color = match progress {
        Progress::Hidden => return,
        Progress::Error(_) => 0xffff6259,
        Progress::Paused(_) => 0xffffcb49,
        Progress::Busy | Progress::Normal(_) => 0xfff9fcff,
    };
    let width = size * 4 / 5;
    let height = ((size + 8) / 16).max(2) * 2;
    let x = x + ((size - width) / 2) as i32;
    let y = y + (size - height - size / 14) as i32;
    fb.fill_rounded_rect(x, y, width, height, (height / 2) as i32, 0xe2232630);
    let (offset, fill) = crate::progress::segment(progress, width - 2, rs.now, anyos_std::sys::tick_hz());
    if fill > 0 {
        fb.fill_rounded_rect(x + 1 + offset as i32, y + 1, fill, height - 2, (height / 2 - 1) as i32, color);
    }
}

/// Compute bounce Y-offset for an icon being launched.
///
/// 3 bounces over 2000ms with decreasing amplitude (16, 10, 5 pixels).
fn bounce_offset(elapsed_ms: u32) -> i32 {
    if elapsed_ms >= 2000 {
        return 0;
    }
    let bounce_dur = 667u32;
    let bounce_idx = (elapsed_ms / bounce_dur).min(2);
    let t_in_bounce = elapsed_ms - bounce_idx * bounce_dur;
    let peak: i32 = match bounce_idx {
        0 => 16,
        1 => 10,
        _ => 5,
    };
    let t = t_in_bounce as i64;
    let d = bounce_dur as i64;
    let sine_approx = (4 * t * (d - t) * 1000 / (d * d)) as i32;
    peak * sine_approx / 1000
}

/// Compute magnified sizes for all icons using a bell-curve distance falloff.
///
/// Returns a Vec of rendered icon sizes (one per item).
fn compute_magnified_sizes(
    item_count: usize,
    geom: &DockGeometry,
    settings: &DockSettings,
    mouse_along: i32,
    mag_progress: i32,
    dock_origin: i32,
) -> Vec<u32> {
    let icon_size = geom.icon_size;

    if !settings.magnification || mag_progress <= 0 || item_count == 0 {
        return vec![icon_size; item_count];
    }

    let stride = (icon_size + geom.icon_spacing) as i32;
    let max_range = stride * 2;
    let max_extra = settings.mag_size as i32 - icon_size as i32;

    let mut sizes = Vec::with_capacity(item_count);
    for i in 0..item_count {
        // Center position of this icon along the dock axis
        let center = dock_origin + geom.h_padding as i32
            + i as i32 * stride
            + icon_size as i32 / 2;

        let distance = (center - mouse_along).abs();

        let extra = crate::motion::magnify(distance, max_range, max_extra, mag_progress);
        sizes.push(icon_size + extra);
    }

    // Do not push the outer icons off the screen when the base dock only
    // just fits. Rendering and hit-testing share this exact computation.
    let extra: u32 = sizes.iter().map(|size| size - icon_size).sum();
    let room = (dock_origin - 6).max(0) as u32 * 2;
    if extra > room {
        for size in &mut sizes {
            *size = icon_size + (*size - icon_size) * room / extra;
        }
    }

    sizes
}

fn draw_selection(fb: &mut Framebuffer, rs: &RenderState, i: usize, x: i32, y: i32, size: u32) {
    if rs.hover_idx != Some(i) { return; }
    let radius = (size / 4).clamp(6, 24) as i32;
    let colour = if rs.kb_focus {
        indicator_color()
    } else if rs.pressed {
        0x980A84FF
    } else if is_light() {
        0x361A5797
    } else {
        0x38FFFFFF
    };
    fb.fill_rounded_rect(x - 4, y - 4, size + 8, size + 8, radius + 3, colour);
    if rs.kb_focus {
        fb.fill_rounded_rect(x - 2, y - 2, size + 4, size + 4, radius + 1, dock_bg());
    }
}

/// Draw a soft shadow around a rounded rectangle (4 steps for performance).
fn draw_shadow(fb: &mut Framebuffer, x: i32, y: i32, w: u32, h: u32, r: i32, offset_y: i32, spread: i32, max_alpha: u32) {
    // 4 evenly spaced rings instead of `spread` (typically 12) — 3× faster
    let steps: i32 = 4;
    // Paint the outermost layer first, then build up the penumbra.
    for s in (1..=steps).rev() {
        let i = s * spread / steps;
        let alpha = max_alpha * (spread - i) as u32 / spread as u32;
        if alpha == 0 { continue; }
        let color = alpha << 24;
        fb.fill_rounded_rect(
            x - i,
            y - i + offset_y,
            w + 2 * i as u32,
            h + 2 * i as u32,
            r + i,
            color,
        );
    }
}

/// Choose the best icon source for rendering at a given draw size.
/// Uses icon_hires when available and draw_size > base icon_size.
fn pick_icon<'a>(item: &'a DockItem, draw_size: u32, base_size: u32) -> Option<&'a crate::types::Icon> {
    if draw_size > base_size {
        item.icon_hires.as_ref().or(item.icon.as_ref())
    } else {
        item.icon.as_ref()
    }
}

/// Compute effective icon size so that all items fit within `available` pixels.
/// Returns (effective_icon_size, effective_spacing). If everything fits at the
/// configured size, returns the original values unchanged.
fn fit_icon_size(item_count: u32, icon_size: u32, spacing: u32, h_padding: u32, available: u32) -> (u32, u32) {
    if item_count == 0 {
        return (icon_size, spacing);
    }
    let needed = item_count * icon_size
        + (if item_count > 1 { (item_count - 1) * spacing } else { 0 })
        + h_padding * 2;
    if needed <= available {
        return (icon_size, spacing);
    }
    // Shrink icon_size until it fits (spacing is recalculated from icon_size)
    let min_icon: u32 = 20;
    let mut is = icon_size;
    while is > min_icon {
        is -= 1;
        let sp = (is / 5).clamp(6, 14);
        let total = item_count * is
            + (if item_count > 1 { (item_count - 1) * sp } else { 0 })
            + h_padding * 2;
        if total <= available {
            return (is, sp);
        }
    }
    let sp = (min_icon / 5).clamp(6, 14);
    (min_icon, sp)
}

// ── Bottom dock rendering ───────────────────────────────────────────────────

pub fn render_dock(fb: &mut Framebuffer, items: &[DockItem], screen_w: u32, screen_h: u32, rs: &RenderState) {
    fb.clear();

    let item_count = items.len();
    if item_count == 0 {
        return;
    }

    let geom = geometry();

    match geom.position {
        POS_LEFT => render_vertical(fb, items, screen_w, screen_h, rs, true),
        POS_BOTTOM => render_horizontal(fb, items, screen_w, rs),
        _ => render_vertical(fb, items, screen_w, screen_h, rs, false), // POS_RIGHT
    }
}

// Only the pill is glass. Keep the tooltip area and shadow clear.
fn glass(rs: &RenderState, x: i32, y: i32, w: u32, h: u32, radius: i32) {
    let rect = (x, y, w, h, radius as u32);
    if rs.last_glass.replace(rect) != rect {
        libanyui_client::set_glass(rs.window, x, y, w, h, radius as u32);
    }
}

fn render_horizontal(fb: &mut Framebuffer, items: &[DockItem], screen_width: u32, rs: &RenderState) {
    let geom = geometry();
    let item_count = items.len();

    // Auto-shrink icons if they don't fit within the screen width (20px margin each side)
    let max_w = screen_width.saturating_sub(40);
    let (icon_size, spacing) = fit_icon_size(
        item_count as u32, geom.icon_size, geom.icon_spacing, geom.h_padding, max_w,
    );

    // Pill height based on effective icon size
    let pill_h = icon_size + 16;

    // Compute magnified sizes for layout
    let base_total_w = item_count as u32 * icon_size
        + (item_count as u32 - 1) * spacing
        + geom.h_padding * 2;
    let base_dock_x = (screen_width as i32 - base_total_w as i32) / 2;

    // Disable magnification when icons were auto-shrunk (wouldn't fit otherwise)
    let auto_shrunk = icon_size != geom.icon_size;
    let sizes = if rs.drag.is_some() || auto_shrunk {
        vec![icon_size; item_count]
    } else {
        compute_magnified_sizes(item_count, geom, rs.settings, rs.mouse_along, rs.mag_progress, base_dock_x)
    };

    // Total width uses magnified sizes + spacing between each pair
    let total_icon_w: u32 = sizes.iter().sum();
    let total_w = total_icon_w
        + if item_count > 1 { (item_count as u32 - 1) * spacing } else { 0 }
        + geom.h_padding * 2;

    let dock_x = (screen_width as i32 - total_w as i32) / 2;
    let dock_y = geom.margin as i32;

    // Border radius based on effective icon size
    let border_radius = ((icon_size * 2 / 5) as i32).clamp(10, 28);

    glass(rs, dock_x, dock_y, total_w, pill_h, border_radius);
    draw_shadow(fb, dock_x, dock_y, total_w, pill_h, border_radius, 2, 10, 32);
    if !libanyui_client::theme::glassy_active() {
        fb.fill_rounded_rect(dock_x - 1, dock_y - 1, total_w + 2, pill_h + 2, border_radius + 1, 0x46FFFFFF);
    }
    fb.fill_rounded_rect(dock_x, dock_y, total_w, pill_h, border_radius, dock_bg());

    // Top highlight line
    let hl_inset = border_radius as u32;
    if total_w > hl_inset * 2 {
        fb.highlight(dock_x + border_radius, dock_y, total_w - hl_inset * 2, true, COLOR_HIGHLIGHT);
    }

    let hz = anyos_std::sys::tick_hz().max(1);

    // Baseline: bottom of icons aligned to pill bottom - 8px
    let icon_baseline_y = dock_y + pill_h as i32 - 8;

    // Compute drag layout if active
    let drag_layout = rs.drag.as_ref().map(|d| {
        let drop_target = compute_drop_index_h(d.mouse_x, screen_width, items, d.source_idx, icon_size, spacing, geom.h_padding);
        let insert_at = if drop_target > d.source_idx { drop_target - 1 } else { drop_target };
        (d.source_idx, insert_at)
    });

    let mut dragged_icon_info: Option<(i32, &crate::types::Icon)> = None;
    let base_stride = (icon_size + spacing) as i32;

    if let Some((source_idx, gap_slot)) = drag_layout {
        // Drag mode: draw N-1 items with a gap (no magnification)
        let mut ix = dock_x + geom.h_padding as i32;
        let mut slot = 0usize;
        let mut gap_done = false;

        for (i, item) in items.iter().enumerate() {
            if i == source_idx {
                if let Some(ref icon) = item.icon {
                    let base_icon_y = icon_baseline_y - icon_size as i32;
                    dragged_icon_info = Some((base_icon_y, icon));
                }
                continue;
            }

            if !gap_done && slot == gap_slot {
                ix += base_stride;
                slot += 1;
                gap_done = true;
            }

            let base_icon_y = icon_baseline_y - icon_size as i32;
            let bounce_y = get_bounce_offset(i, rs.bounce_items, rs.now, hz);
            let icon_y = base_icon_y - bounce_y;

            if let Some(ref icon) = item.icon {
                fb.blit_icon(icon, ix, icon_y, icon_size, false);
            } else {
                fb.fill_rounded_rect(ix, icon_y, icon_size, icon_size, 10, 0xFF3C3C41);
            }

            draw_progress(fb, rs, item, ix, icon_y, icon_size);
            if item.running {
                let dot_x = ix + icon_size as i32 / 2;
                let dot_y = icon_baseline_y + 5;
                fb.fill_rounded_rect(dot_x - 5, dot_y - 2, 10, 3, 1, indicator_color());
            }

            // Keyboard focus highlight
            if rs.kb_focus && rs.hover_idx == Some(slot) {
                fb.fill_rounded_rect(ix - 4, icon_y - 4, icon_size + 8, icon_size + 8, 10, FOCUS_HIGHLIGHT);
            }

            ix += base_stride;
            slot += 1;
        }

        // Draw drag ghost
        if let Some(ref drag) = rs.drag {
            if let Some((base_y, icon)) = dragged_icon_info {
                let ghost_x = drag.mouse_x - icon_size as i32 / 2;
                fb.blit_icon(icon, ghost_x, base_y, icon_size, true);
                draw_progress(fb, rs, &items[drag.source_idx], ghost_x, base_y, icon_size);
            }
        }
    } else {
        // Normal mode with magnification
        // Each icon gets its own width slot; advance by draw_size + spacing
        let mut ix = dock_x + geom.h_padding as i32;

        for (i, item) in items.iter().enumerate() {
            let draw_size = sizes[i];

            // Icon grows UPWARD: bottom edge pinned to baseline
            let icon_y_base = icon_baseline_y - draw_size as i32;
            let bounce_y = get_bounce_offset(i, rs.bounce_items, rs.now, hz);
            let icon_y = icon_y_base - bounce_y;

            // Icon is centered within its draw_size slot
            let icon_x = ix;

            draw_selection(fb, rs, i, icon_x, icon_y, draw_size);
            if let Some(icon) = pick_icon(item, draw_size, icon_size) {
                fb.blit_icon(icon, icon_x, icon_y, draw_size, false);
            } else {
                fb.fill_rounded_rect(icon_x, icon_y, draw_size, draw_size, 10, 0xFF3C3C41);
            }

            draw_progress(fb, rs, item, icon_x, icon_y, draw_size);

            // Running indicator dot (at fixed baseline)
            if item.running {
                let dot_x = ix + draw_size as i32 / 2;
                let dot_y = icon_baseline_y + 5;
                fb.fill_rounded_rect(dot_x - 5, dot_y - 2, 10, 3, 1, indicator_color());
            }

            // Advance by THIS icon's magnified width + spacing
            ix += draw_size as i32 + spacing as i32;
        }
    }

    // Tooltip for hovered item (not during drag)
    if rs.drag.is_none() {
        if let Some(idx) = rs.hover_idx {
            if let Some(item) = items.get(idx) {
                let name = &item.name;
                let (tw, th) = anyos_std::ui::window::font_measure(FONT_ID, FONT_SIZE, name);
                let pill_w = tw + TOOLTIP_PAD * 2;
                let pill_tooltip_h = th + 8;

                // Compute center X of this icon by summing widths of preceding icons
                let mut cx = dock_x + geom.h_padding as i32;
                for j in 0..idx {
                    cx += sizes[j] as i32 + spacing as i32;
                }
                cx += sizes[idx] as i32 / 2;

                // Position tooltip above the magnified icon's top edge (constant gap)
                let icon_top_y = icon_baseline_y - sizes[idx] as i32;
                let pill_x = (cx - pill_w as i32 / 2).clamp(0, fb.width.saturating_sub(pill_w) as i32);
                let pill_y = icon_top_y - pill_tooltip_h as i32 - 4;

                fb.fill_rounded_rect(pill_x, pill_y, pill_w, pill_tooltip_h, 6, tooltip_bg());

                let text_x = pill_x + TOOLTIP_PAD as i32;
                let text_y = pill_y + ((pill_tooltip_h as i32 - th as i32) / 2);
                fb.draw_text(text_x, text_y, name, tooltip_text());
            }
        }
    }
}

fn render_vertical(fb: &mut Framebuffer, items: &[DockItem], _screen_w: u32, screen_h: u32, rs: &RenderState, is_left: bool) {
    let geom = geometry();
    let item_count = items.len();

    // Auto-shrink icons if they don't fit within the screen height (40px margin)
    let max_h = screen_h.saturating_sub(40);
    let (icon_size, spacing) = fit_icon_size(
        item_count as u32, geom.icon_size, geom.icon_spacing, geom.h_padding, max_h,
    );

    // Pill width based on effective icon size
    let pill_w = icon_size + 16;

    // Compute magnified sizes
    let base_total_h = item_count as u32 * icon_size
        + (item_count as u32 - 1) * spacing
        + geom.h_padding * 2;
    let base_dock_y = (screen_h as i32 - base_total_h as i32) / 2;

    // Disable magnification when icons were auto-shrunk
    let auto_shrunk = icon_size != geom.icon_size;
    let sizes = if rs.drag.is_some() || auto_shrunk {
        vec![icon_size; item_count]
    } else {
        compute_magnified_sizes(item_count, geom, rs.settings, rs.mouse_along, rs.mag_progress, base_dock_y)
    };

    // Total height uses magnified sizes + spacing
    let total_icon_h: u32 = sizes.iter().sum();
    let total_h = total_icon_h
        + if item_count > 1 { (item_count as u32 - 1) * spacing } else { 0 }
        + geom.h_padding * 2;

    let dock_y = (screen_h as i32 - total_h as i32) / 2;
    let dock_x = if is_left {
        EDGE_GAP
    } else {
        fb.width as i32 - pill_w as i32 - EDGE_GAP
    };

    // Border radius based on effective icon size
    let border_radius = ((icon_size * 2 / 5) as i32).clamp(10, 28);

    // Shadow + pill background (constant width)
    glass(rs, dock_x, dock_y, pill_w, total_h, border_radius);
    draw_shadow(fb, dock_x, dock_y, pill_w, total_h, border_radius, 1, 10, 32);
    if !libanyui_client::theme::glassy_active() {
        fb.fill_rounded_rect(dock_x - 1, dock_y - 1, pill_w + 2, total_h + 2, border_radius + 1, 0x46FFFFFF);
    }
    fb.fill_rounded_rect(dock_x, dock_y, pill_w, total_h, border_radius, dock_bg());

    // Side highlight line
    let hl_inset = border_radius as u32;
    if total_h > hl_inset * 2 {
        if is_left {
            fb.highlight(dock_x + pill_w as i32 - 1, dock_y + border_radius, total_h - hl_inset * 2, false, COLOR_HIGHLIGHT);
        } else {
            fb.highlight(dock_x, dock_y + border_radius, total_h - hl_inset * 2, false, COLOR_HIGHLIGHT);
        }
    }

    let hz = anyos_std::sys::tick_hz().max(1);

    // Baseline for icons: for left dock icons grow rightward, for right they grow leftward
    // Icon center X is fixed at pill center
    let icon_baseline_x_left = dock_x + 8; // 8px from left edge of pill
    let icon_baseline_x_right = dock_x + pill_w as i32 - 8; // 8px from right edge

    let mut iy = dock_y + geom.h_padding as i32;

    for (i, item) in items.iter().enumerate() {
        let draw_size = sizes[i];

        // Icon centered horizontally in the pill
        let icon_x = if is_left {
            icon_baseline_x_left
        } else {
            icon_baseline_x_right - draw_size as i32
        };
        let icon_y = iy;

        let bounce_x = get_bounce_offset(i, rs.bounce_items, rs.now, hz);
        let icon_x_final = if is_left { icon_x + bounce_x } else { icon_x - bounce_x };

        draw_selection(fb, rs, i, icon_x_final, icon_y, draw_size);
        if let Some(icon) = pick_icon(item, draw_size, icon_size) {
            fb.blit_icon(icon, icon_x_final, icon_y, draw_size, false);
        } else {
            fb.fill_rounded_rect(icon_x_final, icon_y, draw_size, draw_size, 10, 0xFF3C3C41);
        }

        draw_progress(fb, rs, item, icon_x_final, icon_y, draw_size);

        // Running indicator dot
        if item.running {
            let dot_y = iy + draw_size as i32 / 2;
            if is_left {
                let dot_x = dock_x + pill_w as i32 - 3;
                fb.fill_rounded_rect(dot_x - 1, dot_y - 5, 3, 10, 1, indicator_color());
            } else {
                let dot_x = dock_x + 3;
                fb.fill_rounded_rect(dot_x - 1, dot_y - 5, 3, 10, 1, indicator_color());
            }
        }

        // Advance by THIS icon's magnified height + spacing
        iy += draw_size as i32 + spacing as i32;
    }

    // Tooltip for hovered item
    if rs.drag.is_none() {
        if let Some(idx) = rs.hover_idx {
            if let Some(item) = items.get(idx) {
                let name = &item.name;
                let (tw, th) = anyos_std::ui::window::font_measure(FONT_ID, FONT_SIZE, name);
                let pill_tw = tw + TOOLTIP_PAD * 2;
                let pill_th = th + 8;

                // Compute center Y of this icon by summing heights of preceding icons
                let mut cy = dock_y + geom.h_padding as i32;
                for j in 0..idx {
                    cy += sizes[j] as i32 + spacing as i32;
                }
                cy += sizes[idx] as i32 / 2;

                let pill_ty = cy - pill_th as i32 / 2;

                // Position tooltip at constant gap from the magnified icon's outer edge
                let pill_tx = if is_left {
                    let icon_right = icon_baseline_x_left + sizes[idx] as i32;
                    icon_right + 4
                } else {
                    let icon_left = icon_baseline_x_right - sizes[idx] as i32;
                    icon_left - pill_tw as i32 - 4
                };

                fb.fill_rounded_rect(pill_tx, pill_ty, pill_tw, pill_th, 6, tooltip_bg());
                let text_x = pill_tx + TOOLTIP_PAD as i32;
                let text_y = pill_ty + ((pill_th as i32 - th as i32) / 2);
                fb.draw_text(text_x, text_y, name, tooltip_text());
            }
        }
    }
}

// ── Hit testing ──────────────────────────────────────────────────────────────

/// Hit-test a local coordinate against dock items. Returns item index if hit.
pub fn dock_hit_test(x: i32, y: i32, screen_w: u32, screen_h: u32, items: &[DockItem], settings: &DockSettings, mouse_along: i32, mag_progress: i32) -> Option<usize> {
    let geom = geometry();
    let item_count = items.len() as u32;
    if item_count == 0 {
        return None;
    }

    // Use the rendered sizes and centred origin, including magnification.
    // The old fixed-stride hit boxes selected neighbours near the ends.
    let horizontal = geom.position == POS_BOTTOM;
    let length = if horizontal { screen_w } else { screen_h };
    let (along, across) = if horizontal { (x, y) } else { (y, x) };
    let (size, spacing) = fit_icon_size(
        item_count, geom.icon_size, geom.icon_spacing, geom.h_padding, length.saturating_sub(40),
    );
    let thickness = size as i32 + 16;
    let first = match geom.position {
        POS_BOTTOM => geom.margin as i32,
        POS_LEFT => EDGE_GAP,
        _ => (geom.total_h + crate::TOOLTIP_EXTRA_W).min(screen_w) as i32 - thickness - EDGE_GAP,
    };
    let padding = geom.h_padding * 2 + (item_count - 1) * spacing;
    let base = (length as i32 - (padding + item_count * size) as i32) / 2;
    if size != geom.icon_size || mag_progress <= 0 || !settings.magnification {
        if across < first || across >= first + thickness {
            return None;
        }
        let offset = along - base - geom.h_padding as i32;
        let index = u32::try_from(offset).ok()? / (size + spacing);
        return (index < item_count).then_some(index as usize);
    }

    let sizes = compute_magnified_sizes(items.len(), geom, settings, mouse_along, mag_progress, base);
    let extent = padding + sizes.iter().sum::<u32>();
    let mut origin = (length as i32 - extent as i32) / 2 + geom.h_padding as i32;
    for (index, width) in sizes.iter().enumerate() {
        let extra = width.saturating_sub(size) as i32;
        let (lo, hi) = if geom.position == POS_LEFT {
            (first, first + thickness + extra)
        } else {
            (first - extra, first + thickness)
        };
        let next = origin + (*width + spacing) as i32;
        if along >= origin && along < next && across >= lo && across < hi {
            return Some(index);
        }
        origin = next;
    }
    None
}

// ── Drag helpers ─────────────────────────────────────────────────────────────

fn compute_drop_index_h(mouse_x: i32, screen_width: u32, items: &[DockItem], _source_idx: usize, icon_size: u32, spacing: u32, h_padding: u32) -> usize {
    let item_count = items.len() as u32;
    if item_count == 0 { return 0; }

    let total_width = item_count * icon_size
        + (item_count - 1) * spacing
        + h_padding * 2;
    let dock_x = (screen_width as i32 - total_width as i32) / 2;

    let local_x = mouse_x - dock_x - h_padding as i32;
    if local_x < 0 { return 0; }

    let item_stride = (icon_size + spacing) as i32;
    let slot = (local_x + item_stride / 2) / item_stride;
    (slot as usize).min(items.len())
}

/// Public wrapper for computing drop index (used by main.rs).
pub fn drag_drop_index(mouse_x: i32, mouse_y: i32, screen_w: u32, screen_h: u32, items: &[DockItem], source_idx: usize) -> usize {
    let geom = geometry();
    match geom.position {
        POS_LEFT | 2 /* POS_RIGHT */ => {
            let item_count = items.len() as u32;
            if item_count == 0 { return 0; }
            let max_h = screen_h.saturating_sub(40);
            let (icon_size, spacing) = fit_icon_size(item_count, geom.icon_size, geom.icon_spacing, geom.h_padding, max_h);
            let total_h = item_count * icon_size + (item_count - 1) * spacing + geom.h_padding * 2;
            let dock_y = (screen_h as i32 - total_h as i32) / 2;
            let local_y = mouse_y - dock_y - geom.h_padding as i32;
            if local_y < 0 { return 0; }
            let stride = (icon_size + spacing) as i32;
            let slot = (local_y + stride / 2) / stride;
            (slot as usize).min(items.len())
        }
        _ => {
            let item_count = items.len() as u32;
            let max_w = screen_w.saturating_sub(40);
            let (icon_size, spacing) = fit_icon_size(item_count, geom.icon_size, geom.icon_spacing, geom.h_padding, max_w);
            compute_drop_index_h(mouse_x, screen_w, items, source_idx, icon_size, spacing, geom.h_padding)
        }
    }
}

// ── Helpers ──────────────────────────────────────────────────────────────────

fn get_bounce_offset(i: usize, bounce_items: &[(usize, u32)], now: u32, hz: u32) -> i32 {
    bounce_items.iter()
        .find(|(idx, _)| *idx == i)
        .map(|(_, start)| {
            let elapsed_ms = now.wrapping_sub(*start) * 1000 / hz;
            bounce_offset(elapsed_ms)
        })
        .unwrap_or(0)
}
