// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! When a page is laid out and painted again after a change.

use super::*;

const MAX_BACKGROUND_RENDERS_PER_FLUSH: usize = 2;
const RELAYOUT_FOLLOWUP_DELAY_MS: u32 = 16;
const IMAGE_REPAINT_BURST_DELAY_MS: u32 = 64;

#[derive(Clone, Copy)]
pub(crate) enum RenderSchedule {
    Immediate,
    Debounced,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RenderWork {
    None,
    Paint,
    Layout,
}

/// Resize the active tab's webview to match the content area.
pub(crate) fn resize_active_webview_now() {
    crate::start_page::resize();
    let st = state();
    let (w, h) = st.content_view.get_size();
    if w <= 0 || h <= 0 || st.active_tab >= st.tabs.len() {
        return;
    }
    // Fullscreen video uses its own canvas. Relayout of the hidden page
    // can collapse its scroll range while the script worker owns the DOM.
    let index = st.active_tab;
    let tab = &mut st.tabs[index];
    if !tab.media.as_ref().is_some_and(media::Player::has_overlay) {
        let scale = ui_lib::theme::get_scale_factor();
        let density_changed = tab.webview.scale_percent() != scale;
        if density_changed && tab.js_worker_busy {
            // The worker still owns the DOM needed for image selection.
            schedule_active_webview_resize(50);
            return;
        }
        tab.webview.resize_scaled(w, h, scale);
        if density_changed {
            tab.density_images_pending = true;
            refresh_density_images(index);
            crate::schedule_js_runtime_timer();
        }
    }
    media::fullscreen::repaint();
}

/// A resize can change currentSrc while navigation still owns the network
/// generation. Only resume discovery if the previous document survives.
pub(crate) fn refresh_density_images(index: usize) {
    let tab = &mut state().tabs[index];
    if !tab.density_images_pending
        || matches!(tab.load_state.phase, PageLoadPhase::FetchingDocument | PageLoadPhase::Failed)
        || tab.js_worker_busy || tab.webview.dom().is_none()
    {
        return;
    }
    let Some(url) = tab.current_url.clone() else { return };
    tab.density_images_pending = false;
    if url.scheme == "file" {
        if tab::load_local_images(index, &url.path) {
            state().tabs[index].webview.relayout();
        }
    } else {
        resources::queue_images(&url, index, false);
        promote_viewport_deferred_images_for_tab(index);
        pump_deferred_images_for_tab(index);
    }
}

pub(crate) fn active_tab_has_viewport_size_mismatch() -> bool {
    let st = state();
    if st.active_tab >= st.tabs.len() {
        return false;
    }
    let (w, h) = st.content_view.get_size();
    if w <= 0 || h <= 0 {
        return false;
    }
    let webview = &st.tabs[st.active_tab].webview;
    webview.viewport_width() != w || webview.viewport_height() != h
        || webview.scale_percent() != ui_lib::theme::get_scale_factor()
}

pub(crate) fn active_tab_allows_expensive_resize() -> bool {
    let st = state();
    if st.active_tab >= st.tabs.len() {
        return false;
    }
    let tab = &st.tabs[st.active_tab];
    !tab.is_loading && tab.load_state.phase != PageLoadPhase::LoadingSubresources
}

pub(crate) fn flush_deferred_resize_if_ready() {
    let should_apply = {
        let st = state();
        st.deferred_resize_pending && active_tab_allows_expensive_resize()
    };
    if !should_apply {
        return;
    }
    let st = state();
    st.deferred_resize_pending = false;
    crate::surf_log!("[surf] applying deferred resize after load phase");
    resize_active_webview_now();
    ensure_anim_timer();
}

/// Debounce expensive webview resize work during window drags.
pub(crate) fn schedule_active_webview_resize(delay_ms: u32) {
    let st = state();
    if st.resize_timer != 0 {
        ui_lib::kill_timer(st.resize_timer);
        st.resize_timer = 0;
    }
    st.resize_timer = ui_lib::set_timer(delay_ms, || {
        let st = state();
        let timer_id = st.resize_timer;
        st.resize_timer = 0;
        defer_kill_timer(timer_id);
        if !active_tab_allows_expensive_resize() && !active_tab_has_viewport_size_mismatch() {
            crate::surf_log!("[surf] deferring resize until active load settles");
            let st = state();
            st.deferred_resize_pending = true;
            schedule_active_webview_resize(250);
            return;
        }
        resize_active_webview_now();
        ensure_anim_timer();
    });
}

pub(crate) fn render_delay_ms_for(tab_index: usize, work: RenderWork) -> u32 {
    let st = state();
    if tab_index >= st.tabs.len() {
        return 120;
    }
    let active = tab_index == st.active_tab;
    let phase = st.tabs[tab_index].load_state.phase;
    if active
        && work == RenderWork::Paint
        && (!st.tabs[tab_index].deferred_images_inflight.is_empty()
            || !st.tabs[tab_index].deferred_images.is_empty()
            || net_worker::result_mailboxes_pending())
    {
        return IMAGE_REPAINT_BURST_DELAY_MS;
    }
    match (active, work, phase) {
        (true, RenderWork::Paint, _) => 16,
        (true, RenderWork::Layout, PageLoadPhase::FetchingDocument)
        | (true, RenderWork::Layout, PageLoadPhase::ParsingDocument)
        | (true, RenderWork::Layout, PageLoadPhase::LoadingSubresources) => 24,
        (true, RenderWork::Layout, _) => 48,
        (_, RenderWork::Paint, _) => 80,
        _ => 120,
    }
}

pub(crate) fn schedule_render_flush(delay_ms: u32) {
    let st = state();
    let now = anyos_std::sys::uptime_ms();
    let new_due_ms = now.wrapping_add(delay_ms);

    if st.relayout_timer != 0 && st.relayout_due_ms != 0 {
        let current_remaining = st.relayout_due_ms.wrapping_sub(now);
        let new_remaining = new_due_ms.wrapping_sub(now);
        if current_remaining <= new_remaining {
            return;
        }
        ui_lib::kill_timer(st.relayout_timer);
        st.relayout_timer = 0;
    }
    st.relayout_timer = ui_lib::set_timer(delay_ms, flush_relayout);
    st.relayout_due_ms = new_due_ms;
}

/// Mark a tab as needing a relayout and start the debounce timer if not
/// already running.  The actual relayout happens in `flush_relayout()`.
pub(crate) fn request_render(tab_index: usize, work: RenderWork, schedule: RenderSchedule) {
    let st = state();
    if tab_index < st.render_dirty.len() {
        let current = st.render_dirty[tab_index];
        st.render_dirty[tab_index] = match (current, work) {
            (RenderWork::Layout, _) | (_, RenderWork::Layout) => RenderWork::Layout,
            (RenderWork::Paint, _) | (_, RenderWork::Paint) => RenderWork::Paint,
            _ => RenderWork::None,
        };
    }
    match schedule {
        RenderSchedule::Immediate => {
            flush_relayout_for_tab(tab_index);
        }
        RenderSchedule::Debounced => {
            let delay_ms = render_delay_ms_for(tab_index, work);
            schedule_render_flush(delay_ms);
        }
    }
    ensure_anim_timer();
}

pub(crate) fn request_layout_refresh(tab_index: usize) {
    request_render(tab_index, RenderWork::Layout, RenderSchedule::Debounced);
}

pub(crate) fn request_image_refresh(tab_index: usize) {
    // Image fetches often complete in long bursts on media-heavy pages. A
    // synchronous repaint per image makes the UI hitch continuously; mark the
    // tab paint-dirty and let the render timer coalesce many image arrivals
    // into one cached-layout repaint.
    request_render(tab_index, RenderWork::Paint, RenderSchedule::Debounced);
}

pub(crate) fn flush_relayout_for_tab(tab_idx: usize) {
    let st = state();
    if tab_idx >= st.tabs.len() || tab_idx >= st.render_dirty.len() {
        return;
    }
    let work = st.render_dirty[tab_idx];
    if work == RenderWork::None {
        return;
    }
    st.render_dirty[tab_idx] = RenderWork::None;
    let start_ms = anyos_std::sys::uptime_ms();
    match work {
        RenderWork::Layout => st.tabs[tab_idx].webview.relayout(),
        RenderWork::Paint => st.tabs[tab_idx].webview.repaint_from_cached_layout(),
        RenderWork::None => {}
    }
    if work == RenderWork::Layout && st.tabs[tab_idx].inline_svgs_wait {
        if let Some(base_url) = st.tabs[tab_idx].current_url.clone() {
            // Unchanged drawings stay, so this ends once all is known.
            if resources::queue_inline_svgs(&st.tabs[tab_idx].webview, &base_url, tab_idx) {
                request_layout_refresh(tab_idx);
            }
        }
    }
    if work == RenderWork::Layout && st.tabs[tab_idx].css_background_scan_pending {
        st.tabs[tab_idx].css_background_scan_pending = false;
        if let Some(base_url) = st.tabs[tab_idx].current_url.clone() {
            let queued = resources::queue_background_images(&base_url, tab_idx);
            if queued > 0 {
                crate::surf_log!(
                    "[surf] queued CSS background images after layout: tab={} count={}",
                    tab_idx,
                    queued
                );
            }
        }
    }
    if let Some(base_url) = st.tabs[tab_idx].current_url.clone() {
        resources::queue_wanted_fonts(&base_url, tab_idx);
    }
    if work == RenderWork::Layout {
        if let Some(base_url) = st.tabs[tab_idx].current_url.clone() {
            let queued = resources::queue_iframe_snapshots(&base_url, tab_idx);
            if queued > 0 {
                crate::surf_log!(
                    "[surf] queued iframe snapshots after layout: tab={} count={}",
                    tab_idx,
                    queued
                );
            }
        }
        let _ = promote_viewport_deferred_images_for_tab(tab_idx);
    }
    let elapsed_ms = anyos_std::sys::uptime_ms().wrapping_sub(start_ms);
    crate::surf_log!(
        "[surf] render flush done: tab={} work={} elapsed={}ms",
        tab_idx,
        match work {
            RenderWork::Layout => "layout",
            RenderWork::Paint => "paint",
            RenderWork::None => "none",
        },
        elapsed_ms
    );
}

pub(crate) fn flush_pending_render_before_scripts(tab_index: usize) {
    let should_flush = {
        let st = state();
        tab_index < st.render_dirty.len() && st.render_dirty[tab_index] != RenderWork::None
    };
    if should_flush {
        crate::surf_log!(
            "[surf] flushing pending render before blocking scripts: tab={}",
            tab_index
        );
        flush_relayout_for_tab(tab_index);
    }
}

/// Debounce callback: perform one relayout per dirty tab, then clear flags
/// and stop the timer.
pub(crate) fn flush_relayout() {
    let st = state();
    let timer_id = st.relayout_timer;
    st.relayout_timer = 0;
    st.relayout_due_ms = 0;
    defer_kill_timer(timer_id);
    if scroll_interaction_hot() {
        schedule_render_flush(SCROLL_INTERACTION_GRACE_MS);
        return;
    }
    let mut any_dirty = false;
    let active_tab = st.active_tab;
    let mut background_renders = 0usize;

    if active_tab < st.render_dirty.len() && st.render_dirty[active_tab] != RenderWork::None {
        flush_relayout_for_tab(active_tab);
    }

    for tab_idx in 0..st.render_dirty.len() {
        if tab_idx == active_tab {
            continue;
        }
        if st.render_dirty[tab_idx] != RenderWork::None {
            if background_renders >= MAX_BACKGROUND_RENDERS_PER_FLUSH {
                any_dirty = true;
                continue;
            }
            flush_relayout_for_tab(tab_idx);
            background_renders += 1;
        }
    }

    // Check if new dirty flags were set during the relayouts above
    // (unlikely but possible if relayout triggers further resource loads).
    for &d in &st.render_dirty {
        if d != RenderWork::None {
            any_dirty = true;
            break;
        }
    }

    if any_dirty {
        schedule_render_flush(RELAYOUT_FOLLOWUP_DELAY_MS);
    }
}
