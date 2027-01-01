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
    anyos_std::println!("[surf +{}ms @{}ms] {}", elapsed_ms, now_ms, log_privacy::clean(&message));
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
mod log_privacy;
mod address_field;
mod bookmarks;
mod downloads;
mod plain_document;
mod callbacks;
mod pointer;
mod image_priority;
mod image_size;
mod keyboard;
mod key_batch;
mod load_bar;
mod load_progress;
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
mod problems;
mod rendering;
mod resources;
mod results;
mod svg_sprites;
mod settings;
mod start_page;
mod suggestions;
mod script_order;
mod printing;
mod script_run;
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
mod other_browser;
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
use rendering::*;
use results::*;
use script_run::*;
use ui_lib::Widget;

const SCROLL_INTERACTION_GRACE_MS: u32 = 160;
const MAX_DEFERRED_IMAGE_INFLIGHT: usize = 12;
// A full background queue must not block a newly exposed viewport.
// The visible workers have a separate queue and can start these immediately.
const VISIBLE_IMAGE_RESERVE: usize = 4;
const DEFERRED_IMAGE_BATCH_SIZE: usize = 6;
const VIEWPORT_DEFERRED_IMAGE_BATCH_SIZE: usize = 8;
const IMAGE_RESULT_BACKLOG_DEFER_THRESHOLD: usize = 8;
const IDLE_TILE_PRERENDER_MIN_DELAY_MS: u32 = 32;
const NET_POLL_INTERVAL_MS: u32 = 250;
const NET_STALE_WAIT_EMPTY_POLLS: u32 = 20;

fn debug_text_fingerprint(text: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for &b in text.as_bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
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
        "[surf] state: tab={} reason={} phase={} loading={} pending_css={} pending_script={} pending_module={} deferred_images={} inflight_images={} ready_for_scripts={} early_images={}",
        tab_index,
        reason,
        phase_name(tab.load_state.phase),
        tab.is_loading,
        tab.load_state.pending_stylesheet_count,
        tab.load_state.pending_script_count,
        tab.modules.loading(),
        tab.deferred_images.len(),
        tab.deferred_images_inflight.len(),
        tab.ready_for_script_execution(),
        tab.early_images_inflight.len()
    );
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
    nav_states: Option<[bool; 5]>,
    menu_bar: Option<ui_lib::MenuBar>,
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
    tab_bar_view: ui_lib::TabBar,
    /// Room above the page for the bar that offers another browser.
    other_browser_place: ui_lib::View,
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
    /// Looks after the pages that load, 0 while there are none.
    load_timer: u32,
    /// Last observed compositor theme state.
    last_theme_light: bool,
    /// User settings (homepage, etc.).
    config: config::SurfConfig,
    /// Bookmark store (hierarchical folders and bookmarks).
    bookmarks: config::BookmarkStore,
    /// Startup URL delayed until the first dock layout has produced a real
    /// content viewport.
    pending_start_url: Option<String>,
    /// That address comes from the command line and not from the settings.
    start_url_given: bool,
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
        resources::refresh_animated_drawings(active_tab);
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
        MAX_DEFERRED_IMAGE_INFLIGHT.saturating_sub(tab.deferred_images_inflight.len())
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
        let inflight = st.tabs[tab_index].deferred_images_inflight.len();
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
    refresh_density_images(tab_index);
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
                if crate::callbacks::submit_form(tab_index, form_node_id) {
                    return;
                }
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
    let previous = tab.history_position();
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
        tab.update_history(&change.url, change.replace);
        tab.current_url = Some(url);
        tab.url_text = libwebview::url_privacy::display_url(&change.url);
    }
    if left || previous != tab.history_position() {
        tab.show_place(false);
    }
    if index == st.active_tab {
        let text = tab.url_text.clone();
        ui::follow_address(&text);
        ui::update_status();
    }
    ui::update_tab_labels();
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
        if st.start_url_given {
            other_browser::given(st.active_tab, &url);
        }
        crate::surf_log!("[surf] startup navigation after initial viewport resize");
        tab::navigate(&url);
    } else {
        start_page::update();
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

/// Ensure the network poll timer is running. Called when new fetches are submitted.
pub(crate) fn ensure_net_poll_timer() {
    if !network_work_pending() {
        return;
    }
    start_net_poll_timer();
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
    problems::init();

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
        if !surf_config.homepage.is_empty() {
            Some(surf_config.homepage.clone())
        } else if surf_bookmarks.roots.is_empty() && start_page::unused() {
            Some(String::from(start_page::WELCOME))
        } else {
            None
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

    // Hamburger context menu.
    let menu_items = anyos_std::format!(
        "{}|{}|-|{}|{}|{}|-|{}|{}|-|{}|{}",
        i18n::t("New Tab"),
        i18n::t("Close Tab"),
        i18n::t("Bookmarks"),
        i18n::t("Fullscreen"),
        i18n::t("Open in another browser"),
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

    let other_browser_place = ui_lib::View::new();
    other_browser_place.set_dock(ui_lib::DOCK_TOP);
    other_browser_place.set_size(0, other_browser::HEIGHT);
    other_browser_place.set_visible(false);
    win.add(&other_browser_place);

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
            menu_bar: None,
            btn_back,
            btn_forward,
            btn_reload,
            btn_menu,
            url_field,
            url_shown: String::new(),
            tab_bar_view,
            other_browser_place,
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
            load_timer: 0,
            last_theme_light: ui_lib::theme::is_light(),
            config: surf_config,
            bookmarks: surf_bookmarks,
            pending_start_url,
            start_url_given: !arg_url.is_empty(),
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
        .item(5, i18n::t("Open in another browser"), 0)
        .separator()
        .item_with_icon(printing::MENU_PRINT,
            &alloc::format!("{}\t{}+P", i18n::t("Print…"), i18n::t("Ctrl")),
            ui_lib::MENU_FLAG_DISABLED, "printer")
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
            5 => other_browser::open_current(),
            printing::MENU_PRINT => printing::current(),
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
    st.menu_bar = Some(menu);
    st.btn_back.on_click(|_| {
        tab::go_back();
    });
    st.btn_forward.on_click(|_| {
        tab::go_forward();
    });
    st.btn_reload.on_click(|_| {
        if !tab::stop_navigation() { tab::reload(); }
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
            5 => other_browser::open_current(),
            7 => settings::open_settings(),
            8 => ui::toggle_devtools(),
            10 => ui_lib::show_about(),
            11 => downloads::quit(),
            _ => {}
        }
    });

    address_field::select_on_first_click(&st.url_field);

    // URL field: navigate on Enter.
    suggestions::init(&st.win, &st.url_field);
    st.url_field.on_submit(|e| {
        if suggestions::submit() {
            return;
        }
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

    win.on_focus(|_| {
        downloads::set_behind(false);
        other_browser::look_again();
    });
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

        if !ctrl && suggestions::key(key) || devtools::debug_key(key) {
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
        } else if key == ui_lib::KEY_ESCAPE && !ctrl && tab::stop_navigation() {
            return;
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
        } else if keyboard::print_shortcut(&e) {
            printing::current();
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
