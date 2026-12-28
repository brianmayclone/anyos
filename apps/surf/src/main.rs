// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Surf — a tabbed web browser for anyOS.
//!
//! Renders HTML pages with CSS styling, fetched over HTTP/1.1.
//! Uses libanyui for the UI chrome (toolbar, tabs, status bar) and
//! libwebview for HTML content rendering via real UI controls.

#![no_std]
#![no_main]

use core::fmt;
use core::sync::atomic::{AtomicU32, Ordering};

static SURF_LOG_START_MS: AtomicU32 = AtomicU32::new(u32::MAX);

pub(crate) fn surf_log_times() -> (u32, u32) {
    let now = anyos_std::sys::uptime_ms();
    if SURF_LOG_START_MS.load(Ordering::Relaxed) == u32::MAX {
        let _ =
            SURF_LOG_START_MS.compare_exchange(u32::MAX, now, Ordering::Relaxed, Ordering::Relaxed);
    }
    let start = SURF_LOG_START_MS.load(Ordering::Relaxed);
    (now, now.wrapping_sub(start))
}

pub(crate) fn surf_log_print(args: fmt::Arguments<'_>) {
    let (now_ms, elapsed_ms) = surf_log_times();
    let message = alloc::fmt::format(args);
    anyos_std::println!("[surf +{}ms @{}ms] {}", elapsed_ms, now_ms, libwebview::url_privacy::diagnostic(&message));
}

extern "C" fn deferred_kill_timer_cb(userdata: u64) {
    let timer_id = userdata as u32;
    if timer_id != 0 {
        ui_lib::kill_timer(timer_id);
    }
}

pub(crate) fn defer_kill_timer(timer_id: u32) {
    if timer_id != 0 {
        ui_lib::marshal_dispatch(deferred_kill_timer_cb, timer_id as u64);
    }
}

#[macro_export]
macro_rules! surf_log {
    ($($arg:tt)*) => {{
        $crate::surf_log_print(core::format_args!($($arg)*));
    }};
}

mod address;
mod address_field;
mod bookmarks;
mod downloads;
mod plain_document;
mod callbacks;
mod image_priority;
mod image_size;
mod keyboard;
mod local_address;
mod config;
mod deflate {
    use alloc::vec::Vec;

    const MAX_DECOMPRESSED_BODY_BYTES: usize = 64 * 1024 * 1024;

    pub(crate) fn decompress_gzip(data: &[u8]) -> Option<Vec<u8>> {
        libzip::gzip::gzip_decompress_with_limit(data, MAX_DECOMPRESSED_BODY_BYTES).ok()
    }

    pub(crate) use libzip::inflate::inflate as decompress_deflate;
    pub(crate) use libzip::zlib::zlib_decompress as decompress_zlib;
}
mod devtools;
mod cookie_file;
mod disk_writer;
mod debugger;
mod http;
mod js_worker;
mod event_source;
mod file_input;
mod net_worker;
mod page_numbers;
mod places;
mod resources;
mod svg_sprites;
mod settings;
mod script_order;
mod stylesheet_loads;
mod tab;
mod mailbox;
mod mailboxes;
mod memory;
mod media;
mod timer;
mod tls;
mod ui;
mod not_opened;
mod ws;

anyos_std::entry!(main);

extern crate libfont_client;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use anyos_std::i18n;

use crate::tab::PageLoadPhase;
use libanyui_client as ui_lib;
use ui_lib::Widget;

#[derive(Clone, Copy)]
enum RenderSchedule {
    Immediate,
    Debounced,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RenderWork {
    None,
    Paint,
    Layout,
}

const IMAGE_RESULTS_PER_TAB_BATCH: usize = 16;
const MIN_IMAGE_RESULTS_PER_UI_POLL: usize = 4;
const IMAGE_BURST_MIN_GRACE_MS: u32 = 48;
const MAX_RESULTS_PER_UI_POLL: usize = 24;
const RESULT_PROCESS_BUDGET_MS: u32 = 10;
const SCROLL_INTERACTION_GRACE_MS: u32 = 160;
const MAX_DEFERRED_IMAGE_INFLIGHT: usize = 12;
// A full background queue must not block a newly exposed viewport.
// The visible workers have a separate queue and can start these immediately.
const VISIBLE_IMAGE_RESERVE: usize = 4;
const DEFERRED_IMAGE_BATCH_SIZE: usize = 6;
const VIEWPORT_DEFERRED_IMAGE_BATCH_SIZE: usize = 8;
const IMAGE_RESULT_BACKLOG_DEFER_THRESHOLD: usize = 8;
const MAX_BACKGROUND_RENDERS_PER_FLUSH: usize = 2;
// A ready job runs on the JS worker. Yield to UI input between jobs,
// but do not wait an entire frame for each script in a document.
fn script_pump_delay_ms() -> u32 {
    if scroll_interaction_hot() { 16 } else { 1 }
}
const IDLE_TILE_PRERENDER_MIN_DELAY_MS: u32 = 32;
const JS_TIMER_CALLBACK_BUDGET: usize = 4;
const RELAYOUT_FOLLOWUP_DELAY_MS: u32 = 16;
const IMAGE_REPAINT_BURST_DELAY_MS: u32 = 64;
const NET_POLL_INTERVAL_MS: u32 = 250;
const NET_STALE_WAIT_EMPTY_POLLS: u32 = 20;
const JS_WORKER_POLL_INTERVAL_MS: u32 = 50;

fn debug_text_fingerprint(text: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for &b in text.as_bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn debug_text_prefix(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for ch in text.chars().take(max_chars) {
        match ch {
            '\n' | '\r' | '\t' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

fn phase_name(phase: PageLoadPhase) -> &'static str {
    match phase {
        PageLoadPhase::Idle => "idle",
        PageLoadPhase::FetchingDocument => "fetching_document",
        PageLoadPhase::ParsingDocument => "parsing_document",
        PageLoadPhase::LoadingSubresources => "loading_subresources",
        PageLoadPhase::Interactive => "interactive",
        PageLoadPhase::Failed => "failed",
    }
}

fn log_tab_load_state(tab_index: usize, reason: &str) {
    let st = state();
    if tab_index >= st.tabs.len() {
        crate::surf_log!(
            "[surf] state: tab={} reason={} <out-of-range tabs={}>",
            tab_index,
            reason,
            st.tabs.len()
        );
        return;
    }
    let tab = &st.tabs[tab_index];
    crate::surf_log!(
        "[surf] state: tab={} reason={} phase={} loading={} pending_css={} pending_script={} pending_module={} deferred_images={} inflight_images={} ready_for_scripts={}",
        tab_index,
        reason,
        phase_name(tab.load_state.phase),
        tab.is_loading,
        tab.load_state.pending_stylesheet_count,
        tab.load_state.pending_script_count,
        tab.modules.loading(),
        tab.deferred_images.len(),
        tab.deferred_images_inflight,
        tab.ready_for_script_execution()
    );
}

fn font_display_name(display: libwebview::css::FontDisplay) -> &'static str {
    match display {
        libwebview::css::FontDisplay::Auto => "auto",
        libwebview::css::FontDisplay::Block => "block",
        libwebview::css::FontDisplay::Swap => "swap",
        libwebview::css::FontDisplay::Fallback => "fallback",
        libwebview::css::FontDisplay::Optional => "optional",
    }
}

fn image_priority_name(priority: net_worker::ImagePriority) -> &'static str {
    match priority {
        net_worker::ImagePriority::Viewport => "viewport",
        net_worker::ImagePriority::Deferred => "deferred",
    }
}

fn script_mode_name(mode: libwebview::js::ScriptMode) -> &'static str {
    match mode {
        libwebview::js::ScriptMode::Blocking => "blocking",
        libwebview::js::ScriptMode::Defer => "defer",
        libwebview::js::ScriptMode::Async => "async",
        libwebview::js::ScriptMode::Module => "module",
    }
}

fn js_string_literal(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = core::fmt::Write::write_fmt(&mut out, format_args!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn module_import_wrapper(specifier: &str) -> String {
    anyos_std::format!("__import__({});", js_string_literal(specifier))
}

// ═══════════════════════════════════════════════════════════
// Debug helpers (feature-gated)
// ═══════════════════════════════════════════════════════════

/// Return current stack pointer for debug tracing.
#[cfg(feature = "debug_surf")]
#[inline(always)]
pub(crate) fn debug_rsp() -> u64 {
    let rsp: u64;
    unsafe {
        core::arch::asm!("mov {}, rsp", out(reg) rsp);
    }
    rsp
}

/// Return current heap break position for debug tracing.
#[cfg(feature = "debug_surf")]
pub(crate) fn debug_heap() -> u64 {
    anyos_std::process::sbrk(0) as u64
}

// ═══════════════════════════════════════════════════════════
// Global application state
// ═══════════════════════════════════════════════════════════

struct AppState {
    win: ui_lib::Window,
    fullscreen: bool,
    video_fullscreen_request: Option<(usize, usize, u32)>,
    toolbar: ui_lib::View,
    nav_group: ui_lib::View,
    actions: ui_lib::View,
    btn_bookmarks: ui_lib::IconButton,
    nav_states: Option<[bool; 3]>,
    btn_back: ui_lib::IconButton,
    btn_forward: ui_lib::IconButton,
    btn_reload: ui_lib::IconButton,
    btn_menu: ui_lib::IconButton,
    btn_downloads: ui_lib::IconButton,
    downloads_bar: ui_lib::ProgressBar,
    url_field: ui_lib::TextField,
    /// What Surf itself put into the address field. Any other text there is
    /// an address that is being typed.
    url_shown: String,
    /// Line below the toolbar, coloured while a page loads. It always keeps
    /// its place, so that nothing below it moves.
    load_line: ui_lib::View,
    tab_bar_view: ui_lib::TabBar,
    content_view: ui_lib::View,
    status_label: ui_lib::Label,
    /// DevTools window (Inspector / Console / Network / …).
    devtools: devtools::DevTools,
    tabs: Vec<tab::TabState>,
    active_tab: usize,
    cookies: http::CookieJar,
    /// HTTP connection pool for reusing TCP/TLS connections.
    conn_pool: http::ConnPool,
    /// All live WebSocket connections across all tabs.
    sockets: Vec<ws::Socket>,
    event_streams: Vec<event_source::Stream>,
    event_stream_timer: u32,
    /// Timer ID for the WebSocket poll loop (0 = not running).
    socket_timer: u32,
    /// Timer ID for the CSS animation tick (0 = not running).
    anim_timer: u32,
    /// Timer ID for the network poll loop (0 = not running).
    net_poll_timer: u32,
    place_timer: u32,
    // UI-owned handles. Thread::try_join unmaps the stack after exit.
    workers: Vec<(anyos_std::process::Thread, usize)>,
    worker_cleanup_timer: u32,
    /// Timer ID for cooperative script execution (0 = not running).
    script_pump_timer: u32,
    /// Timer ID for scheduling JS runtime timers onto the JS worker.
    js_runtime_timer: u32,
    /// Timer ID for draining JS worker results if marshal dispatch is delayed.
    js_worker_poll_timer: u32,
    /// Timer ID for delayed startup navigation (0 = not running).
    start_nav_timer: u32,
    /// Deadline of the scheduled JS timer across all tabs.
    js_runtime_due_ms: u32,
    /// Per-tab render work. Paint-only updates can reuse the cached layout tree,
    /// while layout updates require a full relayout before painting.
    render_dirty: [RenderWork; 16],
    /// True when the active tab scrolled and viewport tiles should be prepared
    /// from the animation timer instead of inside the scroll event callback.
    scroll_render_pending: bool,
    /// Last user scroll timestamp. Background work yields while this is hot.
    last_scroll_input_ms: u32,
    /// Time of the previous active frame. Reset when visual work stops.
    last_visual_tick_ms: u32,
    /// Last time Surf spent an idle frame pre-rendering offscreen tiles.
    last_idle_tile_prerender_ms: u32,
    /// Timer ID for the relayout debounce timer (0 = not running).
    relayout_timer: u32,
    /// Absolute uptime deadline for the pending relayout timer.
    relayout_due_ms: u32,
    /// Timer ID for debounced viewport resize handling (0 = not running).
    resize_timer: u32,
    /// A resize was requested while the active page was still in a heavy load phase.
    deferred_resize_pending: bool,
    /// Timer ID for theme refresh polling (0 = not running).
    theme_timer: u32,
    /// Last observed compositor theme state.
    last_theme_light: bool,
    /// User settings (homepage, etc.).
    config: config::SurfConfig,
    /// Bookmark store (hierarchical folders and bookmarks).
    bookmarks: config::BookmarkStore,
    /// Startup URL delayed until the first dock layout has produced a real
    /// content viewport.
    pending_start_url: Option<String>,
}

static mut STATE: Option<AppState> = None;

/// Return a mutable reference to the global `AppState`.
///
/// # Panics
/// Panics if called before `STATE` is initialised in `main`.
pub(crate) fn state() -> &'static mut AppState {
    unsafe { STATE.as_mut().unwrap() }
}

// ═══════════════════════════════════════════════════════════
// WebSocket integration helpers
// ═══════════════════════════════════════════════════════════

/// Start the connections that scripts of tab `tab_idx` asked for and pass on
/// what they sent. Called whenever scripts may have run.
pub(crate) fn connect_pending_ws(tab_idx: usize) {
    event_source::connect_pending(tab_idx);
    ws::pump(tab_idx);
}

// ═══════════════════════════════════════════════════════════
// CSS animation tick
// ═══════════════════════════════════════════════════════════

/// Start the 16 ms animation / scroll tick timer.
///
/// Each tick calls `WebView::tick(16)` on the active tab.  The timer
/// automatically kills itself after a period of inactivity (no animations,
/// no JS timers, no pending tile creation) and is restarted by
/// `ensure_anim_timer()` when new work arrives (page load, scroll, etc.).
pub(crate) fn start_anim_timer() {
    let st = state();
    if st.anim_timer != 0 {
        return;
    }
    static mut IDLE_TICKS: u32 = 0;
    st.anim_timer = ui_lib::set_timer(16, || {
        // Drain one already decoded bitmap per input frame. Painting can
        // then see its invalidation without waiting for the idle relayout.
        let scrolling = scroll_interaction_hot();
        if scrolling {
            let index = state().active_tab;
            if state().tabs.get(index).is_some_and(|tab| !tab.js_worker_busy) {
                if let Some(result) = net_worker::take_decoded_image(index) {
                    process_single_fetch_result(result);
                    state().scroll_render_pending = true;
                }
            }
        }
        let st = state();
        // A script or a fragment asked for another part of the page.
        if let Some(tab) = st.tabs.get_mut(st.active_tab) {
            if let Some(y) = tab.webview.take_page_scroll_request() {
                let (x, _) = tab.webview.scroll_view().scroll_offsets();
                tab.webview.scroll_view().set_scroll_offsets(x, y);
                st.scroll_render_pending = true;
            }
        }
        // An input frame can finish every visible tile before the grace
        // period ends. Still run one settled pass to grow a truncated page,
        // update hit regions and prefetch the next rows.
        if !scrolling && st.last_scroll_input_ms != 0 {
            st.last_scroll_input_ms = 0;
            st.scroll_render_pending = true;
        }
        if st.scroll_render_pending {
            if scrolling {
                let active_tab = st.active_tab;
                if active_tab < st.tabs.len() {
                    let tab = &mut st.tabs[active_tab];
                    let scroll_y = tab.webview.scroll_view().get_state() as i32;
                    // Waiting for input to stop here clamps the scroll offset
                    // at each progressive layout boundary. Grow one pass
                    // while the viewport still has a screen of headroom.
                    extend_layout_near_end(tab, active_tab, scroll_y);
                    st.scroll_render_pending = tab.webview.render_scroll_frame_at(scroll_y);
                    if !st.tabs[active_tab].deferred_images.is_empty() {
                        promote_viewport_deferred_images_for_tab(active_tab);
                    }
                    schedule_js_runtime_timer();
                }
                unsafe {
                    IDLE_TICKS = 0;
                }
                return;
            }
            st.scroll_render_pending = false;
            refresh_active_viewport_tiles();
        } else if !scrolling && complete_layout_after_first_paint(st.active_tab) {
            refresh_active_viewport_tiles();
            unsafe {
                IDLE_TICKS = 0;
            }
        }
        let net_results = drain_results_from_mailboxes();
        if !net_results.is_empty() {
            crate::surf_log!(
                "[surf] tick-drain: {} result(s) while anim timer active",
                net_results.len()
            );
            process_fetched_results(net_results);
        }
        if process_js_worker_results() {
            schedule_js_runtime_timer();
        }
        let active_tab = st.active_tab;
        let now_ms = anyos_std::sys::uptime_ms();
        let quiet_visual_idle = active_tab < st.tabs.len()
            && !st.tabs[active_tab].is_loading
            && !st.tabs[active_tab].js_worker_busy
            && active_tab < st.render_dirty.len()
            && st.render_dirty[active_tab] == RenderWork::None
            && !net_worker::has_pending_activity()
            && !net_worker::result_mailboxes_pending()
            && !scroll_interaction_hot();
        let mut changed = if active_tab >= st.tabs.len() {
            false
        } else if st.tabs[active_tab].js_worker_busy {
            if st.tabs[active_tab].webview.has_pending_tiles() && !scroll_interaction_hot() {
                let scroll_y = st.tabs[active_tab].webview.scroll_view().get_state() as i32;
                st.tabs[active_tab].webview.render_viewport_at(scroll_y)
            } else {
                false
            }
        } else if !st.tabs[active_tab].webview.has_visual_work() {
            st.last_visual_tick_ms = 0;
            false
        } else {
            // An idle network is normal during a CSS animation. Use the
            // existing frame timer for active work and stop when idle.
            let delta_ms = if st.last_visual_tick_ms == 0 {
                16
            } else {
                now_ms.wrapping_sub(st.last_visual_tick_ms).max(1)
            };
            st.last_visual_tick_ms = now_ms;
            st.tabs[active_tab]
                .webview
                .tick_visual_only(delta_ms as u64)
        };
        if st.tabs.get(active_tab).is_some_and(|tab| tab.webview.has_effect_events()) {
            schedule_js_runtime_timer();
        }
        if drain_js_navigation_for_tab(active_tab) {
            unsafe {
                IDLE_TICKS = 0;
            }
            return;
        }
        if !changed && quiet_visual_idle {
            let prerender_due = st.last_idle_tile_prerender_ms == 0
                || now_ms.wrapping_sub(st.last_idle_tile_prerender_ms)
                    >= IDLE_TILE_PRERENDER_MIN_DELAY_MS;
            if prerender_due {
                st.last_idle_tile_prerender_ms = now_ms;
                changed = st.tabs[active_tab].webview.prerender_idle_tiles();
                resources::requeue_evicted_images(active_tab);
            }
        }
        if changed {
            unsafe {
                IDLE_TICKS = 0;
            }
        } else {
            unsafe {
                IDLE_TICKS += 1;
            }
            // After ~300 ms of no work (20 ticks × 16ms), stop the timer.
            if unsafe { IDLE_TICKS } > 20 && st.last_scroll_input_ms == 0 && !st.scroll_render_pending {
                unsafe {
                    IDLE_TICKS = 0;
                }
                if st.anim_timer != 0 {
                    defer_kill_timer(st.anim_timer);
                    st.anim_timer = 0;
                }
            }
        }
    });
}

/// Ensure the animation timer is running (restart if stopped).
///
/// Call this when new work arrives: page navigation, scroll events,
/// new CSS/image resources, etc.
pub(crate) fn ensure_anim_timer() {
    start_anim_timer();
}

pub(crate) fn mark_scroll_activity() {
    let st = state();
    st.scroll_render_pending = true;
    st.last_scroll_input_ms = anyos_std::sys::uptime_ms();
    st.last_idle_tile_prerender_ms = 0;
    // A fixed header would jump with the page until the next timer tick.
    if let Some(tab) = st.tabs.get_mut(st.active_tab).filter(|tab| tab.webview.follows_scrolling()) {
        let scroll_y = tab.webview.scroll_view().get_state() as i32;
        tab.webview.render_scroll_frame_at(scroll_y);
    }
    ensure_anim_timer();
}

/// Bring the views of reopened pages back to where they were left.
pub(crate) fn ensure_place_timer() {
    let st = state();
    if st.place_timer != 0 {
        return;
    }
    st.place_timer = ui_lib::set_timer(50, || {
        let st = state();
        let now = anyos_std::sys::uptime_ms();
        for (index, tab) in st.tabs.iter_mut().enumerate() {
            if !tab.places.waiting() {
                continue;
            }
            let (_, top) = tab.webview.scroll_view().scroll_offsets();
            let limit = (tab.webview.total_height() - tab.webview.viewport_height() as i32).max(0);
            if let Some(top) = tab.places.step(top, limit, now) {
                tab.webview.scroll_view().set_scroll_offsets(0, top);
                if index == st.active_tab {
                    st.scroll_render_pending = true;
                    ensure_anim_timer();
                }
            }
        }
        if !st.tabs.iter().any(|tab| tab.places.waiting()) {
            defer_kill_timer(core::mem::take(&mut st.place_timer));
        }
    });
}

fn scroll_interaction_hot() -> bool {
    let st = state();
    st.last_scroll_input_ms != 0
        && anyos_std::sys::uptime_ms().wrapping_sub(st.last_scroll_input_ms)
            < SCROLL_INTERACTION_GRACE_MS
}

pub(crate) fn pump_deferred_images_for_tab(tab_index: usize) {
    if net_worker::image_backlog_full(tab_index, IMAGE_RESULT_BACKLOG_DEFER_THRESHOLD) {
        return;
    }
    let allowance = {
        let st = state();
        if tab_index >= st.tabs.len() {
            return;
        }
        let tab = &st.tabs[tab_index];
        if !matches!(tab.load_state.phase, PageLoadPhase::Interactive) {
            return;
        }
        MAX_DEFERRED_IMAGE_INFLIGHT.saturating_sub(tab.deferred_images_inflight)
    };
    if allowance == 0 {
        return;
    }
    let batch = core::cmp::min(allowance, DEFERRED_IMAGE_BATCH_SIZE);
    let _ = resources::submit_deferred_images(tab_index, batch);
}

fn promote_viewport_deferred_images_for_tab(tab_index: usize) -> usize {
    if net_worker::image_backlog_full(tab_index, IMAGE_RESULT_BACKLOG_DEFER_THRESHOLD) {
        return 0;
    }
    let allowance = {
        let st = state();
        if tab_index >= st.tabs.len() {
            return 0;
        }
        // A prefetch batch must never borrow a slot reserved for the next scroll.
        let inflight = st.tabs[tab_index].deferred_images_inflight;
        if inflight < MAX_DEFERRED_IMAGE_INFLIGHT {
            MAX_DEFERRED_IMAGE_INFLIGHT - inflight
        } else {
            (MAX_DEFERRED_IMAGE_INFLIGHT + VISIBLE_IMAGE_RESERVE).saturating_sub(inflight)
        }
    };
    if allowance == 0 {
        return 0;
    }
    let batch = core::cmp::min(allowance, VIEWPORT_DEFERRED_IMAGE_BATCH_SIZE);
    resources::submit_viewport_deferred_images(tab_index, batch)
}

pub(crate) fn pump_deferred_images_for_active_tab() {
    let tab_index = state().active_tab;
    pump_deferred_images_for_tab(tab_index);
}

fn extend_layout_near_end(tab: &mut tab::TabState, tab_index: usize, scroll_y: i32) {
    if tab.js_worker_busy || !tab.webview.deferred_layout_upgrade_needed(scroll_y)
        || tab.webview.dom().is_none()
    {
        return;
    }
    let before = tab.webview.total_height();
    tab.webview.upgrade_deferred_layout();
    crate::surf_log!(
        "[surf] extended layout: tab={} y={} height={} -> {}",
        tab_index, scroll_y, before, tab.webview.total_height()
    );
}

/// The first picture of a long page only covers its start. Lay out the rest
/// once nothing more urgent is waiting, without a scroll: dialogs and banners
/// fixed to the window often stand at the end of the document.
fn complete_layout_after_first_paint(tab_index: usize) -> bool {
    let Some(tab) = state().tabs.get_mut(tab_index) else { return false };
    if !tab.webview.has_deferred_layout() || tab.js_worker_busy
        || tab.load_state.pending_stylesheet_count > 0
    {
        return false;
    }
    let started = anyos_std::sys::uptime_ms();
    let before = tab.webview.total_height();
    let done = tab.webview.complete_deferred_layout();
    if done {
        crate::surf_log!(
            "[surf] completed layout: tab={} height={} -> {} in {} ms",
            tab_index, before, tab.webview.total_height(),
            anyos_std::sys::uptime_ms().wrapping_sub(started)
        );
    }
    done
}

pub(crate) fn refresh_active_viewport_tiles() {
    let st = state();
    let tab_index = st.active_tab;
    if tab_index >= st.tabs.len() {
        return;
    }
    if scroll_interaction_hot() {
        st.scroll_render_pending = true;
        ensure_anim_timer();
        return;
    }
    let scroll_y = st.tabs[tab_index].webview.scroll_view().get_state() as i32;
    // Grow the progressive layout budget *before* rendering so the freshly
    // revealed region is laid out and painted in the same pass.  This is the
    // mechanism that lets long pages (e.g. bild.de) finish loading past the
    // initial above-the-fold budget instead of stalling at partial height.
    let tab = &mut st.tabs[tab_index];
    extend_layout_near_end(tab, tab_index, scroll_y);
    let pending = tab.webview.render_viewport_at(scroll_y);
    let more_layout = !tab.js_worker_busy && tab.webview.dom().is_some()
        && tab.webview.deferred_layout_upgrade_needed(scroll_y);
    // Rasterization may have hit images whose pixels were evicted under
    // memory pressure; queue them for a re-fetch so they reappear instead of
    // staying blank until navigation.
    resources::requeue_evicted_images(tab_index);
    // A scroll can reveal deferred images even if the cached layout did not
    // change. Queue those before unrelated below-the-fold resources.
    let _ = promote_viewport_deferred_images_for_tab(tab_index);
    if pending || more_layout {
        state().scroll_render_pending = true;
        ensure_anim_timer();
    }
    // Listeners for scrolling do not wait for the next timer of the page.
    schedule_js_runtime_timer();
}

/// A worker temporarily owns the DOM. Check the actual scroll offset as
/// soon as it returns, before the next timer or script takes it away again.
fn resume_viewport_after_js(tab_index: usize) {
    callbacks::drain_pointer(tab_index);
    keyboard::drain(tab_index);
    callbacks::drain_submit(tab_index);
    file_input::drain(tab_index);
    if state().active_tab != tab_index || scroll_interaction_hot() {
        return;
    }
    if complete_layout_after_first_paint(tab_index) {
        refresh_active_viewport_tiles();
    }
}

fn apply_js_host_mutations(tab_index: usize) {
    let st = state();
    if tab_index >= st.tabs.len() {
        return;
    }
    let Some(url) = st.tabs[tab_index].current_url.clone() else {
        return;
    };
    // New elements are laid out already and may need other typefaces.
    resources::queue_wanted_fonts(&url, tab_index);
    let mutations = st.tabs[tab_index].webview.js_runtime().take_mutations();
    for mutation in mutations {
        match mutation {
            // Only a top-level document bound to its session may write
            // cookies, through the synchronous host accessor.
            libwebview::js::DomMutation::SetCookie { .. } => {}
            libwebview::js::DomMutation::FormSubmit { form_node_id } => {
                crate::callbacks::submit_form(&mut st.tabs[tab_index], form_node_id);
                return;
            }
            libwebview::js::DomMutation::ChooseFiles { node_id } => file_input::ask(tab_index, node_id),
            _ => {}
        }
    }
}

pub(crate) fn queue_iframe_snapshots_for_tab(tab_index: usize) -> usize {
    let base_url = {
        let st = state();
        if tab_index >= st.tabs.len() {
            return 0;
        }
        st.tabs[tab_index].current_url.clone()
    };
    let Some(base_url) = base_url else {
        return 0;
    };
    let queued = resources::queue_iframe_snapshots(&base_url, tab_index);
    if queued > 0 {
        crate::surf_log!(
            "[surf] queued iframe snapshots after DOM update: tab={} count={}",
            tab_index,
            queued
        );
    }
    queued
}

fn apply_title_changes(index: usize) {
    let st = state();
    let Some(tab) = st.tabs.get_mut(index) else { return };
    let Some(title) = tab.webview.take_changed_title() else { return };
    if tab.page_title == title || tab.load_state.phase == tab::PageLoadPhase::FetchingDocument {
        return;
    }
    tab.page_title = title;
    if index == st.active_tab {
        ui::update_title();
    }
    ui::update_tab_labels();
}

/// Synchronize URL changes without tearing down the document, rerunning its
/// scripts or dropping earlier entries made in the same JavaScript turn.
fn apply_history_changes(index: usize) {
    let st = state();
    let Some(tab) = st.tabs.get_mut(index) else { return };
    let changes = tab.webview.take_history_changes();
    if changes.is_empty() || tab.load_state.phase == tab::PageLoadPhase::FetchingDocument {
        return;
    }
    let left = changes.iter().any(|change| !change.replace);
    if left {
        tab.leave_place();
    }
    for change in changes {
        let Ok(url) = http::parse_url(&change.url) else { continue };
        let Some(base) = &tab.current_url else { continue };
        if url.scheme != base.scheme || !url.host.eq_ignore_ascii_case(&base.host)
            || url.port != base.port
        {
            continue;
        }
        if !libwebview::url_privacy::sign_in(&change.url) {
            tab.update_history(&change.url, change.replace);
        }
        tab.current_url = Some(url);
        tab.url_text = libwebview::url_privacy::display_url(&change.url);
    }
    if left {
        tab.show_place(false);
    }
    if index == st.active_tab {
        let text = tab.url_text.clone();
        ui::follow_address(&text);
        ui::update_status();
    }
    ui::update_tab_labels();
}

fn drain_js_navigation_for_tab(tab_index: usize) -> bool {
    media::drain_commands(tab_index);
    apply_title_changes(tab_index);
    apply_history_changes(tab_index);
    let offset = state().tabs.get_mut(tab_index)
        .and_then(|tab| tab.webview.take_history_offset());
    if tab::resume_traversal(tab_index) { return true; }
    let st = state();
    if tab_index >= st.tabs.len() {
        return false;
    }
    let mut requests = st.tabs[tab_index].webview.take_pending_navigation_requests();
    requests.retain(|nav| {
        !nav.download.as_ref().is_some_and(|wish| downloads::from_page(&st.tabs[tab_index], &nav.url, wish))
    });
    let Some(nav) = requests.pop() else {
        return offset.is_some_and(|delta| tab::move_within_document(tab_index, delta));
    };
    let url = nav.url;
    let replace = nav.replace;
    let target = if let Some(base) = st.tabs[tab_index].base_url() {
        let resolved = http::resolve_url(&base, &url);
        ui::format_url(&resolved)
    } else {
        url
    };
    if tab_index != st.active_tab {
        return false;
    }
    let tab = &st.tabs[tab_index];
    let now = anyos_std::sys::uptime_ms();
    let mut count = 1;
    if let Some((previous, dispatched, repeats)) = &tab.script_navigation {
        if *previous == target {
            if tab.load_state.phase == tab::PageLoadPhase::FetchingDocument {
                return true; // the requested document is already on its way
            }
            // Limit a tight chain of identical automatic navigations as in
            // surf-host. Keep the last document visible and allow manual
            // reload, a different destination, or a later refresh.
            if now.wrapping_sub(*dispatched) < 30_000 {
                if *repeats >= 3 {
                    crate::surf_log!("[surf-js] stopped repeated script navigation");
                    return false;
                }
                count = repeats + 1;
            }
        }
    }
    crate::surf_log!(
        "[surf-js] {} to {}",
        if replace { "replace" } else { "navigate" },
        target
    );
    tab::navigate_with_history(&target, replace);
    state().tabs[tab_index].script_navigation = Some((target, now, count));
    true
}

fn mirror_new_js_console_lines(tab_index: usize) {
    const MAX_MIRRORED_CONSOLE_LINES_PER_DRAIN: usize = 24;
    let st = state();
    if tab_index >= st.tabs.len() {
        return;
    }
    let console_start = st.tabs[tab_index]
        .js_console_logged_len
        .min(st.tabs[tab_index].webview.js_console().len());
    let console = st.tabs[tab_index].webview.js_console();
    let new_lines = &console[console_start..];
    for line in new_lines.iter().take(MAX_MIRRORED_CONSOLE_LINES_PER_DRAIN) {
        crate::surf_log!("[surf-js] {}", line);
    }
    if new_lines.len() > MAX_MIRRORED_CONSOLE_LINES_PER_DRAIN {
        crate::surf_log!(
            "[surf-js] suppressed {} repeated console line(s)",
            new_lines.len() - MAX_MIRRORED_CONSOLE_LINES_PER_DRAIN
        );
    }
    st.tabs[tab_index].js_console_logged_len = console.len();
}

fn execute_script_slot(tab_index: usize, slot: usize, script: String, label: &str) {
    let script_label = {
        let st = state();
        if tab_index >= st.tabs.len() {
            return;
        }
        if !st.config.js_enabled {
            crate::surf_log!(
                "[surf] JS disabled in settings — skipping {} script [{}]",
                label,
                slot
            );
            return;
        }
        st.tabs[tab_index]
            .pending_script_labels
            .get(slot)
            .cloned()
            .unwrap_or_else(|| String::from("<unknown>"))
    };
    let generation;
    let js_state;
    {
        let st = state();
        if tab_index >= st.tabs.len() || st.tabs[tab_index].js_worker_busy {
            return;
        }
        generation = st.tabs[tab_index].load_state.generation;
        let Some(state) = st.tabs[tab_index].webview.take_js_execution_state() else {
            if slot < st.tabs[tab_index].pending_scripts.len()
                && st.tabs[tab_index].pending_scripts[slot].is_none()
            {
                st.tabs[tab_index].pending_scripts[slot] = Some(script);
            }
            schedule_script_pump_for_tab(tab_index);
            return;
        };
        st.tabs[tab_index].js_worker_busy = true;
        js_state = state;
    }
    crate::surf_log!(
        "[surf] scheduling {} script [{}] on JS worker: {} bytes={}",
        label,
        slot,
        script_label,
        script.len()
    );
    let debug = debugger::arm(tab_index, slot);
    let request = js_worker::JsWorkerRequest {
        cancelled: state().tabs[tab_index].load_state.cancelled.clone(),
        tab_index,
        job: js_worker::JsWorkerJob::Script {
            debug,
            slot,
            label: String::from(label),
            script_label,
            script,
        },
        state: js_state,
        generation,
    };
    match js_worker::submit(request) {
        Ok(()) => ensure_js_worker_poll_timer(),
        Err(request) => {
            crate::surf_log!(
                "[surf] JS worker unavailable for {} script [{}]; running inline",
                label,
                slot
            );
            run_js_worker_request_inline(request);
        }
    }
}

fn finish_script_slot(result: js_worker::JsWorkerResult) {
    let (slot, label, script_label) = match result.kind {
        js_worker::JsWorkerResultKind::Script {
            slot,
            label,
            script_label,
        } => (slot, label, script_label),
        js_worker::JsWorkerResultKind::Timer { fired } => {
            finish_js_timer_job(
                result.tab_index,
                result.state,
                result.exec_ms,
                result.generation,
                Some(fired),
            );
            return;
        }
        js_worker::JsWorkerResultKind::Stream => {
            finish_js_timer_job(
                result.tab_index,
                result.state,
                result.exec_ms,
                result.generation,
                None,
            );
            return;
        }
    };
    let changed;
    {
        let st = state();
        if result.tab_index >= st.tabs.len() {
            return;
        }
        if !st.tabs[result.tab_index]
            .load_state
            .generation_matches(result.generation)
        {
            // A newer page may already have handed off its own DOM.
            crate::surf_log!(
                "[surf] discarding stale {} script [{}]: {}",
                label,
                slot,
                script_label
            );
            schedule_script_pump_for_tab(result.tab_index);
            return;
        }
        changed = st.tabs[result.tab_index]
            .webview
            .finish_js_execution_state(result.state);
        st.tabs[result.tab_index].js_worker_busy = false;
        devtools::script_finished(result.tab_index);
    }
    crate::surf_log!(
        "[surf] finished {} script [{}] inline={} exec_ms={}",
        label,
        slot,
        script_label == "<inline>",
        result.exec_ms
    );
    mirror_new_js_console_lines(result.tab_index);
    apply_js_host_mutations(result.tab_index);
    connect_pending_ws(result.tab_index);
    if drain_js_navigation_for_tab(result.tab_index) {
        return;
    }
    resume_viewport_after_js(result.tab_index);
    if changed {
        let base_url = {
            let st = state();
            st.tabs
                .get(result.tab_index)
                .and_then(|tab| tab.current_url.clone())
        };
        if let Some(base_url) = base_url {
            let rasterized_svg = {
                let st = state();
                result.tab_index < st.tabs.len()
                    && resources::queue_inline_svgs(
                        &st.tabs[result.tab_index].webview,
                        &base_url,
                        result.tab_index,
                    )
            };
            if rasterized_svg {
                request_layout_refresh(result.tab_index);
            }
            {
                let st = state();
                if result.tab_index < st.tabs.len() {
                    let tab = &mut st.tabs[result.tab_index];
                    let added = resources::queue_stylesheets(tab, &base_url, result.tab_index);
                    tab.load_state.on_stylesheets_added(added);
                    if let Some(dom) = st.tabs[result.tab_index].webview.dom() {
                        resources::queue_images(dom, &base_url, result.tab_index, false);
                    }
                }
            }
            queue_iframe_snapshots_for_tab(result.tab_index);
            pump_deferred_images_for_tab(result.tab_index);
        }
        ensure_anim_timer();
    }
    finish_blocking_scripts_for_tab(result.tab_index);
    if any_script_work_pending() {
        schedule_script_pump();
    }
    {
        let st = state();
        if result.tab_index < st.tabs.len()
            && st.tabs[result.tab_index].webview.has_pending_js_work()
        {
            schedule_js_runtime_timer();
        }
    }
}

fn finish_js_timer_job(
    tab_index: usize,
    state_value: libwebview::JsExecutionState,
    exec_ms: u32,
    generation: u32,
    fired: Option<usize>,
) {
    let visual_only = state_value.has_only_visual_style_updates();
    let changed;
    {
        let st = state();
        if tab_index >= st.tabs.len() {
            return;
        }
        if !st.tabs[tab_index].load_state.generation_matches(generation) {
            // A newer page may already have handed off its own DOM.
            return;
        }
        changed = st.tabs[tab_index]
            .webview
            .finish_js_execution_state(state_value);
        st.tabs[tab_index].js_worker_busy = false;
    }
    if option_env!("SURF_TRACE_WORKERS").is_some() && exec_ms >= 8 {
        crate::surf_log!(
            "[surf-perf] finished JS timer job: tab={} fired={} exec_ms={}",
            tab_index,
            fired.unwrap_or(0),
            exec_ms
        );
    }
    mirror_new_js_console_lines(tab_index);
    apply_js_host_mutations(tab_index);
    connect_pending_ws(tab_index);
    if drain_js_navigation_for_tab(tab_index) {
        return;
    }
    if let Some(fired) = fired {
        if let Some(tab) = state().tabs.get_mut(tab_index) {
            tab.timer_clock.complete(changed, fired);
        }
    }
    resume_viewport_after_js(tab_index);
    if changed {
        let base_url = if visual_only {
            None
        } else {
            let st = state();
            st.tabs
                .get(tab_index)
                .and_then(|tab| tab.current_url.clone())
        };
        if let Some(base_url) = base_url {
            let rasterized_svg = {
                let st = state();
                tab_index < st.tabs.len()
                    && resources::queue_inline_svgs(
                        &st.tabs[tab_index].webview,
                        &base_url,
                        tab_index,
                    )
            };
            if rasterized_svg {
                request_layout_refresh(tab_index);
            }
            {
                let st = state();
                if tab_index < st.tabs.len() {
                    let tab = &mut st.tabs[tab_index];
                    let added = resources::queue_stylesheets(tab, &base_url, tab_index);
                    tab.load_state.on_stylesheets_added(added);
                    if let Some(dom) = st.tabs[tab_index].webview.dom() {
                        resources::queue_images(dom, &base_url, tab_index, false);
                    }
                }
            }
            queue_iframe_snapshots_for_tab(tab_index);
            pump_deferred_images_for_tab(tab_index);
        }
        ensure_anim_timer();
    }
    schedule_js_runtime_timer();
}

fn next_js_timer_tab(now: u32) -> Option<(usize, i64)> {
    let st = state();
    let mut best: Option<(usize, i64)> = None;
    let mut scripts_ready = false;
    let network_idle = !net_worker::has_pending_activity() && !net_worker::result_mailboxes_pending();
    for (index, tab) in st.tabs.iter_mut().enumerate() {
        // The old DOM remains visible until the response arrives. Do not
        // hand it to a timer job tagged with the incoming page's generation.
        if tab.js_worker_busy || matches!(tab.load_state.phase, PageLoadPhase::FetchingDocument) {
            continue;
        }
        // Timers of the page and busy frames in it must not hold up scripts
        // of the document that could run now.
        if script_ready(tab) {
            scripts_ready = true;
            continue;
        }
        // The script worker owns the document during execution. Deliver
        // stylesheet events only once the originating tab has its DOM back.
        tab.stylesheet_links.drain_ready(|id, href, loaded| {
            tab.webview.queue_stylesheet_event(id, href, loaded);
        });
        let Some(delay) = tab.webview.next_js_task_delay_ms() else {
            tab.timer_clock.reset();
            continue;
        };
        // A visible page can be busy without changing pixels on every
        // callback (task queues, promises, timers in embedded documents).
        // Throttle quiet background tabs only.
        let idle = index != st.active_tab && !tab.is_loading && network_idle
            && st.render_dirty.get(index) == Some(&RenderWork::None);
        let remaining = tab.timer_clock.remaining(now, delay, idle);
        if best.is_none_or(|(_, previous)| remaining < previous) {
            best = Some((index, remaining));
        }
    }
    if scripts_ready {
        schedule_script_pump();
    }
    best
}

/// Whether the next script of this document can run at once.
fn script_ready(tab: &tab::TabState) -> bool {
    (tab.ready_for_script_execution() && matches!(tab.next_script(), script_order::Next::Run(_)))
        || (matches!(tab.load_state.phase, PageLoadPhase::Interactive) && next_async_script(tab).is_some())
}

fn submit_js_timer_tick(tab_index: usize, now: u32) -> bool {
    let elapsed_ms;
    let generation;
    let js_state;
    {
        let st = state();
        if tab_index >= st.tabs.len() || st.tabs[tab_index].js_worker_busy {
            return false;
        }
        generation = st.tabs[tab_index].load_state.generation;
        let Some(state_value) = st.tabs[tab_index].webview.take_js_execution_state() else {
            return false;
        };
        elapsed_ms = st.tabs[tab_index].timer_clock.advance(now);
        st.tabs[tab_index].js_worker_busy = true;
        js_state = state_value;
    }
    let request = js_worker::JsWorkerRequest {
        cancelled: state().tabs[tab_index].load_state.cancelled.clone(),
        tab_index,
        job: js_worker::JsWorkerJob::Timer {
            delta_ms: elapsed_ms.max(1) as u64,
            callback_budget: JS_TIMER_CALLBACK_BUDGET,
        },
        state: js_state,
        generation,
    };
    match js_worker::submit(request) {
        Ok(()) => ensure_js_worker_poll_timer(),
        Err(request) => {
            crate::surf_log!("[surf] JS worker unavailable for timer job; running inline");
            run_js_worker_request_inline(request);
        }
    }
    true
}

fn schedule_js_runtime_timer() {
    let now = anyos_std::sys::uptime_ms();
    let Some((_, remaining)) = next_js_timer_tab(now) else {
        return;
    };
    let delay = remaining.max(1) as u32;
    let st = state();
    if st.js_runtime_timer != 0 {
        // A newly requested visible frame may preempt a background timer.
        let armed = st.js_runtime_due_ms.wrapping_sub(now) as i32;
        if armed <= delay as i32 {
            return;
        }
        defer_kill_timer(st.js_runtime_timer);
    }
    let due = now.wrapping_add(delay);
    st.js_runtime_due_ms = due;
    st.js_runtime_timer = ui_lib::set_timer(delay, move || {
        {
            let st = state();
            if st.js_runtime_due_ms != due || st.js_runtime_timer == 0 {
                return;
            }
            let timer_id = st.js_runtime_timer;
            st.js_runtime_timer = 0;
            defer_kill_timer(timer_id);
        }
        let now = anyos_std::sys::uptime_ms();
        let Some((index, remaining)) = next_js_timer_tab(now) else { return };
        if remaining > 0 || !submit_js_timer_tick(index, now) {
            schedule_js_runtime_timer();
        }
    });
}

pub(crate) fn handle_js_worker_results_ready() {
    let had_results = process_js_worker_results();
    if had_results {
        schedule_js_runtime_timer();
    }
    ensure_js_worker_poll_timer();
}

fn process_js_worker_results() -> bool {
    let results = js_worker::drain_results();
    if results.is_empty() {
        // Cancellation drops the detached document on the worker. A new
        // script pump may have yielded to it without a result to drain.
        if !js_worker::has_pending_activity() && any_script_work_pending() {
            schedule_script_pump();
        }
        return false;
    }
    if option_env!("SURF_TRACE_WORKERS").is_some() {
        crate::surf_log!("[surf] drained {} JS worker result(s)", results.len());
    }
    for mut result in results {
        // Closing a preceding tab shifts the surviving document's index.
        // Navigation generations are unique across tabs.
        let Some(index) = state()
            .tabs
            .iter()
            .position(|tab| tab.load_state.generation_matches(result.generation))
        else {
            continue;
        };
        result.tab_index = index;
        finish_script_slot(result);
    }
    // A one-shot script tick can coincide with a running timer job. At
    // that point no tab owning the detached JS state is eligible. Retry
    // after *every* handoff, including a timer or another tab finishing.
    schedule_script_pump();
    true
}

/// Spawned workers outlive their requests. Keep their handles until they
/// terminate, including when both the JS and network poll timers have stopped.
/// Only the UI thread submits work and installs timers.
fn track_worker(worker: anyos_std::process::Thread, stack_bytes: usize) {
    let st = state();
    st.workers.push((worker, stack_bytes));
    if st.worker_cleanup_timer != 0 {
        return;
    }
    st.worker_cleanup_timer = ui_lib::set_timer(500, || {
        let st = state();
        let mut released = 0;
        st.workers.retain_mut(|(thread, size)| {
            if thread.try_join().is_some() {
                released += *size;
                false
            } else {
                true
            }
        });
        if released != 0 && option_env!("SURF_TRACE_WORKERS").is_some() {
            crate::surf_log!(
                "[surf-perf] worker stacks released={} live={}",
                released,
                st.workers.len()
            );
        }
        if st.workers.is_empty() {
            defer_kill_timer(st.worker_cleanup_timer);
            st.worker_cleanup_timer = 0;
        }
    });
}

fn js_worker_work_pending() -> bool {
    let st = state();
    st.tabs.iter().any(|tab| tab.js_worker_busy) || js_worker::has_pending_activity()
}

fn start_js_worker_poll_timer() {
    let st = state();
    if st.js_worker_poll_timer != 0 {
        return;
    }
    st.js_worker_poll_timer = ui_lib::set_timer(JS_WORKER_POLL_INTERVAL_MS, || {
        devtools::poll_debugger();
        js_worker::watch();
        let had_results = process_js_worker_results();
        if had_results {
            schedule_js_runtime_timer();
        }
        if js_worker_work_pending() {
            return;
        }
        let st = state();
        if st.js_worker_poll_timer != 0 {
            defer_kill_timer(st.js_worker_poll_timer);
            st.js_worker_poll_timer = 0;
        }
    });
}

fn ensure_js_worker_poll_timer() {
    if js_worker_work_pending() {
        start_js_worker_poll_timer();
    }
}

fn run_js_worker_request_inline(mut req: js_worker::JsWorkerRequest) {
    let start_ms = anyos_std::sys::uptime_ms();
    let kind = match req.job {
        js_worker::JsWorkerJob::Script {
            debug: _,
            slot,
            label,
            script_label,
            script,
        } => {
            req.state.execute_script_at(Some(slot), script);
            js_worker::JsWorkerResultKind::Script {
                slot,
                label,
                script_label,
            }
        }
        js_worker::JsWorkerJob::EventSource { id, notices } => {
            js_worker::run_event_source_job(&mut req.state, id, notices, &req.cancelled);
            js_worker::JsWorkerResultKind::Stream
        }
        js_worker::JsWorkerJob::WebSocket { id, events } => {
            js_worker::run_web_socket_job(&mut req.state, id, events, &req.cancelled);
            js_worker::JsWorkerResultKind::Stream
        }
        js_worker::JsWorkerJob::Timer {
            delta_ms,
            callback_budget,
        } => {
            let fired = req.state.run_timers_with_budget(delta_ms, callback_budget);
            js_worker::JsWorkerResultKind::Timer { fired }
        }
    };
    let exec_ms = anyos_std::sys::uptime_ms().wrapping_sub(start_ms);
    finish_script_slot(js_worker::JsWorkerResult {
        tab_index: req.tab_index,
        kind,
        state: req.state,
        exec_ms,
        generation: req.generation,
    });
}

fn execute_buffered_async_scripts(tab_index: usize) {
    schedule_script_pump_for_tab(tab_index);
}

fn log_main_phase_elapsed(label: &str, start_ms: u32) {
    let elapsed_ms = anyos_std::sys::uptime_ms().wrapping_sub(start_ms);
    if elapsed_ms >= 8 {
        crate::surf_log!("[surf-perf] {} ui_ms={}", label, elapsed_ms);
    }
}

/// Whether scripts of this kind have not run yet. Those of the document count
/// from the start, async ones when they have arrived.
fn tab_has_pending_script_kind(tab_index: usize, async_scripts: bool) -> bool {
    let Some(tab) = state().tabs.get(tab_index) else { return false };
    if async_scripts {
        next_async_script(tab).is_some()
    } else {
        tab.next_script() != script_order::Next::Finished
    }
}

fn next_async_script(tab: &tab::TabState) -> Option<usize> {
    tab.pending_scripts.iter().zip(&tab.pending_script_modes)
        .position(|(text, mode)| text.is_some() && matches!(mode, libwebview::js::ScriptMode::Async))
}

fn take_next_pending_script(tab_index: usize, async_scripts: bool) -> Option<(usize, String)> {
    let tab = state().tabs.get_mut(tab_index)?;
    let slot = match async_scripts {
        true => next_async_script(tab)?,
        false => match tab.next_script() {
            script_order::Next::Run(slot) => slot,
            _ => return None,
        },
    };
    Some((slot, tab.pending_scripts[slot].take()?))
}

/// Nothing is left to wait for in a document without script elements, but its
/// `<body onload>` has not been told.
fn loads_without_scripts(tab_index: usize) -> bool {
    let st = state();
    let tab = &mut st.tabs[tab_index];
    st.config.js_enabled
        && tab.pending_scripts.is_empty()
        && tab.ready_for_script_execution()
        && tab.webview.js_runtime().is_loading()
}

fn script_work_pending_for_tab(tab_index: usize) -> bool {
    let st = state();
    if tab_index >= st.tabs.len() {
        return false;
    }
    if st.tabs[tab_index].js_worker_busy {
        return false;
    }
    if loads_without_scripts(tab_index) {
        return true;
    }
    if st.tabs[tab_index].ready_for_script_execution()
        && tab_has_pending_script_kind(tab_index, false)
    {
        return true;
    }
    matches!(
        st.tabs[tab_index].load_state.phase,
        PageLoadPhase::Interactive
    ) && tab_has_pending_script_kind(tab_index, true)
}

fn any_script_work_pending() -> bool {
    let st = state();
    for tab_index in 0..st.tabs.len() {
        if script_work_pending_for_tab(tab_index) {
            return true;
        }
    }
    false
}

fn schedule_script_pump_for_tab(tab_index: usize) {
    let st = state();
    if tab_index >= st.tabs.len() || st.script_pump_timer != 0 {
        return;
    }
    if !script_work_pending_for_tab(tab_index) {
        return;
    }
    st.script_pump_timer = ui_lib::set_timer(script_pump_delay_ms(), pump_script_tick);
}

fn schedule_script_pump() {
    let st = state();
    if st.script_pump_timer != 0 || !any_script_work_pending() {
        return;
    }
    st.script_pump_timer = ui_lib::set_timer(script_pump_delay_ms(), pump_script_tick);
}

fn next_script_tab() -> Option<usize> {
    let st = state();
    if st.active_tab < st.tabs.len() && script_work_pending_for_tab(st.active_tab) {
        return Some(st.active_tab);
    }
    for tab_index in 0..st.tabs.len() {
        if script_work_pending_for_tab(tab_index) {
            return Some(tab_index);
        }
    }
    None
}

fn finish_blocking_scripts_for_tab(tab_index: usize) {
    let st = state();
    if tab_index >= st.tabs.len()
        || st.tabs[tab_index].js_worker_busy
        || tab_has_pending_script_kind(tab_index, false)
    {
        return;
    }
    if !matches!(
        st.tabs[tab_index].load_state.phase,
        PageLoadPhase::Interactive
    ) {
        st.tabs[tab_index].load_state.mark_interactive();
        log_tab_load_state(tab_index, "mark_interactive_after_blocking_scripts");
        pump_deferred_images_for_tab(tab_index);
        flush_deferred_resize_if_ready();
    }
    if st.config.js_enabled
        && !st.tabs[tab_index].pending_scripts.is_empty()
        && st.tabs[tab_index].ready_for_script_execution()
    {
        let complete = !tab_has_pending_script_kind(tab_index, true)
            && st.tabs[tab_index].load_state.pending_async_count == 0;
        let runtime = st.tabs[tab_index].webview.js_runtime();
        runtime.queue_document_ready();
        if complete {
            runtime.queue_window_load();
            let tab = &mut st.tabs[tab_index];
            let address = tab.current_url.as_ref().map(ui::format_url).unwrap_or_default();
            if let Some((_, fragment)) = address.split_once('#').filter(|_| !tab.places.revisited()) {
                tab.webview.follow_fragment(fragment);
                ensure_anim_timer();
            }
        }
        schedule_js_runtime_timer();
    } else if loads_without_scripts(tab_index) {
        st.tabs[tab_index].webview.js_runtime().queue_window_load();
        schedule_js_runtime_timer();
    }
    schedule_script_pump_for_tab(tab_index);
}

fn pump_script_tick() {
    {
        let st = state();
        let timer_id = st.script_pump_timer;
        st.script_pump_timer = 0;
        defer_kill_timer(timer_id);
    }

    if scroll_interaction_hot() {
        state().scroll_render_pending = true;
        ensure_anim_timer();
        schedule_script_pump();
        return;
    }

    if net_worker::result_mailboxes_pending() {
        let results = drain_results_from_mailboxes();
        if !results.is_empty() {
            crate::surf_log!(
                "[surf] script-pump yielding to {} queued network result(s)",
                results.len()
            );
            process_fetched_results(results);
        }
        if any_script_work_pending() {
            schedule_script_pump();
        }
        return;
    }

    if js_worker::has_pending_activity() {
        // Its result starts the next script. Make sure someone fetches it.
        start_js_worker_poll_timer();
        return;
    }

    let Some(tab_index) = next_script_tab() else {
        return;
    };

    let ran = {
        let st = state();
        if tab_index >= st.tabs.len() {
            false
        } else if st.tabs[tab_index].ready_for_script_execution()
            && tab_has_pending_script_kind(tab_index, false)
        {
            flush_pending_render_before_scripts(tab_index);
            if let Some((slot, script)) = take_next_pending_script(tab_index, false) {
                execute_script_slot(tab_index, slot, script, "blocking/defer");
                true
            } else {
                false
            }
        } else if matches!(
            st.tabs[tab_index].load_state.phase,
            PageLoadPhase::Interactive
        ) && tab_has_pending_script_kind(tab_index, true)
        {
            if let Some((slot, script)) = take_next_pending_script(tab_index, true) {
                crate::surf_log!("[surf] async script [{}] released after script gate", slot);
                execute_script_slot(tab_index, slot, script, "async");
                true
            } else {
                false
            }
        } else {
            false
        }
    };

    finish_blocking_scripts_for_tab(tab_index);

    if ran && any_script_work_pending() {
        schedule_script_pump();
    }
}

/// Resize the active tab's webview to match the content area.
fn resize_active_webview_now() {
    let st = state();
    let (w, h) = st.content_view.get_size();
    if w <= 0 || h <= 0 || st.active_tab >= st.tabs.len() {
        return;
    }
    // Fullscreen video uses its own canvas. Relayout of the hidden page
    // can collapse its scroll range while the script worker owns the DOM.
    let tab = &mut st.tabs[st.active_tab];
    if !tab.media.as_ref().is_some_and(media::Player::has_overlay) {
        tab.webview.resize(w, h);
    }
    media::fullscreen::repaint();
}

fn active_tab_has_viewport_size_mismatch() -> bool {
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
}

fn active_tab_allows_expensive_resize() -> bool {
    let st = state();
    if st.active_tab >= st.tabs.len() {
        return false;
    }
    let tab = &st.tabs[st.active_tab];
    !tab.is_loading && tab.load_state.phase != PageLoadPhase::LoadingSubresources
}

fn flush_deferred_resize_if_ready() {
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
fn schedule_active_webview_resize(delay_ms: u32) {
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

fn run_pending_start_navigation() {
    {
        let st = state();
        let timer_id = st.start_nav_timer;
        st.start_nav_timer = 0;
        defer_kill_timer(timer_id);
    }
    resize_active_webview_now();

    let start_url = {
        let st = state();
        st.pending_start_url.take()
    };
    if let Some(url) = start_url {
        let st = state();
        st.tabs[st.active_tab].url_text = libwebview::url_privacy::display_url(&url);
        let text = st.tabs[st.active_tab].url_text.clone();
        ui::show_address(&text);
        crate::surf_log!("[surf] startup navigation after initial viewport resize");
        tab::navigate(&url);
    }
}

// ═══════════════════════════════════════════════════════════
// Network worker result processing
// ═══════════════════════════════════════════════════════════

/// Start the network poll timer if not already running.
///
/// Results wake the UI thread themselves. This timer collects what arrived
/// during scrolling and notices when nothing is left to wait for.
/// Auto-stops after 60 consecutive empty polls (~3 seconds idle).
/// Restarted by `ensure_net_poll_timer()` when new fetches are submitted.
fn start_net_poll_timer() {
    let st = state();
    if st.net_poll_timer != 0 {
        return;
    }
    static mut EMPTY_POLLS: u32 = 0;
    crate::surf_log!(
        "[surf] net-poll timer start: worker_pending={} tabs_waiting={}",
        net_worker::has_pending_activity(),
        st.tabs.iter().any(tab_waiting_on_network)
    );
    st.net_poll_timer = ui_lib::set_timer(NET_POLL_INTERVAL_MS, || {
        static mut STALE_WAIT_POLLS: u32 = 0;
        #[cfg(feature = "debug_surf")]
        let mailbox_counts = net_worker::mailbox_pending_counts();
        #[cfg(feature = "debug_surf")]
        crate::surf_log!(
            "[surf] net-poll tick: timer={} worker_pending={} mailbox_counts={:?}",
            state().net_poll_timer,
            net_worker::has_pending_activity(),
            mailbox_counts
        );
        if scroll_interaction_hot() {
            state().scroll_render_pending = true;
            ensure_anim_timer();
            return;
        }
        net_worker::rearm_notification();
        let results = drain_results_from_mailboxes();
        if results.is_empty() {
            let st = state();
            let tab_waiting_on_network = st.tabs.iter().any(tab_waiting_on_network);
            let worker_pending = net_worker::has_pending_activity();
            #[cfg(feature = "debug_surf")]
            crate::surf_log!(
                "[surf] net-poll empty: waiting_on_network={} worker_pending={} timer={}",
                tab_waiting_on_network,
                worker_pending,
                st.net_poll_timer
            );
            if worker_pending {
                unsafe {
                    EMPTY_POLLS = 0;
                    STALE_WAIT_POLLS = 0;
                }
                return;
            }
            if tab_waiting_on_network {
                unsafe {
                    STALE_WAIT_POLLS += 1;
                }
                if unsafe { STALE_WAIT_POLLS } <= NET_STALE_WAIT_EMPTY_POLLS {
                    unsafe {
                        EMPTY_POLLS = 0;
                    }
                    return;
                }
                crate::surf_log!(
                    "[surf] net-poll stale wait: no worker activity for {} empty poll(s), allowing timer to idle",
                    unsafe { STALE_WAIT_POLLS }
                );
            }

            unsafe {
                EMPTY_POLLS += 1;
            }
            if unsafe { EMPTY_POLLS } > 60 {
                unsafe {
                    EMPTY_POLLS = 0;
                    STALE_WAIT_POLLS = 0;
                }
                let st = state();
                if st.net_poll_timer != 0 {
                    crate::surf_log!("[surf] net-poll timer stop after idle");
                    defer_kill_timer(st.net_poll_timer);
                    st.net_poll_timer = 0;
                }
            }
            return;
        }
        unsafe {
            EMPTY_POLLS = 0;
            STALE_WAIT_POLLS = 0;
        }
        process_fetched_results(results);
    });
}

fn tab_waiting_on_network(tab: &tab::TabState) -> bool {
    tab.is_loading || !tab.ready_for_script_execution()
}

fn network_work_pending() -> bool {
    let st = state();
    st.tabs.iter().any(tab_waiting_on_network) || net_worker::has_pending_activity()
}

fn drain_results_from_mailboxes() -> Vec<net_worker::FetchResult> {
    let st = state();
    let mut all_results = Vec::new();
    for tab_index in 0..st.tabs.len() {
        let mut tab_results = net_worker::drain_results_for_tab(tab_index);
        if !tab_results.is_empty() {
            crate::surf_log!(
                "[surf] drained {} result(s) from tab mailbox {}",
                tab_results.len(),
                tab_index
            );
            all_results.append(&mut tab_results);
        }
    }
    if !all_results.is_empty() {
        memory::relieve();
    }
    all_results
}

/// Ensure the network poll timer is running. Called when new fetches are submitted.
pub(crate) fn ensure_net_poll_timer() {
    if !network_work_pending() {
        return;
    }
    start_net_poll_timer();
}

pub(crate) fn handle_net_worker_results_ready() {
    if scroll_interaction_hot() {
        // The poll timer delivers them once the page rests.
        ensure_net_poll_timer();
        return;
    }
    let results = drain_results_from_mailboxes();
    if !results.is_empty() {
        process_fetched_results(results);
    }
}

/// Dispatch completed fetch results to their handlers.
///
/// Image and font results usually set per-tab dirty flags instead of triggering
/// immediate relayouts. CSS is applied more strictly: Surf now waits for the
/// stylesheet chain to finish and flushes layout before running blocking scripts.
fn process_fetched_results(results: Vec<net_worker::FetchResult>) {
    let mut batches: Vec<(usize, Vec<net_worker::FetchResult>)> = Vec::new();
    let mut nav_count = 0usize;
    let mut css_count = 0usize;
    let mut image_count = 0usize;
    let mut iframe_count = 0usize;
    let mut font_count = 0usize;
    let mut script_count = 0usize;
    let mut module_count = 0usize;
    for result in results {
        match result {
            net_worker::FetchResult::NavDone { .. } | net_worker::FetchResult::NavError { .. } => {
                nav_count += 1;
            }
            net_worker::FetchResult::CssDone { .. } => css_count += 1,
            net_worker::FetchResult::FrameFile { .. }
            | net_worker::FetchResult::VideoDone { .. }
            | net_worker::FetchResult::ImageDone { .. } => image_count += 1,
            net_worker::FetchResult::IframeSnapshotDone { .. } => iframe_count += 1,
            net_worker::FetchResult::FontDone { .. } => font_count += 1,
            net_worker::FetchResult::ScriptDone { .. } => script_count += 1,
            net_worker::FetchResult::ModuleScriptDone { .. } => module_count += 1,
        }
        let tab_index = result.tab_index();
        if let Some((_, batch)) = batches.iter_mut().find(|(idx, _)| *idx == tab_index) {
            batch.push(result);
        } else {
            batches.push((tab_index, vec![result]));
        }
    }
    crate::surf_log!(
        "[surf] drain_results: total={} nav={} css={} image={} iframe={} font={} script={} module={}",
        nav_count + css_count + image_count + iframe_count + font_count + script_count + module_count,
        nav_count,
        css_count,
        image_count,
        iframe_count,
        font_count,
        script_count,
        module_count
    );

    for (tab_index, batch) in batches {
        let mut nav_results = Vec::new();
        let mut css_results = Vec::new();
        let mut script_results = Vec::new();
        let mut font_results = Vec::new();
        let mut images = Vec::new();
        for result in batch {
            match result {
                net_worker::FetchResult::NavDone { .. }
                | net_worker::FetchResult::NavError { .. } => nav_results.push(result),
                net_worker::FetchResult::CssDone { .. } => css_results.push(result),
                net_worker::FetchResult::ScriptDone { .. }
                | net_worker::FetchResult::ModuleScriptDone { .. } => script_results.push(result),
                net_worker::FetchResult::FontDone { .. } => font_results.push(result),
                net_worker::FetchResult::FrameFile { .. }
                | net_worker::FetchResult::VideoDone { .. }
                | net_worker::FetchResult::ImageDone { .. }
                | net_worker::FetchResult::IframeSnapshotDone { .. } => images.push(result),
            }
        }
        crate::surf_log!(
            "[surf] tab {} result batch: nav={} css={} script={} font={} image_or_iframe={}",
            tab_index,
            nav_results.len(),
            css_results.len(),
            script_results.len(),
            font_results.len(),
            images.len()
        );
        images.sort_by_key(|result| match result {
            net_worker::FetchResult::ImageDone { priority, .. } => match priority {
                net_worker::ImagePriority::Viewport => 0usize,
                net_worker::ImagePriority::Deferred => 1usize,
            },
            net_worker::FetchResult::IframeSnapshotDone { .. } => 0usize,
            _ => 0usize,
        });

        let deferred_images = if images.len() > IMAGE_RESULTS_PER_TAB_BATCH {
            images.split_off(IMAGE_RESULTS_PER_TAB_BATCH)
        } else {
            Vec::new()
        };

        if !deferred_images.is_empty() {
            crate::surf_log!(
                "[surf] deferring {} image result(s) for tab {} to keep UI responsive",
                deferred_images.len(),
                tab_index
            );
            net_worker::put_results_back(deferred_images);
        }

        let mut urgent = nav_results;
        urgent.extend(css_results);
        urgent.extend(font_results);
        urgent.extend(images);
        // Script execution can block the UI thread for a long time on heavy
        // pages. Apply visual resources first so their DevTools timing and
        // rendering are not stuck behind synchronous JS work.
        urgent.extend(script_results);

        let batch_start_ms = anyos_std::sys::uptime_ms();
        let mut processed = 0usize;
        let image_only_batch = urgent.iter().all(|result| {
            matches!(
                result,
                net_worker::FetchResult::ImageDone { .. }
                    | net_worker::FetchResult::IframeSnapshotDone { .. }
            )
        });
        while !urgent.is_empty() {
            let result = urgent.remove(0);
            process_single_fetch_result(result);
            processed += 1;
            let elapsed = anyos_std::sys::uptime_ms().wrapping_sub(batch_start_ms);
            let budget_exhausted =
                processed >= MAX_RESULTS_PER_UI_POLL || elapsed >= RESULT_PROCESS_BUDGET_MS;
            let keep_image_burst_moving = image_only_batch
                && processed < MIN_IMAGE_RESULTS_PER_UI_POLL
                && elapsed < IMAGE_BURST_MIN_GRACE_MS;
            if budget_exhausted && !keep_image_burst_moving {
                if !urgent.is_empty() {
                    crate::surf_log!(
                        "[surf] requeue {} result(s) for tab {} after ui budget processed={} elapsed={}ms",
                        urgent.len(),
                        tab_index,
                        processed,
                        elapsed
                    );
                    net_worker::put_results_back(urgent);
                    ensure_net_poll_timer();
                }
                break;
            }
        }
    }
}

fn record_resource_completion(
    tab_index: usize,
    url: &http::Url,
    size: u64,
    timing: Option<http::RequestTiming>,
    from_cache: bool,
) {
    if let Some(timing) = timing {
        if from_cache {
            devtools::record_request_cached_with_timing(tab_index, &url.host, &url.path, size, timing);
        } else {
            devtools::record_request_done_with_timing(tab_index, &url.host, &url.path, timing.response_status as u32, size, timing);
        }
    } else {
        devtools::record_request_done(tab_index, &url.host, &url.path, 0, size);
    }
}

fn process_single_fetch_result(result: net_worker::FetchResult) {
    match result {
        net_worker::FetchResult::NavDone {
            tab_index,
            response,
            url,
            cookies,
            generation,
        } => {
            devtools::record_request_done_with_timing(
                tab_index,
                &url.host,
                &url.path,
                response.status as u32,
                response.body.len() as u64,
                response.timing,
            );
            let start_ms = anyos_std::sys::uptime_ms();
            handle_nav_done(tab_index, response, url, cookies, generation);
            log_main_phase_elapsed("handle_nav_done", start_ms);
        }
        net_worker::FetchResult::NavError {
            tab_index,
            error_msg,
            unknown_host,
            not_opened,
            generation,
        } => {
            devtools::record_request_done_by_kind(tab_index, "html", 0, 0);
            let start_ms = anyos_std::sys::uptime_ms();
            handle_nav_error(tab_index, error_msg, unknown_host, not_opened, generation);
            log_main_phase_elapsed("handle_nav_error", start_ms);
        }
        net_worker::FetchResult::CssDone {
            link_serial,
            source_order,
            tab_index,
            href,
            url,
            body,
            headers,
            parsed,
            timing,
            from_cache,
            generation,
        } => {
            record_resource_completion(tab_index, &url, body.len() as u64, timing, from_cache);
            let start_ms = anyos_std::sys::uptime_ms();
            handle_css_done(tab_index, href, body, headers, parsed, generation, source_order, link_serial);
            schedule_js_runtime_timer();
            log_main_phase_elapsed("handle_css_done", start_ms);
        }
        net_worker::FetchResult::ImageDone {
            tab_index,
            src,
            url,
            body,
            encoded_len,
            headers,
            decoded_raster,
            priority,
            from_deferred,
            timing,
            from_cache,
            generation,
        } => {
            record_resource_completion(tab_index, &url, encoded_len as u64, timing, from_cache);
            let start_ms = anyos_std::sys::uptime_ms();
            let needs_layout = handle_image_done(
                tab_index,
                src,
                url,
                encoded_len,
                body,
                headers,
                decoded_raster,
                priority,
                from_deferred,
                generation,
            );
            log_main_phase_elapsed("handle_image_done", start_ms);
            if needs_layout {
                request_layout_refresh(tab_index);
            } else {
                request_image_refresh(tab_index);
            }
        }
        net_worker::FetchResult::FrameFile { response, .. } => downloads::from_response(response, false),
        net_worker::FetchResult::VideoDone { tab_index, node_id, src, url, response, generation } => {
            let (status, size) = response.as_ref().map_or((0, 0), |r| (r.status as u32, r.body.len() as u64));
            devtools::record_request_done(tab_index, &url.host, &url.path, status, size);
            media::received(tab_index, generation, node_id, &src, response);
        }
        net_worker::FetchResult::IframeSnapshotDone {
            tab_index,
            within,
            node_id,
            src,
            url,
            body_len,
            child_frame,
            pixels,
            render_width,
            render_height,
            stylesheet_count,
            script_count,
            render_ms,
            width: _requested_width,
            height: _requested_height,
            timing,
            from_cache,
            generation,
        } => {
            record_resource_completion(tab_index, &url, body_len as u64, timing, from_cache);
            crate::surf_log!(
                "[surf] received IframeSnapshotDone: tab={} node={} src={} bytes={} css={} scripts={} pixels={} render_ms={} gen={}",
                tab_index,
                node_id,
                src,
                body_len,
                stylesheet_count,
                script_count,
                pixels.len(),
                render_ms,
                generation
            );
            if !within.is_empty() {
                let requested = ui::format_url(&url);
                if !pixels.is_empty() && state().tabs[tab_index].webview.complete_embedded_frame(
                    &within, node_id, &src, &requested, pixels, (render_width, render_height), child_frame,
                ) {
                    crate::surf_log!("[surf] completed embedded frame tab={} within={:?} node={}", tab_index, within, node_id);
                    schedule_js_runtime_timer();
                    request_image_refresh(tab_index);
                }
                return;
            }
            let start_ms = anyos_std::sys::uptime_ms();
            let changed = resources::add_iframe_snapshot_pixels(
                tab_index,
                node_id,
                pixels,
                render_width,
                render_height,
                generation,
            );
            log_main_phase_elapsed("handle_iframe_snapshot_done", start_ms);
            if changed {
                if let Some(frame) = child_frame {
                    let requested = ui::format_url(&url);
                    if state().tabs[tab_index].webview.complete_frame_navigation(node_id, &src, &requested, frame) {
                        crate::surf_log!("[surf] completed frame navigation tab={} node={}", tab_index, node_id);
                        schedule_js_runtime_timer();
                    }
                }
                request_image_refresh(tab_index);
            }
        }
        net_worker::FetchResult::FontDone {
            tab_index,
            family,
            weight,
            italic,
            url,
            body,
            display,
            timing,
            from_cache,
            generation,
        } => {
            record_resource_completion(tab_index, &url, body.len() as u64, timing, from_cache);
            let start_ms = anyos_std::sys::uptime_ms();
            let needs_layout =
                handle_font_done(tab_index, family, weight, italic, body, display, generation);
            log_main_phase_elapsed("handle_font_done", start_ms);
            if needs_layout {
                request_render(tab_index, RenderWork::Layout, RenderSchedule::Debounced);
            }
        }
        net_worker::FetchResult::ScriptDone {
            tab_index,
            slot,
            url,
            body,
            headers,
            timing,
            from_cache,
            generation,
        } => {
            record_resource_completion(tab_index, &url, body.len() as u64, timing, from_cache);
            crate::surf_log!(
                "[surf] received ScriptDone: tab={} slot={} bytes={} gen={}",
                tab_index,
                slot,
                body.len(),
                generation
            );
            let start_ms = anyos_std::sys::uptime_ms();
            handle_script_done(tab_index, slot, url, body, headers, generation);
            log_main_phase_elapsed("handle_script_done", start_ms);
        }
        net_worker::FetchResult::ModuleScriptDone {
            tab_index,
            specifier,
            url,
            body,
            headers,
            timing,
            from_cache,
            generation,
        } => {
            record_resource_completion(tab_index, &url, body.len() as u64, timing, from_cache);
            crate::surf_log!(
                "[surf] received ModuleScriptDone: tab={} specifier={} bytes={} gen={}",
                tab_index,
                specifier,
                body.len(),
                generation
            );
            let start_ms = anyos_std::sys::uptime_ms();
            handle_module_script_done(tab_index, specifier, url, body, headers, generation);
            log_main_phase_elapsed("handle_module_script_done", start_ms);
        }
    }
}

fn render_delay_ms_for(tab_index: usize, work: RenderWork) -> u32 {
    let st = state();
    if tab_index >= st.tabs.len() {
        return 120;
    }
    let active = tab_index == st.active_tab;
    let phase = st.tabs[tab_index].load_state.phase;
    if active
        && work == RenderWork::Paint
        && (st.tabs[tab_index].deferred_images_inflight > 0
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

fn schedule_render_flush(delay_ms: u32) {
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
fn request_render(tab_index: usize, work: RenderWork, schedule: RenderSchedule) {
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

fn flush_relayout_for_tab(tab_idx: usize) {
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

fn flush_pending_render_before_scripts(tab_index: usize) {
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
fn flush_relayout() {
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

/// Handle a completed navigation fetch: decode body, render HTML, update
/// history, queue external resources.
fn handle_nav_done(
    tab_index: usize,
    mut response: http::Response,
    original_url: http::Url,
    _worker_cookies: http::CookieJar,
    generation: u32,
) {
    let st = state();
    let tab_idx = tab_index;
    if tab_idx >= st.tabs.len() {
        return;
    }

    // Discard stale result from a previous navigation.
    if !st.tabs[tab_idx].load_state.generation_matches(generation) {
        return;
    }

    crate::surf_log!(
        "[surf] nav done: tab={} status={} bytes={} gen={}",
        tab_idx,
        response.status,
        response.body.len(),
        generation
    );

    if response.transfer.is_some() {
        downloads::from_response(response, st.tabs[tab_idx].posted);
        return tab::stay(tab_idx);
    }

    // A server error page is a document at the response URL. Dropping
    // it leaves the previous page visible with the wrong address.
    let mut status_text = tab::status("Done");
    if response.status < 200 || response.status >= 400 {
        status_text = tab::status("HTTP error ");
        ui::push_u32(&mut status_text, response.status as u32);
        let html_error = (400..600).contains(&response.status)
            && !response.body.is_empty()
            && http::find_header_value(&response.headers, "content-type")
                .and_then(|value| value.split(';').next())
                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/html"));
        if !html_error {
            st.tabs[tab_idx].is_loading = false;
            st.tabs[tab_idx].status_text = status_text;
            ui::update_status();
            ui::update_tab_labels();
            return;
        }
    }

    st.tabs[tab_idx].status_text = tab::status("Rendering...");
    if st.active_tab == tab_idx {
        ui::update_status();
    }

    if media::video_response(&response.headers) {
        let base = response.final_url.unwrap_or(original_url);
        media::open(tab_idx, base, media::Source::Response(response.body));
        return;
    }
    media::clear(tab_idx);
    // Decode response body (charset detection + Latin-1 transcoding).
    let body_text = resources::decode_http_body(&response.body, &response.headers);

    // Determine base URL (post-redirect URL takes precedence).
    let base_url = response.final_url.unwrap_or(original_url);
    let url_str = ui::format_url(&base_url);
    let mime = http::download::media_type(&response.headers);
    let body_text = plain_document::wrap(&mime, &body_text, &url_str).unwrap_or(body_text);
    crate::surf_log!(
        "[surf] nav render start: tab={} url={} html_chars={}",
        tab_idx,
        url_str,
        body_text.len()
    );

    // Clear all state from the previous page (DOM, layout, images, JS, CSS).
    st.tabs[tab_idx].start_at_top();
    st.tabs[tab_idx].webview.navigate_clear();
    st.tabs[tab_idx].clear_scripts();
    // The previous page logged on until its successor arrived.
    st.tabs[tab_idx].js_console_logged_len = 0;
    st.tabs[tab_idx].deferred_images.clear();
    st.tabs[tab_idx].requested_image_urls.clear();
    st.tabs[tab_idx].image_request_aliases.clear();
    st.tabs[tab_idx].requested_iframe_snapshots.clear();
    st.tabs[tab_idx].deferred_images_inflight = 0;
    st.tabs[tab_idx].favicon_pixels.clear();
    st.tabs[tab_idx].favicon_w = 0;
    st.tabs[tab_idx].favicon_h = 0;
    st.tabs[tab_idx].requested_favicon_url.clear();
    st.tabs[tab_idx].css_background_scan_pending = false;
    st.tabs[tab_idx].stylesheet_links.clear();
    st.tabs[tab_idx].inline_svg_cache.clear();
    st.tabs[tab_idx].svg_sprites.clear();

    // Set URL and cookies on the JS runtime before rendering.
    st.tabs[tab_idx].webview.set_url(&url_str);
    st.tabs[tab_idx].webview.js_runtime().set_cookies("");

    // Parse and store the HTML document (without JS). We intentionally defer
    // the first expensive full relayout until the stylesheet gate is ready so
    // large pages do not spend seconds rendering a mostly-unstyled version
    // only to immediately throw it away once CSS arrives.
    st.tabs[tab_idx].load_state.begin_parse();
    log_tab_load_state(tab_idx, "begin_parse");
    st.tabs[tab_idx].webview.set_base_background(0xFFFF_FFFF);
    st.tabs[tab_idx].webview.set_html_dom_only(&body_text);
    if st.config.js_enabled && matches!(base_url.scheme.as_str(), "http" | "https") {
        st.tabs[tab_idx].webview.enable_html_clicks(&response.headers);
    }
    st.tabs[tab_idx].webview.js_runtime().own_document_realm();
    st.tabs[tab_idx].webview.js_runtime().set_same_origin_get(&url_str, http::script_get);
    st.tabs[tab_idx].webview.js_runtime().set_cacheable_same_origin_get(http::cached_script_get);
    st.tabs[tab_idx].webview.js_runtime().set_script_transport(&url_str, http::script_request);
    st.tabs[tab_idx].webview.js_runtime().set_stream_transport(http::stream_request);
    st.tabs[tab_idx].webview.js_runtime().set_first_party_cookies(st.cookies.for_document(&base_url));
    st.tabs[tab_idx].webview.set_referrer_policy(&response.headers);
    st.tabs[tab_idx].webview.js_runtime().set_xhr_worker(net_worker::submit_xhr);
    crate::surf_log!(
        "[surf] html parsed: tab={} title_present={} dom_present={}",
        tab_idx,
        st.tabs[tab_idx].webview.get_title().is_some(),
        st.tabs[tab_idx].webview.dom().is_some()
    );
    let document_base = st.tabs[tab_idx].webview.dom()
        .map_or_else(|| base_url.clone(), |dom| http::document_base(&base_url, dom));
    if let Some(refresh_url) = st.tabs[tab_idx].webview.immediate_meta_refresh_url() {
        let resolved = http::resolve_url(&document_base, &refresh_url);
        let target = ui::format_url(&resolved);
        crate::surf_log!("[surf] meta refresh: tab={} to {}", tab_idx, target);
        if tab_idx == st.active_tab {
            tab::navigate(&target);
        }
        return;
    }

    // Extract page title.
    let title = st.tabs[tab_idx]
        .webview
        .get_title()
        .unwrap_or_else(String::new);

    if !libwebview::url_privacy::sign_in(&url_str) {
        st.tabs[tab_idx].record_history(&url_str);
    }
    let revisit = st.tabs[tab_idx].load_state.revisit;
    st.tabs[tab_idx].show_place(revisit);

    st.tabs[tab_idx].page_title = title;
    st.tabs[tab_idx].url_text = libwebview::url_privacy::display_url(&url_str);
    st.tabs[tab_idx].current_url = Some(base_url.clone());
    st.tabs[tab_idx].status_text = status_text;
    st.tabs[tab_idx].is_loading = false;

    // Update chrome UI.
    if st.active_tab == tab_idx {
        let url_for_field = st.tabs[tab_idx].url_text.clone();
        ui::follow_address(&url_for_field);
        ui::update_title();
        ui::update_status();
    }
    ui::update_tab_labels();
    if st.active_tab == tab_idx {
        ui::update_devtools();
    }

    // Connect any WebSockets that JS requested during set_html().
    connect_pending_ws(tab_idx);

    let generation = st.tabs[tab_idx].load_state.generation;

    // Match surf-host more closely: queue stylesheets first, but do not let
    // hundreds of images block external scripts in the single network worker.
    let pending_stylesheet_count = if let Some(dom) = st.tabs[tab_idx].webview.dom() {
        resources::queue_favicon(dom, &base_url, tab_idx);
        let css_count = resources::queue_stylesheets(&mut st.tabs[tab_idx], &base_url, tab_idx);
        css_count
    } else {
        0
    };
    if resources::queue_inline_svgs(&st.tabs[tab_idx].webview, &base_url, tab_idx)
        && pending_stylesheet_count == 0
    {
        request_layout_refresh(tab_idx);
    }
    // Collect script entries (inline + external) in document order.
    // External scripts are queued after stylesheets/fonts, but before images,
    // so app boot code is not delayed behind hundreds of media downloads.
    {
        let entries = st.tabs[tab_idx].webview.script_entries();
        debugger::collect(&mut st.tabs[tab_idx], &entries);
        let mut pending = Vec::with_capacity(entries.len());
        let mut modes = Vec::with_capacity(entries.len());
        let mut labels = Vec::with_capacity(entries.len());
        let mut awaited = Vec::with_capacity(entries.len());
        let mut modules = Vec::with_capacity(entries.len());
        let mut ext_count = 0usize;
        let mut inline_count = 0usize;
        let mut async_count = 0usize;
        for (slot, entry) in entries.iter().enumerate() {
            match entry {
                libwebview::js::ScriptEntry::Inline { text, mode } => {
                    let label = String::from("<inline>");
                    if matches!(mode, libwebview::js::ScriptMode::Module) {
                        let specifier = anyos_std::format!("<inline-module-{}>", slot);
                        st.tabs[tab_idx]
                            .webview
                            .js_runtime()
                            .register_module_source(&specifier, text);
                        queue_module_dependencies(tab_idx, &document_base, text, generation);
                        let imports = static_imports(tab_idx, &document_base, text);
                        st.tabs[tab_idx].modules.arrived(&specifier, imports);
                        pending.push(Some(module_import_wrapper(&specifier)));
                        modules.push(specifier);
                    } else {
                        modules.push(String::new());
                        pending.push(Some(text.clone()));
                    }
                    modes.push(mode.clone());
                    labels.push(label);
                    awaited.push(false);
                    inline_count += 1;
                    if matches!(mode, libwebview::js::ScriptMode::Async) {
                        async_count += 1;
                    }
                }
                libwebview::js::ScriptEntry::External { src: src_url, mode } => {
                    let full_url = http::resolve_url(&document_base, src_url);
                    crate::surf_log!("[surf] queuing script fetch [{}]: {}", slot, src_url);
                    net_worker::submit(net_worker::FetchRequest::Script {
                        tab_index: tab_idx,
                        slot,
                        src: src_url.clone(),
                        url: full_url,
                        generation,
                    });
                    pending.push(None);
                    modes.push(mode.clone());
                    labels.push(src_url.clone());
                    awaited.push(true);
                    modules.push(String::new());
                    if matches!(mode, libwebview::js::ScriptMode::Async) {
                        async_count += 1;
                    }
                    if !matches!(mode, libwebview::js::ScriptMode::Async) {
                        ext_count += 1;
                    }
                }
            }
        }
        st.tabs[tab_idx].pending_scripts = pending;
        st.tabs[tab_idx].pending_script_modes = modes;
        st.tabs[tab_idx].pending_script_labels = labels;
        st.tabs[tab_idx].awaited_scripts = awaited;
        st.tabs[tab_idx].script_modules = modules;
        crate::devtools::sources_updated(tab_idx);
        st.tabs[tab_idx]
            .load_state
            .begin_subresource_load(pending_stylesheet_count, ext_count);
        st.tabs[tab_idx].load_state.pending_async_count = async_count;
        st.tabs[tab_idx].webview.js_runtime().begin_loading();
        crate::surf_log!(
            "[surf] subresources queued: tab={} stylesheets={} scripts_total={} inline_scripts={} external_blocking_or_defer={} async_scripts={}",
            tab_idx,
            pending_stylesheet_count,
            entries.len(),
            inline_count,
            ext_count,
            async_count
        );
        log_tab_load_state(tab_idx, "after_begin_subresource_load");
        if entries
            .iter()
            .any(|entry| matches!(entry, libwebview::js::ScriptEntry::External { .. }))
        {
            ensure_net_poll_timer();
        }
    }
    let modulepreload_count = queue_modulepreload_dependencies(tab_idx, &document_base, generation);
    if modulepreload_count > 0 {
        crate::surf_log!(
            "[surf] modulepreloads queued: tab={} count={}",
            tab_idx,
            modulepreload_count
        );
        log_tab_load_state(tab_idx, "after_modulepreload_queue");
    }

    if let Some(dom) = st.tabs[tab_idx].webview.dom() {
        let startup_critical_only =
            pending_stylesheet_count > 0 || st.tabs[tab_idx].load_state.pending_script_count > 0;
        resources::queue_images(dom, &base_url, tab_idx, startup_critical_only);
        let _ = promote_viewport_deferred_images_for_tab(tab_idx);
    }
    log_tab_load_state(tab_idx, "after_queue_images");

    if pending_stylesheet_count == 0 {
        // With only inline CSS there is no stylesheet completion callback.
        // Discover CSS images after the first style resolution in this case.
        st.tabs[tab_idx].css_background_scan_pending = true;
        request_render(tab_idx, RenderWork::Layout, RenderSchedule::Immediate);
    }

    // Run scripts only after the stylesheet chain has finished loading, and
    // flush any pending CSS layout before JS gets a chance to mutate the DOM.
    if st.tabs[tab_idx].ready_for_script_execution() {
        execute_pending_scripts(tab_idx);
    } else {
        flush_deferred_resize_if_ready();
    }

    // Restart animation/scroll tick timer (may have been stopped while idle).
    ensure_anim_timer();

    // Refresh DevTools panels — DOM is now populated.
    devtools::refresh_inspector();
    devtools::refresh_console();
}

/// Handle a navigation error: show the error message in the status bar.
fn handle_nav_error(
    tab_index: usize,
    error_msg: &'static str,
    unknown_host: bool,
    mut refusal: Box<not_opened::Refusal>,
    generation: u32,
) {
    let st = state();
    let tab_idx = tab_index;
    if tab_idx >= st.tabs.len() || !st.tabs[tab_idx].load_state.generation_matches(generation) {
        return;
    }
    // What looked like an address was none. Search for it.
    let search = st.tabs[tab_idx].search_instead.take();
    if let Some(url) = search.filter(|_| unknown_host && tab_idx == st.active_tab) {
        crate::surf_log!("[surf] unknown host, searching instead");
        return tab::navigate(&url);
    }
    st.tabs[tab_idx].load_state.mark_failed();
    st.tabs[tab_idx].is_loading = false;
    st.tabs[tab_idx].status_text = String::from(i18n::t(error_msg));
    refusal.replace = st.tabs[tab_idx].load_state.replace_history;
    st.tabs[tab_idx].url_text = libwebview::url_privacy::display_url(&refusal.url);
    st.tabs[tab_idx].not_opened = Some(*refusal);
    if st.active_tab == tab_idx {
        let address = st.tabs[tab_idx].url_text.clone();
        ui::follow_address(&address);
    }
    if st.active_tab == tab_idx {
        ui::update_status();
    }
    ui::update_tab_labels();
    flush_deferred_resize_if_ready();
}

/// Handle a completed CSS stylesheet fetch: apply the stylesheet.
fn handle_css_done(
    tab_index: usize,
    href: String,
    body: Vec<u8>,
    headers: String,
    parsed: Option<net_worker::DecodedCss>,
    generation: u32,
    source_order: Vec<usize>,
    link_serial: usize,
) {
    let st = state();
    if tab_index >= st.tabs.len() {
        return;
    }
    if !st.tabs[tab_index].load_state.generation_matches(generation) {
        return;
    }

    crate::surf_log!(
        "[surf] css done: tab={} href={} bytes={} gen={} pending_css_before={}",
        tab_index,
        href,
        body.len(),
        generation,
        st.tabs[tab_index].load_state.pending_stylesheet_count
    );

    st.tabs[tab_index].load_state.on_stylesheet_finished();
    // The next layout asks for the pictures of this style sheet. Another one
    // that is still on its way does not hold them up.
    st.tabs[tab_index].css_background_scan_pending = true;
    log_tab_load_state(tab_index, "after_css_finished");

    // Empty CSS is valid. Only successful worker responses have a parsed
    // sheet, including cache hits. Count imports before completing the link.
    let base_url = crate::http::parse_url(&href).ok();
    let parsed = parsed.filter(|_| {
        let strict = http::find_header_value(&headers, "x-content-type-options")
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("nosniff"));
        !strict || http::find_header_value(&headers, "content-type")
            .and_then(|value| value.split(';').next())
            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/css"))
    });
    let imports = parsed.as_ref().filter(|_| base_url.is_some())
        .map_or(0, |p| p.sheet.imports.len());
    let current = st.tabs[tab_index].stylesheet_links.finish(link_serial, parsed.is_some(), imports);
    if !current || parsed.is_none() {
        if st.tabs[tab_index].load_state.pending_stylesheet_count == 0 {
            st.tabs[tab_index].css_background_scan_pending = true;
            request_render(tab_index, RenderWork::Layout, RenderSchedule::Debounced);
        }
        if st.tabs[tab_index].ready_for_script_execution() {
            flush_pending_render_before_scripts(tab_index);
            execute_pending_scripts(tab_index);
        }
        return;
    }

    let css_text = resources::decode_http_body(&body, &headers);
    crate::surf_log!(
        "[surf] css fingerprint: href={} chars={} fnv1a={:016x} prefix={:?}",
        href,
        css_text.len(),
        debug_text_fingerprint(&css_text),
        debug_text_prefix(&css_text, 120)
    );

    let Some(net_worker::DecodedCss { mut sheet, text }) = parsed else { return };
    if let [link, usize::MAX] = source_order[..] {
        let left = http::find_header_value(&headers, net_worker::LEFT_ORIGIN).is_some();
        let allowed = http::find_header_value(&headers, "access-control-allow-origin");
        if !left && st.tabs[tab_index].webview.sheet_is_readable(link, &href, allowed) {
            sheet.text = Some(text.into());
        }
    }
    sheet.source_order = source_order.clone();
    st.tabs[tab_index].webview.add_parsed_stylesheet(sheet);
    crate::surf_log!("[surf] applied CSS: {}", href);

    // Process @import URLs from the newly added stylesheet.
    if let Some(base_url) = base_url {
        let imports: Vec<String> = st.tabs[tab_index]
            .webview
            .last_stylesheet_imports()
            .to_vec();
        let had_imports = !imports.is_empty();
        if had_imports {
            crate::surf_log!(
                "[surf] css imports discovered: tab={} href={} count={}",
                tab_index,
                href,
                imports.len()
            );
        }
        st.tabs[tab_index]
            .load_state
            .on_stylesheets_added(imports.len());
        for (index, import_url) in imports.into_iter().enumerate() {
            let mut path = source_order.clone();
            path.pop();
            path.extend_from_slice(&[index, usize::MAX]);
            let resolved = crate::http::resolve_url(&base_url, &import_url);
            crate::net_worker::submit(crate::net_worker::FetchRequest::Css {
                link_serial,
                source_order: path,
                tab_index,
                href: crate::ui::format_url(&resolved),
                url: resolved,
                generation,
            });
        }
        if had_imports {
            ensure_net_poll_timer();
            log_tab_load_state(tab_index, "after_css_imports_added");
        }
    }

    if st.tabs[tab_index].load_state.pending_stylesheet_count == 0 {
        st.tabs[tab_index].css_background_scan_pending = true;
        let schedule = {
            let active = tab_index == st.active_tab;
            if active {
                RenderSchedule::Immediate
            } else {
                RenderSchedule::Debounced
            }
        };
        request_render(tab_index, RenderWork::Layout, schedule);
    }

    if st.tabs[tab_index].ready_for_script_execution() {
        flush_pending_render_before_scripts(tab_index);
        execute_pending_scripts(tab_index);
    }
}

/// Handle a completed web font fetch: load TTF data into libfont.
///
/// Returns `true` if the font was loaded and a relayout is needed.
fn handle_font_done(
    tab_index: usize,
    family: String,
    weight: u32,
    italic: bool,
    body: Vec<u8>,
    display: libwebview::css::FontDisplay,
    generation: u32,
) -> bool {
    let st = state();
    if tab_index >= st.tabs.len() {
        return false;
    }
    if !st.tabs[tab_index].load_state.generation_matches(generation) {
        return false;
    }
    crate::surf_log!(
        "[surf] font done: tab={} family='{}' bytes={} display={} gen={}",
        tab_index,
        family,
        body.len(),
        font_display_name(display),
        generation
    );

    // Try loading the font data (supports TTF/sfnt and WOFF2 TrueType outlines).
    let webview = &mut st.tabs[tab_index].webview;
    if let Some(font_id) = resources::load_valid_web_font_data(&family, &body) {
        webview.register_web_font_with_style(&family, weight, italic, font_id);
        crate::surf_log!("[surf] loaded web font '{}' -> id {}", family, font_id);
        log_tab_load_state(tab_index, "after_font_loaded");
    } else {
        // The layout that follows names the next choice.
        webview.font_failed(&family, weight, italic);
        crate::surf_log!("[surf] failed to load web font '{}'", family);
        log_tab_load_state(tab_index, "after_font_failed");
    }
    true
}

/// Handle a completed image fetch: decode SVG or raster and add to cache.
///
/// Returns `true` if the image decode can affect geometry and therefore needs
/// a relayout instead of a paint-only refresh.
fn handle_image_done(
    tab_index: usize,
    src: String,
    url: http::Url,
    encoded_len: usize,
    body: Vec<u8>,
    headers: String,
    decoded_raster: Option<net_worker::DecodedRaster>,
    priority: net_worker::ImagePriority,
    from_deferred: bool,
    generation: u32,
) -> bool {
    let st = state();
    if tab_index >= st.tabs.len() {
        return false;
    }
    if !st.tabs[tab_index].load_state.generation_matches(generation) {
        return false;
    }
    crate::surf_log!(
        "[surf] image done: tab={} src={} bytes={} priority={} gen={}",
        tab_index,
        src,
        encoded_len,
        image_priority_name(priority),
        generation
    );

    if let Some(sprite) = src.strip_prefix(svg_sprites::PREFIX) {
        let tab = &mut st.tabs[tab_index];
        if tab.svg_sprites.finish(sprite, body) {
            if let Some(base) = tab.current_url.clone() {
                return resources::queue_inline_svgs(&tab.webview, &base, tab_index);
            }
        }
        return false;
    }

    if resources::is_favicon_src(&src) {
        if let Some(decoded_raster) = decoded_raster {
            if let Some((pixels, w, h)) = resources::scale_icon_pixels(
                &decoded_raster.pixels,
                decoded_raster.width,
                decoded_raster.height,
            ) {
                st.tabs[tab_index].favicon_pixels = pixels;
                st.tabs[tab_index].favicon_w = w;
                st.tabs[tab_index].favicon_h = h;
                st.tabs[tab_index].requested_favicon_url = ui::format_url(&url);
                ui::update_tab_labels();
                crate::surf_log!(
                    "[surf] favicon loaded: tab={} url={} size={}x{}",
                    tab_index,
                    st.tabs[tab_index].requested_favicon_url,
                    w,
                    h
                );
            }
        } else if !src.ends_with("/favicon.ico") {
            let _ = resources::queue_favicon_fallback(tab_index);
        }
        return false;
    }

    let _ = headers;
    let mut needs_layout = false;
    if let Some(decoded_raster) = decoded_raster {
        if let Some(black_ratio_ppm) = decoded_raster.suspicious_black_ppm {
            crate::surf_log!(
                "[surf] WARN suspicious worker image decode: src={} format={} {}x{} black_ratio_ppm={} tab={}",
                src,
                libimage_client::format_name(decoded_raster.format),
                decoded_raster.width,
                decoded_raster.height,
                black_ratio_ppm,
                tab_index
            );
        }
        let request_key = resources::image_request_key_for_url(&url);
        let mut image_srcs = Vec::new();
        image_srcs.push(src.clone());
        for alias in &st.tabs[tab_index].image_request_aliases {
            if alias.request_key == request_key
                && alias.src != src
                && !image_srcs.iter().any(|existing| existing == &alias.src)
            {
                image_srcs.push(alias.src.clone());
            }
        }
        let alias_count = image_srcs.len().saturating_sub(1);
        let width = decoded_raster.width;
        let height = decoded_raster.height;
        let mut pixels = decoded_raster.pixels;
        let last_idx = image_srcs.len().saturating_sub(1);
        for (idx, image_src) in image_srcs.into_iter().enumerate() {
            let pixels_for_src = if idx == last_idx {
                core::mem::take(&mut pixels)
            } else {
                pixels.clone()
            };
            let webview = &mut st.tabs[tab_index].webview;
            needs_layout |= if decoded_raster.ratio_only {
                webview.add_ratio_only_svg(&image_src, pixels_for_src, width, height)
            } else {
                webview.add_image_and_get_layout_effect(&image_src, pixels_for_src, width, height)
            };
            webview.set_drawing(&image_src, decoded_raster.drawing.clone());
            st.tabs[tab_index].webview.image_finished(&image_src);
        }
        if alias_count > 0 {
            crate::surf_log!(
                "[surf] image aliases applied: tab={} key={} aliases={}",
                tab_index,
                request_key,
                alias_count
            );
        }
    } else {
        st.tabs[tab_index].webview.image_finished(&src);
        crate::surf_log!(
            "[surf] image unavailable after worker decode: tab={} src={} bytes={}",
            tab_index,
            src,
            encoded_len
        );
    }
    if from_deferred && st.tabs[tab_index].deferred_images_inflight > 0 {
        st.tabs[tab_index].deferred_images_inflight -= 1;
    }
    if matches!(
        st.tabs[tab_index].load_state.phase,
        PageLoadPhase::Interactive
    ) {
        pump_deferred_images_for_tab(tab_index);
    } else if from_deferred
        && tab_index == st.active_tab
        && matches!(st.tabs[tab_index].load_state.phase, PageLoadPhase::LoadingSubresources)
    {
        // Deferred images in or just outside the viewport can load
        // independently of the blocking script queue.
        promote_viewport_deferred_images_for_tab(tab_index);
    }
    schedule_js_runtime_timer();
    log_tab_load_state(tab_index, "after_image_done");
    needs_layout
}

/// Handle a completed external script fetch.
///
/// Places the fetched text into the tab's `pending_scripts` slot.
/// When all slots are filled, executes all scripts in document order.
fn module_url_key(url: &http::Url) -> String {
    ui::format_url(url)
}

fn register_module_source_aliases(
    tab_index: usize,
    specifier: &str,
    url: &http::Url,
    source: &str,
) {
    let st = state();
    if tab_index >= st.tabs.len() || source.is_empty() {
        return;
    }
    let absolute = module_url_key(url);
    st.tabs[tab_index]
        .webview
        .js_runtime()
        .register_module_source(specifier, source);
    st.tabs[tab_index]
        .webview
        .js_runtime()
        .register_module_source(&absolute, source);
    for alias in module_source_aliases(specifier, url) {
        st.tabs[tab_index]
            .webview
            .js_runtime()
            .register_module_source(&alias, source);
    }
}

fn module_source_aliases(specifier: &str, url: &http::Url) -> Vec<String> {
    let mut aliases = Vec::new();
    push_unique_module_alias(&mut aliases, specifier);
    push_unique_module_alias(&mut aliases, &module_url_key(url));
    push_unique_module_alias(&mut aliases, &url.path);
    push_unique_module_alias(&mut aliases, url.path.trim_start_matches('/'));

    if let Some(file_start) = url.path.rfind('/') {
        let file = &url.path[file_start + 1..];
        push_unique_module_alias(&mut aliases, &anyos_std::format!("./{}", file));
        if url.path.contains("/chunks/") {
            push_unique_module_alias(&mut aliases, &anyos_std::format!("../chunks/{}", file));
            push_unique_module_alias(&mut aliases, &anyos_std::format!("./chunks/{}", file));
        }
        if url.path.contains("/entries/") {
            push_unique_module_alias(&mut aliases, &anyos_std::format!("../entries/{}", file));
            push_unique_module_alias(&mut aliases, &anyos_std::format!("./entries/{}", file));
        }
    }

    aliases
}

fn push_unique_module_alias(aliases: &mut Vec<String>, alias: &str) {
    if alias.is_empty() || aliases.iter().any(|existing| existing == alias) {
        return;
    }
    aliases.push(String::from(alias));
}

fn queue_modulepreload_dependencies(
    tab_index: usize,
    page_url: &http::Url,
    generation: u32,
) -> usize {
    let links = state()
        .tabs
        .get(tab_index)
        .and_then(|tab| tab.webview.dom())
        .map(libwebview::js::extract_modulepreload_links_from_dom)
        .unwrap_or_default();
    if links.is_empty() {
        return 0;
    }

    let st = state();
    if tab_index >= st.tabs.len() {
        return 0;
    }

    let mut queued = 0usize;
    for specifier in links {
        let url = http::resolve_url(page_url, &specifier);
        let key = module_url_key(&url);
        if !st.tabs[tab_index].modules.request(&key) {
            continue;
        }
        crate::surf_log!(
            "[surf] queuing modulepreload fetch: tab={} specifier={}",
            tab_index,
            specifier
        );
        net_worker::submit(net_worker::FetchRequest::ModuleScript {
            tab_index,
            specifier,
            url,
            generation,
        });
        queued += 1;
    }

    if queued > 0 {
        ensure_net_poll_timer();
    }
    queued
}

/// The addresses a module cannot run without.
fn static_imports(tab_index: usize, referrer: &http::Url, source: &str) -> Vec<String> {
    let st = state();
    let tab = &mut st.tabs[tab_index];
    let page = tab.current_url.as_ref().map(module_url_key).unwrap_or_default();
    libwebview::js::extract_module_specifiers(source).iter().filter_map(|specifier| {
        let mapped = tab.webview.mapped_module(&page, &module_url_key(referrer), specifier)?;
        Some(module_url_key(&http::resolve_url(referrer, &mapped)))
    }).collect()
}

fn queue_module_dependencies(
    tab_index: usize,
    referrer_url: &http::Url,
    source: &str,
    generation: u32,
) -> usize {
    let page_url = state()
        .tabs
        .get(tab_index)
        .and_then(|tab| tab.current_url.as_ref())
        .map(module_url_key)
        .unwrap_or_default();
    let current_page_id = crate::tab::cached_vike_page_id(tab_index);
    let specs = libwebview::js::extract_module_specifiers_for_page_with_page_id(
        source,
        &page_url,
        current_page_id.as_deref(),
    );
    if specs.is_empty() {
        return 0;
    }

    let st = state();
    if tab_index >= st.tabs.len() {
        return 0;
    }

    let mut queued = 0usize;
    for specifier in specs {
        let Some(mapped) = st.tabs[tab_index].webview.mapped_module(&page_url, &module_url_key(referrer_url), &specifier) else {
            continue;
        };
        let url = http::resolve_url(referrer_url, &mapped);
        let key = module_url_key(&url);
        if !st.tabs[tab_index].modules.request(&key) {
            continue;
        }
        crate::surf_log!(
            "[surf] queuing module fetch: tab={} specifier={} referrer={}://{}{}",
            tab_index,
            specifier,
            referrer_url.scheme,
            referrer_url.host,
            referrer_url.path
        );
        net_worker::submit(net_worker::FetchRequest::ModuleScript {
            tab_index,
            specifier,
            url,
            generation,
        });
        queued += 1;
    }

    if queued > 0 {
        ensure_net_poll_timer();
    }
    queued
}

fn handle_module_script_done(
    tab_index: usize,
    specifier: String,
    url: http::Url,
    body: Vec<u8>,
    headers: String,
    generation: u32,
) {
    let st = state();
    if tab_index >= st.tabs.len() {
        return;
    }
    if !st.tabs[tab_index].load_state.generation_matches(generation) {
        return;
    }
    let text = resources::decode_http_body(&body, &headers);
    if !text.is_empty() {
        register_module_source_aliases(tab_index, &specifier, &url, &text);
        queue_module_dependencies(tab_index, &url, &text, generation);
    }
    let imports = static_imports(tab_index, &url, &text);
    st.tabs[tab_index].modules.arrived(&module_url_key(&url), imports);
    log_tab_load_state(tab_index, "after_module_script_done");
    if tab_has_pending_script_kind(tab_index, false) && st.tabs[tab_index].ready_for_script_execution() {
        execute_pending_scripts(tab_index);
    }
}

fn handle_script_done(
    tab_index: usize,
    slot: usize,
    url: http::Url,
    body: Vec<u8>,
    headers: String,
    generation: u32,
) {
    let st = state();
    if tab_index >= st.tabs.len() {
        crate::surf_log!(
            "[surf] dropping ScriptDone: tab {} out of range (tabs={})",
            tab_index,
            st.tabs.len()
        );
        return;
    }
    if !st.tabs[tab_index].load_state.generation_matches(generation) {
        crate::surf_log!(
            "[surf] dropping ScriptDone: stale generation tab={} slot={} got={} expected={}",
            tab_index,
            slot,
            generation,
            st.tabs[tab_index].load_state.generation
        );
        return;
    }
    if slot >= st.tabs[tab_index].pending_scripts.len() {
        crate::surf_log!(
            "[surf] dropping ScriptDone: slot {} out of range (pending_len={})",
            slot,
            st.tabs[tab_index].pending_scripts.len()
        );
        return;
    }

    let failed = body == libwebview::js::FAILED_SCRIPT.as_bytes();
    let text = if failed { String::new() } else { resources::decode_http_body(&body, &headers) };
    st.tabs[tab_index].debugger.received(slot, &text);
    devtools::sources_updated(tab_index);
    let label = st.tabs[tab_index]
        .pending_script_labels
        .get(slot)
        .cloned()
        .unwrap_or_else(|| String::from("<unknown>"));
    if !text.is_empty() {
        register_module_source_aliases(tab_index, &label, &url, &text);
        queue_module_dependencies(tab_index, &url, &text, generation);
    }
    crate::surf_log!(
        "[surf] script [{}] fetched: {} bytes label={} pending_before={}",
        slot,
        text.len(),
        label,
        st.tabs[tab_index].load_state.pending_script_count
    );
    let mode = st.tabs[tab_index]
        .pending_script_modes
        .get(slot)
        .cloned()
        .unwrap_or(libwebview::js::ScriptMode::Blocking);
    if failed {
        st.tabs[tab_index].pending_scripts[slot] = Some(libwebview::js::FAILED_SCRIPT.into());
    } else if matches!(mode, libwebview::js::ScriptMode::Module) {
        let address = module_url_key(&url);
        let imports = static_imports(tab_index, &url, &text);
        let tab = &mut st.tabs[tab_index];
        tab.modules.arrived(&address, imports);
        tab.pending_scripts[slot] = Some(module_import_wrapper(&address));
        if let Some(name) = tab.script_modules.get_mut(slot) {
            *name = address;
        }
    } else {
        st.tabs[tab_index].pending_scripts[slot] = Some(text);
    }
    if let Some(awaited) = st.tabs[tab_index].awaited_scripts.get_mut(slot) {
        *awaited = false;
    }

    let mode = st.tabs[tab_index]
        .pending_script_modes
        .get(slot)
        .cloned()
        .unwrap_or(libwebview::js::ScriptMode::Blocking);
    if !matches!(mode, libwebview::js::ScriptMode::Async) {
        st.tabs[tab_index].load_state.on_script_finished();
    } else {
        let count = &mut st.tabs[tab_index].load_state.pending_async_count;
        *count = count.saturating_sub(1);
    }

    crate::surf_log!(
        "[surf] script [{}] stored: pending_after={} stylesheets_pending={} mode={}",
        slot,
        st.tabs[tab_index].load_state.pending_script_count,
        st.tabs[tab_index].load_state.pending_stylesheet_count,
        script_mode_name(mode.clone())
    );
    log_tab_load_state(tab_index, "after_script_done");

    if matches!(mode, libwebview::js::ScriptMode::Async) {
        crate::surf_log!(
            "[surf] async script [{}] buffered until blocking/defer gate opens",
            slot
        );
    }

    // Execute when the blocking stylesheet/script gate is open.
    if st.tabs[tab_index].ready_for_script_execution() {
        execute_pending_scripts(tab_index);
    }
}

/// Schedule pending scripts for a tab in document order.
///
/// Called when all external script fetches have completed (or immediately
/// if the page has only inline scripts). The actual execution is pumped in
/// small UI-timer slices so heavy pages do not block image/font completion
/// accounting and painting for many seconds.
fn execute_pending_scripts(tab_index: usize) {
    let st = state();
    if tab_index >= st.tabs.len() {
        return;
    }
    if !st.tabs[tab_index].ready_for_script_execution() {
        log_tab_load_state(tab_index, "execute_pending_scripts_blocked");
        return;
    }

    if !tab_has_pending_script_kind(tab_index, false) {
        st.tabs[tab_index].load_state.mark_interactive();
        log_tab_load_state(tab_index, "mark_interactive_no_blocking_scripts");
        execute_buffered_async_scripts(tab_index);
        pump_deferred_images_for_tab(tab_index);
        flush_deferred_resize_if_ready();
        return;
    }

    crate::surf_log!(
        "[surf] execute_pending_scripts: tab={} pending_slots={} scheduled",
        tab_index,
        st.tabs[tab_index].pending_scripts.len()
    );
    schedule_script_pump_for_tab(tab_index);
}

// ═══════════════════════════════════════════════════════════
// Entry point
// ═══════════════════════════════════════════════════════════

fn main() {
    crate::surf_log!("[surf] starting...");

    if !ui_lib::init() {
        crate::surf_log!("[surf] ERROR: failed to init libanyui");
        return;
    }
    i18n::init();

    if !libsvg_client::init() {
        crate::surf_log!("[surf] WARN: libsvg.so not available — SVG images disabled");
    }

    #[cfg(target_os = "none")]
    let mut paint_setup = libwebview::prepare_gpu_paint();

    // Load user settings and bookmarks from disk.
    let (surf_config, surf_bookmarks) = config::load();

    // Optional startup URL from the process argument string.
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw_args = anyos_std::process::args(&mut args_buf);
    let arg_url = raw_args.trim();
    let pending_start_url = if arg_url.is_empty() {
        if surf_config.homepage.is_empty() {
            None
        } else {
            Some(surf_config.homepage.clone())
        }
    } else {
        Some(address::of_argument(arg_url))
    };

    // ── Window ──────────────────────────────────────────────────────────────
    let win = ui_lib::Window::new(i18n::t("Surf"), -1, -1, 900, 700);
    let tc = ui_lib::theme::colors();

    // ── Toolbar (DOCK_TOP, 40 px) ────────────────────────────────────────────
    let toolbar = ui_lib::View::new();
    toolbar.set_dock(ui_lib::DOCK_TOP);
    toolbar.set_size(0, 40);
    toolbar.set_color(tc.toolbar_bg);
    toolbar.set_padding(8, 6, 8, 6);
    win.add(&toolbar);

    // Keep an eight-pixel gap around the address field on either side.
    let button = |group: &ui_lib::View, x: i32, label: &str| {
        let btn = ui_lib::IconButton::new("");
        btn.set_position(x, 0);
        btn.set_size(32, 28);
        btn.set_flat_style(true);
        btn.set_tooltip(i18n::t(label));
        group.add(&btn);
        btn
    };
    let nav_group = ui_lib::View::new();
    nav_group.set_dock(ui_lib::DOCK_LEFT);
    nav_group.set_size(112, 28);
    toolbar.add(&nav_group);
    let btn_back = button(&nav_group, 0, "Back");
    let btn_forward = button(&nav_group, 36, "Forward");
    let btn_reload = button(&nav_group, 72, "Reload");

    let actions = ui_lib::View::new();
    actions.set_dock(ui_lib::DOCK_RIGHT);
    actions.set_size(76, 28);
    toolbar.add(&actions);
    // Appears with the first download, left of the bookmarks.
    let btn_downloads = button(&actions, 8, "Downloads");
    btn_downloads.set_visible(false);
    let downloads_bar = ui_lib::ProgressBar::new(0);
    downloads_bar.set_position(13, 25);
    downloads_bar.set_size(22, 3);
    downloads_bar.set_visible(false);
    actions.add(&downloads_bar);
    let btn_bookmarks = button(&actions, 8, "Bookmarks");
    let btn_menu = button(&actions, 44, "Menu");

    // URL field (DOCK_FILL — takes all remaining width).
    let url_field = ui_lib::TextField::new();
    url_field.set_dock(ui_lib::DOCK_FILL);
    if surf_config.homepage.is_empty() {
        url_field.set_placeholder(i18n::t("Search or enter address"));
    } else {
        url_field.set_placeholder(&surf_config.homepage);
    }
    toolbar.add(&url_field);

    // Line that shows loading (DOCK_TOP, 3px, below toolbar).
    let load_line = ui_lib::View::new();
    load_line.set_dock(ui_lib::DOCK_TOP);
    load_line.set_size(0, 3);
    load_line.set_color(tc.toolbar_bg);
    win.add(&load_line);

    // Hamburger context menu.
    let menu_items = anyos_std::format!(
        "{}|{}|-|{}|{}|-|{}|{}|-|{}|{}",
        i18n::t("New Tab"),
        i18n::t("Close Tab"),
        i18n::t("Bookmarks"),
        i18n::t("Fullscreen"),
        i18n::t("Settings"),
        i18n::t("Developer Tools"),
        i18n::t("About Surf"),
        i18n::t("Quit"),
    );
    let hamburger_menu = ui_lib::ContextMenu::new(&menu_items);
    btn_menu.set_context_menu(&hamburger_menu);

    // ── Tab bar (DOCK_TOP, 30 px) ────────────────────────────────────────────
    let tab_bar_view = ui_lib::TabBar::new(i18n::t("New Tab"));
    tab_bar_view.set_dock(ui_lib::DOCK_TOP);
    tab_bar_view.set_size(0, 30);
    win.add(&tab_bar_view);

    // ── DevTools window (Inspector / Console / Network / …) ────────────────
    let devtools = devtools::build();

    // ── Status bar (DOCK_BOTTOM, 24 px) ─────────────────────────────────────
    let status_label = ui_lib::Label::new(i18n::t("Ready"));
    status_label.set_dock(ui_lib::DOCK_BOTTOM);
    status_label.set_size(0, 24);
    status_label.set_color(tc.toolbar_bg);
    status_label.set_text_color(tc.text_secondary);
    status_label.set_font_size(12);
    status_label.set_padding(8, 4, 0, 0);
    win.add(&status_label);

    // ── Content area (DOCK_FILL) ─────────────────────────────────────────────
    let content_view = ui_lib::View::new();
    content_view.set_dock(ui_lib::DOCK_FILL);
    content_view.set_color(tc.window_bg);
    devtools.workspace.add(&content_view);
    win.add(&devtools.workspace);

    // ── Initial tab ──────────────────────────────────────────────────────────
    let mut initial_tab = tab::TabState::new();
    initial_tab
        .webview
        .set_link_callback(callbacks::on_link_click, 0);
    initial_tab
        .webview
        .set_submit_callback(callbacks::on_form_submit, 0);
    content_view.add(initial_tab.webview.scroll_view());
    initial_tab
        .webview
        .scroll_view()
        .set_dock(ui_lib::DOCK_FILL);
    initial_tab.webview.scroll_view().on_scroll(|_| {
        mark_scroll_activity();
    });

    unsafe {
        STATE = Some(AppState {
            win,
            fullscreen: false,
            video_fullscreen_request: None,
            toolbar,
            nav_group,
            actions,
            btn_bookmarks,
            btn_downloads,
            downloads_bar,
            nav_states: None,
            btn_back,
            btn_forward,
            btn_reload,
            btn_menu,
            url_field,
            url_shown: String::new(),
            load_line,
            tab_bar_view,
            content_view,
            status_label,
            devtools,
            tabs: vec![initial_tab],
            active_tab: 0,
            cookies: cookie_file::open(),
            conn_pool: http::ConnPool::new(),
            sockets: Vec::new(),
            event_streams: Vec::new(),
            event_stream_timer: 0,
            socket_timer: 0,
            anim_timer: 0,
            net_poll_timer: 0,
            place_timer: 0,
            workers: Vec::new(),
            worker_cleanup_timer: 0,
            script_pump_timer: 0,
            js_runtime_timer: 0,
            js_worker_poll_timer: 0,
            start_nav_timer: 0,
            js_runtime_due_ms: 0,
            render_dirty: [RenderWork::None; 16],
            scroll_render_pending: false,
            last_scroll_input_ms: 0,
            last_visual_tick_ms: 0,
            last_idle_tile_prerender_ms: 0,
            relayout_timer: 0,
            relayout_due_ms: 0,
            resize_timer: 0,
            deferred_resize_pending: false,
            theme_timer: 0,
            last_theme_light: ui_lib::theme::is_light(),
            config: surf_config,
            bookmarks: surf_bookmarks,
            pending_start_url,
        });
    }

    ui::apply_theme();
    ui::color_empty_tabs();
    ui::ensure_theme_timer();

    // Initialize background network worker queues.
    net_worker::init();
    js_worker::init();

    // ── Menu bar ──
    let mut mb = ui_lib::MenuBarBuilder::new()
        .menu(i18n::t("File"))
        .item(1, i18n::t("New Tab"), 0)
        .item(2, i18n::t("Close Tab"), 0)
        .separator()
        .item(3, i18n::t("Quit"), 0)
        .end_menu()
        .menu(i18n::t("Bookmarks"))
        .item(10, i18n::t("Add Bookmark"), 0)
        .item(11, i18n::t("Bookmarks"), 0)
        .end_menu()
        .menu(i18n::t("View"))
        .item(20, i18n::t("Reload"), 0)
        .item(22, i18n::t("Fullscreen"), 0)
        .separator()
        .item(21, "DevTools  ·  F12", 0)
        .end_menu()
        .menu(i18n::t("Navigate"))
        .item(30, i18n::t("Back"), 0)
        .item(31, i18n::t("Forward"), 0)
        .end_menu();
    let menu_data = mb.build();
    let menu = ui_lib::MenuBar::set(win.id(), menu_data);
    menu.on_item(|e| {
        match e.item_id {
            1 => ui::add_tab(),
            2 => {
                let st = state();
                ui::close_tab(st.active_tab);
            }
            3 => downloads::quit(),
            10 => bookmarks::add_current_page(),
            11 => bookmarks::open_bookmark_manager(),
            22 => media::fullscreen::toggle(),
            20 => tab::reload(),
            21 => ui::toggle_devtools(),
            30 => tab::go_back(),
            31 => tab::go_forward(),
            _ => {}
        }
    });

    // ── Button callbacks ─────────────────────────────────────────────────────
    let st = state();
    st.btn_back.on_click(|_| {
        tab::go_back();
    });
    st.btn_forward.on_click(|_| {
        tab::go_forward();
    });
    st.btn_reload.on_click(|_| {
        tab::reload();
    });

    st.btn_downloads.on_click(|_| downloads::toggle_panel());
    st.btn_bookmarks.on_click(|_| bookmarks::open_bookmark_manager());

    // Hamburger menu button: open popup on left-click.
    st.btn_menu.on_click(|_| {
        let st = state();
        st.btn_menu.open_popup();
    });

    // Hamburger menu item handler.
    hamburger_menu.on_item_click(|e| {
        match e.index {
            0 => ui::add_tab(), // New Tab
            1 => {
                let st = state();
                ui::close_tab(st.active_tab);
            } // Close Tab
            3 => bookmarks::open_bookmark_manager(),
            4 => media::fullscreen::toggle(),
            6 => settings::open_settings(),
            7 => ui::toggle_devtools(),
            9 => ui_lib::show_about(),
            10 => downloads::quit(),
            _ => {}
        }
    });

    address_field::select_on_first_click(&st.url_field);

    // URL field: navigate on Enter.
    st.url_field.on_submit(|e| {
        let mut buf = [0u8; 2048];
        let len = ui_lib::Control::from_id(e.id).get_text(&mut buf);
        if len > 0 {
            if let Ok(url_str) = core::str::from_utf8(&buf[..len as usize]) {
                tab::open_typed(url_str);
            }
        }
    });

    // Tab bar: switch tabs when the active segment changes.
    tab_bar_view.on_new_tab(ui::add_tab);
    tab_bar_view.on_tab_close(|e| ui::close_tab(e.index as usize));
    tab_bar_view.on_active_changed(|e| {
        ui::switch_tab(e.index as usize);
    });

    win.on_focus(|_| downloads::set_behind(false));
    win.on_blur(|_| downloads::set_behind(true));
    win.on_close_request(|_| {
        downloads::quit();
    });

    // ── DevTools wiring ─────────────────────────────────────────────────────
    {
        let st = state();
        // Inspector: refresh styles when the user picks a node in the tree.
        st.devtools.dom_tree.on_selection_changed(|_| {
            devtools::show_selected_node_styles();
        });
        // Console: Enter in the input field evaluates the expression.
        st.devtools.console_input.on_submit(|_| {
            devtools::eval_console_input();
        });
        // Tab bar: switch which panel is visible AND toggle picker mode.
        // libanyui exposes only one on_change per control, so the panel
        // switching has to live inside the same callback.
        st.devtools.tab_bar.on_active_changed(|e| {
            devtools::switch_panel(e.index);
        });
        // Network panel: clear / pause / search / kind filters.
        st.devtools.net_clear_btn.on_click(|_| {
            devtools::clear_network();
        });
        st.devtools.net_pause_btn.on_click(|_| {
            devtools::toggle_pause();
        });
        st.devtools.net_search.on_text_changed(|_| {
            devtools::refresh_network();
        });
        let kinds = st.devtools.net_filter_btns.len();
        for i in 0..kinds {
            let id = st.devtools.net_filter_btns[i].0.clone();
            st.devtools.net_filter_btns[i].1.on_click(move |_| {
                devtools::set_kind_filter(&id);
            });
        }
    }

    // Keyboard shortcuts.
    win.on_fullscreen_enter(|_| media::fullscreen::changed(true));
    win.on_fullscreen_exit(|_| media::fullscreen::changed(false));
    win.on_key_down(|e| {
        let ctrl = e.ctrl();
        let shift = e.shift();
        let key = keyboard::shortcut(&e);

        if devtools::debug_key(key) {
            return;
        } else if keyboard::history_shortcut(&e) {
            if key == ui_lib::KEY_LEFT {
                tab::go_back();
            } else {
                tab::go_forward();
            }
        } else if key == ui_lib::KEY_F11 {
            media::fullscreen::toggle();
        } else if state().fullscreen && key == ui_lib::KEY_ESCAPE {
            state().win.exit_fullscreen();
        } else if state().fullscreen && key == b' ' as u32 && !ctrl {
            media::fullscreen::pause_or_resume();
        } else if ctrl && key == b'T' as u32 {
            ui::add_tab();
        } else if ctrl && key == b'W' as u32 {
            let st = state();
            ui::close_tab(st.active_tab);
        } else if ctrl && key == b'L' as u32 {
            let st = state();
            st.url_field.focus();
            st.url_field.select_all();
        } else if ctrl && key == b'R' as u32 {
            tab::reload();
        } else if ctrl && shift && key == b'J' as u32 {
            devtools::open_console();
        } else if key == ui_lib::KEY_F12 {
            devtools::toggle();
        } else if ctrl && shift && key == b'I' as u32 {
            // Ctrl+Shift+I — also toggle DevTools (Chrome/Firefox shortcut).
            ui::toggle_devtools();
        } else if ctrl && key == b'D' as u32 {
            // Ctrl+D — quick-add current page to bookmarks.
            bookmarks::add_current_page();
        } else if ctrl && key == b'B' as u32 {
            // Ctrl+B — open bookmark manager.
            bookmarks::open_bookmark_manager();
        }
    });

    win.on_click(|_| {});

    // Viewport resize: re-layout the active tab's webview.
    win.on_resize(|_| {
        schedule_active_webview_resize(50);
    });

    // Start the CSS animation tick timer.
    start_anim_timer();

    // One-shot timer: after the first layout pass, resize the WebView to the
    // actual content_view dimensions (dock sizes aren't computed until run()),
    // then start the initial navigation so CSS media queries and early JS see
    // the same viewport that surf-host starts with.
    schedule_active_webview_resize(50);
    state().start_nav_timer = ui_lib::set_timer(75, run_pending_start_navigation);

    // Reclaim the setup stack if the driver is ready. Never wait for a GPU
    // on startup. A late worker can finish while the first page uses the CPU.
    #[cfg(target_os = "none")]
    if let Some(worker) = paint_setup.as_mut() {
        let _ = worker.try_join();
    }
    crate::surf_log!("[surf] entering event loop");
    ui_lib::run();
    cookie_file::finish();
    anyos_std::process::exit(0);
}
