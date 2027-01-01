// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Background network worker thread for the Surf browser.
//!
//! Moves all blocking HTTP fetches (navigation, CSS, images) off the
//! UI thread onto a dedicated worker.  Communication uses static shared
//! state guarded by `AtomicBool` spinlocks since `Thread::spawn` only
//! accepts `fn()` (not closures).

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use libanyui_client as ui_lib;

use crate::mailboxes::Mailboxes;
use crate::page_numbers::PAGES;
use crate::http::{self, ConnPool, CookieJar, FetchError, Url};
use crate::not_opened::{Cause, Refusal};

macro_rules! surf_net_log {
    ($($arg:tt)*) => {
        anyos_std::println!(
            "[surf-net {:>8}ms] {}",
            anyos_std::sys::uptime_ms(),
            $crate::log_privacy::clean(&alloc::format!($($arg)*))
        )
    };
}

mod cache;
mod frames;
mod messages;
mod pages;
mod resources;

pub(crate) use cache::{current_unix_secs, disk_cache_put};
pub(crate) use frames::FrameScripts;
pub(crate) use messages::*;
pub(crate) use resources::from_other_origin;
use messages::QueuedFetchRequest;
use cache::*;
use pages::fetch_error_msg;
use resources::decode_image_in_worker;

// ═══════════════════════════════════════════════════════════
// Shared state + spinlock
// ═══════════════════════════════════════════════════════════

static REQUEST_LOCK_CRITICAL: AtomicBool = AtomicBool::new(false);
static REQUEST_LOCK_TLS: AtomicBool = AtomicBool::new(false);
static REQUEST_LOCK_SCRIPT: AtomicBool = AtomicBool::new(false);
static REQUEST_LOCK_FONT: AtomicBool = AtomicBool::new(false);
static REQUEST_LOCK_VISIBLE: AtomicBool = AtomicBool::new(false);
static REQUEST_LOCK_BACKGROUND: AtomicBool = AtomicBool::new(false);
static RESULT_LOCK: AtomicBool = AtomicBool::new(false);
static CACHE_LOCK: AtomicBool = AtomicBool::new(false);
static HOST_LIMIT_LOCK: AtomicBool = AtomicBool::new(false);
const MAX_CONNECTIONS_PER_HOST: u32 = 8;
const CRITICAL_WORKER_LANES: u32 = 4;
const TLS_WORKER_LANES: u32 = 8;
const SCRIPT_WORKER_LANES: u32 = 8;
const FONT_WORKER_LANES: u32 = 4;
const VISIBLE_WORKER_LANES: u32 = 4;
const BACKGROUND_WORKER_LANES: u32 = 8;
const DEFAULT_WORKER_STACK_BYTES: usize = 256 * 1024;
const RENDER_WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;

static mut REQUEST_QUEUE_CRITICAL: Option<Vec<QueuedFetchRequest>> = None;
static mut REQUEST_QUEUE_TLS: Option<Vec<QueuedFetchRequest>> = None;
static mut REQUEST_QUEUE_SCRIPT: Option<Vec<QueuedFetchRequest>> = None;
static mut REQUEST_QUEUE_FONT: Option<Vec<QueuedFetchRequest>> = None;
static mut REQUEST_QUEUE_VISIBLE: Option<Vec<QueuedFetchRequest>> = None;
static mut REQUEST_QUEUE_BACKGROUND: Option<Vec<QueuedFetchRequest>> = None;
static mut RESULT_MAILBOXES: Mailboxes<FetchResult> = Mailboxes::new();
static mut SUBRESOURCE_CACHE: Option<SubResourceCache> = None;
static mut HOST_ACTIVE_COUNTS: Option<Vec<HostActiveCount>> = None;

struct HostActiveCount {
    host: String,
    count: u32,
}

/// Active worker counts per class.
static WORKER_ACTIVE_CRITICAL: AtomicU32 = AtomicU32::new(0);
static WORKER_ACTIVE_TLS: AtomicU32 = AtomicU32::new(0);
static WORKER_ACTIVE_SCRIPT: AtomicU32 = AtomicU32::new(0);
static WORKER_ACTIVE_FONT: AtomicU32 = AtomicU32::new(0);
static WORKER_ACTIVE_VISIBLE: AtomicU32 = AtomicU32::new(0);
static WORKER_ACTIVE_BACKGROUND: AtomicU32 = AtomicU32::new(0);
/// Requests currently being processed after they have been dequeued.
static REQUESTS_IN_FLIGHT: AtomicU32 = AtomicU32::new(0);
static RESULT_NOTIFY_PENDING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Eq)]
enum WorkerClass {
    Critical,
    Tls,
    Script,
    Font,
    Visible,
    Background,
}

/// Acquire a spinlock. Spins with hint to avoid wasting CPU.
fn acquire(lock: &AtomicBool) {
    loop {
        if lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            return;
        }
        core::hint::spin_loop();
    }
}

/// Release a spinlock.
fn release(lock: &AtomicBool) {
    lock.store(false, Ordering::Release);
}

fn worker_label(class: WorkerClass) -> &'static str {
    match class {
        WorkerClass::Critical => "critical",
        WorkerClass::Tls => "tls",
        WorkerClass::Script => "script",
        WorkerClass::Font => "font",
        WorkerClass::Visible => "visible",
        WorkerClass::Background => "background",
    }
}

fn request_lock(class: WorkerClass) -> &'static AtomicBool {
    match class {
        WorkerClass::Critical => &REQUEST_LOCK_CRITICAL,
        WorkerClass::Tls => &REQUEST_LOCK_TLS,
        WorkerClass::Script => &REQUEST_LOCK_SCRIPT,
        WorkerClass::Font => &REQUEST_LOCK_FONT,
        WorkerClass::Visible => &REQUEST_LOCK_VISIBLE,
        WorkerClass::Background => &REQUEST_LOCK_BACKGROUND,
    }
}

fn worker_active_count(class: WorkerClass) -> &'static AtomicU32 {
    match class {
        WorkerClass::Critical => &WORKER_ACTIVE_CRITICAL,
        WorkerClass::Tls => &WORKER_ACTIVE_TLS,
        WorkerClass::Script => &WORKER_ACTIVE_SCRIPT,
        WorkerClass::Font => &WORKER_ACTIVE_FONT,
        WorkerClass::Visible => &WORKER_ACTIVE_VISIBLE,
        WorkerClass::Background => &WORKER_ACTIVE_BACKGROUND,
    }
}

fn worker_lane_target(class: WorkerClass) -> u32 {
    match class {
        WorkerClass::Critical => CRITICAL_WORKER_LANES,
        WorkerClass::Tls => TLS_WORKER_LANES,
        WorkerClass::Script => SCRIPT_WORKER_LANES,
        WorkerClass::Font => FONT_WORKER_LANES,
        WorkerClass::Visible => VISIBLE_WORKER_LANES,
        WorkerClass::Background => BACKGROUND_WORKER_LANES,
    }
}

fn worker_stack_bytes(class: WorkerClass) -> usize {
    match class {
        WorkerClass::Visible => RENDER_WORKER_STACK_BYTES,
        _ => DEFAULT_WORKER_STACK_BYTES,
    }
}

unsafe fn request_queue_mut(class: WorkerClass) -> Option<&'static mut Vec<QueuedFetchRequest>> {
    match class {
        WorkerClass::Critical => REQUEST_QUEUE_CRITICAL.as_mut(),
        WorkerClass::Tls => REQUEST_QUEUE_TLS.as_mut(),
        WorkerClass::Script => REQUEST_QUEUE_SCRIPT.as_mut(),
        WorkerClass::Font => REQUEST_QUEUE_FONT.as_mut(),
        WorkerClass::Visible => REQUEST_QUEUE_VISIBLE.as_mut(),
        WorkerClass::Background => REQUEST_QUEUE_BACKGROUND.as_mut(),
    }
}

unsafe fn request_queue_ref(class: WorkerClass) -> Option<&'static Vec<QueuedFetchRequest>> {
    match class {
        WorkerClass::Critical => REQUEST_QUEUE_CRITICAL.as_ref(),
        WorkerClass::Tls => REQUEST_QUEUE_TLS.as_ref(),
        WorkerClass::Script => REQUEST_QUEUE_SCRIPT.as_ref(),
        WorkerClass::Font => REQUEST_QUEUE_FONT.as_ref(),
        WorkerClass::Visible => REQUEST_QUEUE_VISIBLE.as_ref(),
        WorkerClass::Background => REQUEST_QUEUE_BACKGROUND.as_ref(),
    }
}

fn queued_request_count(class: WorkerClass) -> u32 {
    let lock = request_lock(class);
    acquire(lock);
    let count = unsafe {
        request_queue_ref(class)
            .map(|q| q.len().min(u32::MAX as usize) as u32)
            .unwrap_or(0)
    };
    release(lock);
    count
}

fn request_worker_class(req: &FetchRequest) -> WorkerClass {
    match req {
        FetchRequest::Xhr { .. } => WorkerClass::Script,
        FetchRequest::Navigate { .. }
        | FetchRequest::NavigatePost { .. }
        | FetchRequest::Css { .. } => WorkerClass::Critical,
        FetchRequest::Script { .. } | FetchRequest::ModuleScript { .. } => WorkerClass::Script,
        FetchRequest::Font { .. } => WorkerClass::Font,
        FetchRequest::Video { .. } | FetchRequest::IframeSnapshot { .. } => WorkerClass::Visible,
        FetchRequest::Image { priority, .. } => match priority {
            ImagePriority::Viewport => WorkerClass::Visible,
            ImagePriority::Deferred => WorkerClass::Background,
        },
    }
}

pub(crate) fn requests_in_flight() -> bool {
    REQUESTS_IN_FLIGHT.load(Ordering::SeqCst) != 0
}

fn ensure_worker(class: WorkerClass) {
    crate::disk_writer::ensure();
    let target = worker_lane_target(class);
    let active = worker_active_count(class);
    let pending = queued_request_count(class);
    let wanted = active
        .load(Ordering::Relaxed)
        .saturating_add(pending)
        .min(target);
    if wanted == 0 {
        return;
    }

    loop {
        let reserved = active.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |current| {
            if current < wanted {
                Some(current + 1)
            } else {
                None
            }
        });
        if reserved.is_err() {
            return;
        }

        let (entry, thread_name): (fn(), &str) = match class {
            WorkerClass::Critical => (worker_entry_critical, "surf-net-crit"),
            WorkerClass::Tls => (worker_entry_tls, "surf-net-tls"),
            WorkerClass::Script => (worker_entry_script, "surf-net-script"),
            WorkerClass::Font => (worker_entry_font, "surf-net-font"),
            WorkerClass::Visible => (worker_entry_visible, "surf-net-vis"),
            WorkerClass::Background => (worker_entry_background, "surf-net-bg"),
        };
        let stack_bytes = worker_stack_bytes(class);
        match anyos_std::process::Thread::spawn_with_stack(entry, stack_bytes, thread_name) {
            Ok(handle) => {
                crate::track_worker(handle, stack_bytes);
                surf_net_log!(
                    "{} worker thread started ({}/{}, stack={} bytes)",
                    worker_label(class),
                    active.load(Ordering::Relaxed),
                    target,
                    stack_bytes
                );
            }
            Err(_) => {
                // A failed first spawn otherwise leaves XHR polling a job
                // forever. Dropping queued jobs wakes their error handlers.
                let lock = request_lock(class);
                acquire(lock);
                if active.fetch_sub(1, Ordering::SeqCst) == 1 && class == WorkerClass::Script {
                    unsafe {
                        if let Some(q) = request_queue_mut(class) {
                            q.retain(|entry| !matches!(&entry.req, FetchRequest::Xhr { .. }));
                        }
                    }
                }
                release(lock);
                surf_net_log!(
                    "ERROR: failed to spawn {} worker thread",
                    worker_label(class)
                );
                return;
            }
        }
    }
}

// ═══════════════════════════════════════════════════════════
// Public API (called from UI thread)
// ═══════════════════════════════════════════════════════════

/// Initialize the shared queues. Must be called once from the UI thread
/// before any requests are submitted.
pub(crate) fn init() {
    unsafe {
        REQUEST_QUEUE_CRITICAL = Some(Vec::new());
        REQUEST_QUEUE_TLS = Some(Vec::new());
        REQUEST_QUEUE_SCRIPT = Some(Vec::new());
        REQUEST_QUEUE_FONT = Some(Vec::new());
        REQUEST_QUEUE_VISIBLE = Some(Vec::new());
        REQUEST_QUEUE_BACKGROUND = Some(Vec::new());
        SUBRESOURCE_CACHE = Some(SubResourceCache::new());
        HOST_ACTIVE_COUNTS = Some(Vec::new());
    }
}

extern "C" fn result_ready_cb(_userdata: u64) {
    RESULT_NOTIFY_PENDING.store(false, Ordering::Release);
    crate::handle_net_worker_results_ready();
}

/// Let the next result wake the UI thread again, even if a wake-up was lost
/// in a full queue.
pub(crate) fn rearm_notification() {
    RESULT_NOTIFY_PENDING.store(false, Ordering::Release);
}

fn notify_result_ready() {
    if RESULT_NOTIFY_PENDING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
        .is_ok()
    {
        ui_lib::marshal_dispatch(result_ready_cb, 0);
    }
}

// A JS worker retires after 500 ms. Children spawned from it would be
// killed on exit, leaking host slots and stranding script fetches. Keep
// thread creation and track_worker bookkeeping on the owning UI thread.
static XHR_WAKE_PENDING: AtomicBool = AtomicBool::new(false);

extern "C" fn ensure_xhr_workers(_userdata: u64) {
    XHR_WAKE_PENDING.store(false, Ordering::Release);
    ensure_worker(WorkerClass::Script);
}

/// Enqueue a validated request from the document worker.
pub(crate) fn submit_xhr(job: libwebview::js::XhrJob) {
    if let Ok(url) = http::parse_url(job.url()) {
        surf_net_log!("page request: {}{}", url.host, url.path.split('?').next().unwrap_or(""));
        submit(FetchRequest::Xhr { url, job });
    }
}

/// Submit a request to the worker queue.
pub(crate) fn submit(req: FetchRequest) {
    let submitted_ms = anyos_std::sys::uptime_ms();
    let from_xhr = matches!(&req, FetchRequest::Xhr { .. });
    let request_id = record_started(&req);
    let class = request_worker_class(&req);
    let referrer = request_referrer(&req);
    let lock = request_lock(class);
    acquire(lock);
    unsafe {
        if let Some(q) = request_queue_mut(class) {
            if from_xhr && q.len() >= 4096 {
                q.retain(|entry| !matches!(&entry.req, FetchRequest::Xhr { job, .. } if !job.is_live()));
                if q.len() >= 4096 {
                    release(lock);
                    return;
                }
            }
            q.push(QueuedFetchRequest {
                req,
                request_id,
                submitted_ms,
                referrer,
            });
        }
    }
    release(lock);
    if from_xhr {
        if !XHR_WAKE_PENDING.swap(true, Ordering::AcqRel) {
            ui_lib::marshal_dispatch(ensure_xhr_workers, 0);
        }
    } else {
        ensure_worker(class);
    }
}

/// The document a resource belongs to (UI thread). Scripts bring their own,
/// and a navigation starts from the address bar.
fn request_referrer(req: &FetchRequest) -> libwebview::js::Referrer {
    let (tab_index, source) = match req {
        FetchRequest::Xhr { .. } | FetchRequest::Navigate { .. } | FetchRequest::NavigatePost { .. } => {
            return Default::default();
        }
        FetchRequest::Css { tab_index, href, .. } => (tab_index, Some(href)),
        FetchRequest::Image { tab_index, src, .. }
        | FetchRequest::Video { tab_index, src, .. }
        | FetchRequest::Script { tab_index, src, .. } => (tab_index, Some(src)),
        FetchRequest::IframeSnapshot { tab_index, src, within, .. } => {
            return crate::state().tabs.get(*tab_index)
                .and_then(|tab| tab.webview.embedded_page(within))
                .map(|page| page.referrer(Some(src.as_str())))
                .unwrap_or_default();
        }
        FetchRequest::Font { tab_index, .. } | FetchRequest::ModuleScript { tab_index, .. } => (tab_index, None),
    };
    crate::state().tabs.get(*tab_index)
        .map(|tab| tab.webview.referrer(source.map(|text| text.as_str())))
        .unwrap_or_default()
}

/// Record a started request in the DevTools network panel (UI thread).
fn record_started(req: &FetchRequest) -> u32 {
    match req {
        // XHR arrives from a JS worker. Never call UI DevTools from here.
        FetchRequest::Xhr { .. } => 0,
        FetchRequest::Navigate { url, tab_index, .. } => {
            crate::devtools::record_request_started(*tab_index, "GET", "html", url)
        }
        FetchRequest::NavigatePost { url, tab_index, .. } => {
            crate::devtools::record_request_started(*tab_index, "POST", "html", url)
        }
        FetchRequest::Css { url, tab_index, .. } => crate::devtools::record_request_started(*tab_index, "GET", "css", url),
        FetchRequest::Image { url, tab_index, .. } => {
            crate::devtools::record_request_started(*tab_index, "GET", "img", url)
        }
        FetchRequest::Video { url, tab_index, .. } => {
            crate::devtools::record_request_started(*tab_index, "GET", "video", url)
        }
        FetchRequest::IframeSnapshot { url, tab_index, posted, .. } => {
            let method = if posted.is_some() { "POST" } else { "GET" };
            crate::devtools::record_request_started(*tab_index, method, "iframe", url)
        }
        FetchRequest::Font { url, tab_index, .. } => {
            crate::devtools::record_request_started(*tab_index, "GET", "font", url)
        }
        FetchRequest::Script { url, tab_index, .. } | FetchRequest::ModuleScript { url, tab_index, .. } => {
            crate::devtools::record_request_started(*tab_index, "GET", "js", url)
        }
    }
}

/// During scrolling keep expensive DOM/script work queued. Take at most
/// one decoded raster per poll, preferring the current viewport.
pub(crate) fn take_decoded_image(tab_index: usize) -> Option<FetchResult> {
    let page = page_in(tab_index)?;
    with_mailboxes(|boxes| {
        let mut candidate = None;
        for (index, result) in boxes.of(page).iter().enumerate() {
            if let FetchResult::ImageDone { decoded_raster: Some(_), priority, .. } = result {
                candidate.get_or_insert(index);
                if matches!(priority, ImagePriority::Viewport) {
                    candidate = Some(index);
                    break;
                }
            }
        }
        let mut result = boxes.take_one(page, candidate?)?;
        result.set_tab_index(tab_index);
        Some(result)
    })
}

/// The number of the page in a tab. Only for the UI thread.
fn page_in(tab_index: usize) -> Option<u32> {
    crate::state().tabs.get(tab_index).map(|tab| tab.load_state.generation)
}

fn with_mailboxes<R>(action: impl FnOnce(&mut Mailboxes<FetchResult>) -> R) -> R {
    acquire(&RESULT_LOCK);
    // SAFETY: the lock serializes every access.
    let result = action(unsafe { &mut *(&raw mut RESULT_MAILBOXES) });
    release(&RESULT_LOCK);
    result
}

/// Drain completed results for one tab from its mailbox.
pub(crate) fn drain_results_for_tab(tab_index: usize) -> Vec<FetchResult> {
    let Some(page) = page_in(tab_index) else { return Vec::new() };
    let mut results = with_mailboxes(|boxes| boxes.take(page));
    for result in &mut results {
        result.set_tab_index(tab_index);
    }
    results
}

#[cfg(feature = "debug_surf")]
pub(crate) fn mailbox_pending_counts() -> Vec<usize> {
    let pages: Vec<u32> = crate::state().tabs.iter().map(|tab| tab.load_state.generation).collect();
    with_mailboxes(|boxes| pages.iter().map(|&page| boxes.of(page).len()).collect())
}

pub(crate) fn result_mailboxes_pending() -> bool {
    with_mailboxes(|boxes| !boxes.is_empty())
}

/// Apply image backpressure only to decoded image/iframe work. Fonts and
/// script imports can fill the mailbox while the first layout is running.
/// They do not occupy a visible-image worker or a queued raster slot.
pub(crate) fn image_backlog_full(tab_index: usize, limit: usize) -> bool {
    let Some(page) = page_in(tab_index) else { return false };
    with_mailboxes(|boxes| crate::image_priority::backlog_full(
        boxes.of(page), limit,
        |item| matches!(item, FetchResult::ImageDone { .. } | FetchResult::IframeSnapshotDone { .. }),
    ))
}

/// Give results of one page back, so that the next UI poll sees them first.
/// Processing an earlier one may have started another page in the tab.
pub(crate) fn put_results_back(results: Vec<FetchResult>) {
    defer_results(results);
    notify_result_ready();
}

// When a script holds the DOM, let the poll timer retry without repeatedly
// waking the UI while the same script still runs.
pub(crate) fn defer_results(results: Vec<FetchResult>) {
    let Some(page) = results.first().map(FetchResult::page) else { return };
    with_mailboxes(|boxes| {
        if PAGES.is_valid(page) {
            boxes.put_back(page, results);
        }
    });
}

/// The number of the page that follows `previous` in its tab. Pending
/// requests and results of pages that are gone are dropped.
pub(crate) fn new_generation(previous: u32) -> u32 {
    let gen = PAGES.follow(previous);
    // Clear pending resource requests for old generations.
    for class in [
        WorkerClass::Critical,
        WorkerClass::Tls,
        WorkerClass::Script,
        WorkerClass::Font,
        WorkerClass::Visible,
        WorkerClass::Background,
    ] {
        let lock = request_lock(class);
        acquire(lock);
        unsafe {
            if let Some(q) = request_queue_mut(class) {
                q.retain(|r| match &r.req {
                    FetchRequest::Xhr { job, .. } => job.is_live(),
                    other => request_page(other).is_some_and(|page| PAGES.is_valid(page)),
                });
            }
        }
        release(lock);
    }
    with_mailboxes(|boxes| boxes.keep(|page| PAGES.is_valid(page)));
    gen
}

/// Forget the work for a tab that is about to be removed.
pub(crate) fn handle_closed_tab(closed_idx: usize) {
    if let Some(page) = page_in(closed_idx) {
        PAGES.end(page);
    }
    for class in [
        WorkerClass::Critical,
        WorkerClass::Tls,
        WorkerClass::Script,
        WorkerClass::Font,
        WorkerClass::Visible,
        WorkerClass::Background,
    ] {
        let lock = request_lock(class);
        acquire(lock);
        unsafe {
            if let Some(q) = request_queue_mut(class) {
                let mut old = core::mem::replace(q, Vec::new());
                for mut queued in old.drain(..) {
                    let Some(tab_index) = request_tab_index_mut(&mut queued.req) else {
                        // XHR completion belongs to its runtime, never to a tab index.
                        if matches!(&queued.req, FetchRequest::Xhr { job, .. } if job.is_live()) {
                            q.push(queued);
                        }
                        continue;
                    };
                    if *tab_index == closed_idx {
                        continue;
                    }
                    if *tab_index > closed_idx {
                        *tab_index -= 1;
                    }
                    q.push(queued);
                }
            }
        }
        release(lock);
    }

    with_mailboxes(|boxes| boxes.keep(|page| PAGES.is_valid(page)));
    notify_result_ready();
}

/// Best-effort signal for the UI thread that the network worker may still
/// produce results soon.
pub(crate) fn has_pending_activity() -> bool {
    if REQUESTS_IN_FLIGHT.load(Ordering::Relaxed) > 0 {
        return true;
    }

    for class in [
        WorkerClass::Critical,
        WorkerClass::Tls,
        WorkerClass::Script,
        WorkerClass::Font,
        WorkerClass::Visible,
        WorkerClass::Background,
    ] {
        let lock = request_lock(class);
        acquire(lock);
        let request_non_empty = unsafe { request_queue_ref(class).is_some_and(|q| !q.is_empty()) };
        release(lock);
        if request_non_empty {
            return true;
        }
    }

    result_mailboxes_pending()
}

// ═══════════════════════════════════════════════════════════
// Worker thread
// ═══════════════════════════════════════════════════════════

/// Entry point for the background network worker thread.
///
/// Retires after ~5 seconds of no work (1000 × 5ms sleep).  The next
/// `submit()` call will respawn the thread via `ensure_worker()`.
fn worker_entry_critical() {
    worker_entry(WorkerClass::Critical);
}

fn worker_entry_tls() {
    worker_entry(WorkerClass::Tls);
}

fn worker_entry_script() {
    worker_entry(WorkerClass::Script);
}

fn worker_entry_font() {
    worker_entry(WorkerClass::Font);
}

fn worker_entry_visible() {
    worker_entry(WorkerClass::Visible);
}

fn worker_entry_background() {
    worker_entry(WorkerClass::Background);
}

fn worker_entry(class: WorkerClass) {
    let mut pool = ConnPool::new();
    let mut idle_count: u32 = 0;
    crate::http::keepers::enlist();

    loop {
        let req = dequeue_request(class);

        match req {
            Some(queued) => {
                idle_count = 0;
                REQUESTS_IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
                let host = request_host(&queued.req).to_string();
                let dequeued_ms = anyos_std::sys::uptime_ms();
                process_request(queued, dequeued_ms, &mut pool);
                release_host_slot(&host);
                REQUESTS_IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
            }
            None => {
                idle_count += 1;
                if idle_count > 1000 {
                    // ~5 seconds idle — retire the thread.
                    // Serialize retirement with submit. A request may have
                    // arrived since dequeue, or be waiting for a host slot.
                    let lock = request_lock(class);
                    acquire(lock);
                    if unsafe { request_queue_ref(class).is_some_and(|q| !q.is_empty()) } {
                        release(lock);
                        idle_count = 0;
                        continue;
                    }
                    let remaining = worker_active_count(class)
                        .fetch_sub(1, Ordering::SeqCst)
                        .saturating_sub(1);
                    release(lock);
                    // process::exit does not unwind Rust locals.
                    drop(pool);
                    // New requests start new threads from here on. This one
                    // only stays for the connections it opened.
                    while !crate::http::keepers::retire() {
                        anyos_std::process::sleep(500);
                    }
                    surf_net_log!(
                        "{} worker idle, exiting (remaining={})",
                        worker_label(class),
                        remaining
                    );
                    anyos_std::process::exit(0);
                }
                anyos_std::process::sleep(5);
            }
        }
    }
}

fn request_host(req: &FetchRequest) -> &str {
    match req {
        FetchRequest::Xhr { url, .. }
        | FetchRequest::Navigate { url, .. }
        | FetchRequest::NavigatePost { url, .. }
        | FetchRequest::Css { url, .. }
        | FetchRequest::Image { url, .. }
        | FetchRequest::Video { url, .. }
        | FetchRequest::IframeSnapshot { url, .. }
        | FetchRequest::Font { url, .. }
        | FetchRequest::Script { url, .. }
        | FetchRequest::ModuleScript { url, .. } => &url.host,
    }
}

fn try_acquire_host_slot(host: &str) -> bool {
    acquire(&HOST_LIMIT_LOCK);
    let ok = unsafe {
        let counts = HOST_ACTIVE_COUNTS.get_or_insert_with(Vec::new);
        if let Some(entry) = counts.iter_mut().find(|entry| entry.host == host) {
            if entry.count >= MAX_CONNECTIONS_PER_HOST {
                false
            } else {
                entry.count += 1;
                true
            }
        } else {
            counts.push(HostActiveCount {
                host: String::from(host),
                count: 1,
            });
            true
        }
    };
    release(&HOST_LIMIT_LOCK);
    ok
}

fn release_host_slot(host: &str) {
    acquire(&HOST_LIMIT_LOCK);
    unsafe {
        if let Some(counts) = HOST_ACTIVE_COUNTS.as_mut() {
            if let Some(pos) = counts.iter().position(|entry| entry.host == host) {
                if counts[pos].count <= 1 {
                    counts.remove(pos);
                } else {
                    counts[pos].count -= 1;
                }
            }
        }
    }
    release(&HOST_LIMIT_LOCK);
}

/// Dequeue the next request while respecting global per-host limits.
fn dequeue_request(class: WorkerClass) -> Option<QueuedFetchRequest> {
    let lock = request_lock(class);
    acquire(lock);
    let req = unsafe {
        if let Some(q) = request_queue_mut(class) {
            if q.is_empty() {
                None
            } else {
                let mut best: Option<(usize, u8)> = None;
                for (idx, item) in q.iter().enumerate() {
                    if !try_acquire_host_slot(request_host(&item.req)) {
                        continue;
                    }
                    let priority = request_priority(&item.req);
                    match best {
                        Some((_, best_priority)) if priority <= best_priority => {
                            release_host_slot(request_host(&item.req));
                        }
                        Some((best_idx, _)) => {
                            release_host_slot(request_host(&q[best_idx].req));
                            best = Some((idx, priority));
                        }
                        None => {
                            best = Some((idx, priority));
                        }
                    }
                }
                best.map(|(best_idx, _)| q.remove(best_idx))
            }
        } else {
            None
        }
    };
    release(lock);
    req
}

fn request_priority(req: &FetchRequest) -> u8 {
    match req {
        FetchRequest::Xhr { .. } => 1,
        FetchRequest::Navigate { .. } | FetchRequest::NavigatePost { .. } => 5,
        FetchRequest::Css { .. } => 4,
        FetchRequest::Script { .. } | FetchRequest::ModuleScript { .. } => 3,
        FetchRequest::Font { .. } => 2,
        FetchRequest::Video { .. } | FetchRequest::IframeSnapshot { .. } => 1,
        FetchRequest::Image { priority, .. } => match priority {
            ImagePriority::Viewport => 1,
            ImagePriority::Deferred => 0,
        },
    }
}

fn request_tab_index_mut(req: &mut FetchRequest) -> Option<&mut usize> {
    match req {
        FetchRequest::Xhr { .. } => None,
        FetchRequest::Navigate { tab_index, .. }
        | FetchRequest::NavigatePost { tab_index, .. }
        | FetchRequest::Css { tab_index, .. }
        | FetchRequest::Image { tab_index, .. }
        | FetchRequest::Video { tab_index, .. }
        | FetchRequest::IframeSnapshot { tab_index, .. }
        | FetchRequest::Font { tab_index, .. }
        | FetchRequest::Script { tab_index, .. }
        | FetchRequest::ModuleScript { tab_index, .. } => Some(tab_index),
    }
}

/// Enqueue a result for the UI thread to pick up.
fn enqueue_result(mut result: FetchResult) {
    stamp_result_enqueued(&mut result);
    let page = result.page();
    // Checked under the lock that a leaving page takes to clear its box, or
    // the result would stay there and hold up all other pages.
    let kept = with_mailboxes(|boxes| {
        let valid = PAGES.is_valid(page);
        if valid {
            boxes.put(page, result);
        }
        valid
    });
    if kept {
        notify_result_ready();
    }
}

fn stamp_result_enqueued(result: &mut FetchResult) {
    let now = anyos_std::sys::uptime_ms();
    match result {
        FetchResult::NavDone { response, .. } => {
            response.timing.result_enqueued_ms = now;
        }
        FetchResult::CssDone {
            timing: Some(timing),
            ..
        }
        | FetchResult::ImageDone {
            timing: Some(timing),
            ..
        }
        | FetchResult::IframeSnapshotDone {
            timing: Some(timing),
            ..
        }
        | FetchResult::FontDone {
            timing: Some(timing),
            ..
        }
        | FetchResult::ScriptDone {
            timing: Some(timing),
            ..
        }
        | FetchResult::ModuleScriptDone {
            timing: Some(timing),
            ..
        } => {
            timing.result_enqueued_ms = now;
        }
        _ => {}
    }
}

/// Format a URL as a cache key string.
fn cache_key(url: &http::Url) -> String {
    let mut key = String::new();
    key.push_str(&url.scheme);
    key.push_str("://");
    key.push_str(&url.host);
    key.push(':');
    let port = url.port;
    if port >= 10000 {
        key.push((b'0' + (port / 10000 % 10) as u8) as char);
    }
    if port >= 1000 {
        key.push((b'0' + (port / 1000 % 10) as u8) as char);
    }
    if port >= 100 {
        key.push((b'0' + (port / 100 % 10) as u8) as char);
    }
    if port >= 10 {
        key.push((b'0' + (port / 10 % 10) as u8) as char);
    }
    key.push((b'0' + (port % 10) as u8) as char);
    key.push_str(&url.path);
    if url.host.eq_ignore_ascii_case("fonts.googleapis.com") {
        key.push_str("#ua=curl8");
    }
    key
}

fn fetch_cached_subresource(
    url: &http::Url,
    destination: http::FetchDestination,
    pool: &mut ConnPool,
) -> Option<(Vec<u8>, String)> {
    let key = cache_key(url);
    if let Some(hit) = cache_get(&key) {
        return Some(hit);
    }
    let mut cookies = CookieJar::new();
    match http::fetch_with_destination(url, &mut cookies, pool, destination) {
        Ok(resp) if resp.status >= 200 && resp.status < 400 => {
            cache_put(key, resp.body.clone(), resp.headers.clone());
            Some((resp.body, resp.headers))
        }
        Ok(resp) => {
            surf_net_log!(
                "iframe subresource HTTP failure: status={} bytes={} key={}",
                resp.status,
                resp.body.len(),
                key
            );
            None
        }
        Err(e) => {
            surf_net_log!(
                "iframe subresource fetch failed: key={} ({})",
                key,
                fetch_error_msg(e)
            );
            None
        }
    }
}

fn stamp_worker_timing(
    timing: &mut http::RequestTiming,
    request_id: u32,
    submitted_ms: u32,
    dequeued_ms: u32,
) {
    timing.request_id = request_id;
    timing.submitted_ms = submitted_ms;
    timing.dequeued_ms = dequeued_ms;
    if timing.fetch_done_ms == 0 {
        timing.fetch_done_ms = anyos_std::sys::uptime_ms();
    }
}

fn instant_timing(request_id: u32, submitted_ms: u32, dequeued_ms: u32) -> http::RequestTiming {
    let now = anyos_std::sys::uptime_ms();
    http::RequestTiming {
        request_id,
        submitted_ms,
        dequeued_ms,
        start_ms: now,
        fetch_done_ms: now,
        ..http::RequestTiming::default()
    }
}

static PREPARE_LOCK: AtomicBool = AtomicBool::new(false);
static mut PREPARE: Vec<libwebview::js::Loaded> = Vec::new();

fn next_to_prepare() -> Option<libwebview::js::Loaded> {
    acquire(&PREPARE_LOCK);
    let next = unsafe { (*core::ptr::addr_of_mut!(PREPARE)).pop() };
    release(&PREPARE_LOCK);
    next
}

/// Large scripts are compiled here, so that the document does not stand still
/// for it. That takes a deeper stack than the network needs.
fn deliver_xhr(loaded: libwebview::js::Loaded) {
    if !loaded.is_large_script() {
        return loaded.deliver();
    }
    acquire(&PREPARE_LOCK);
    unsafe { (*core::ptr::addr_of_mut!(PREPARE)).push(loaded) };
    release(&PREPARE_LOCK);
    let prepare = || {
        if let Some(mut loaded) = next_to_prepare() {
            loaded.prepare();
            loaded.deliver();
        }
    };
    match anyos_std::process::Thread::spawn_with_stack(prepare, 8 * 1024 * 1024, "surf-prepare") {
        Ok(thread) => {
            thread.join();
        }
        Err(_) => {
            if let Some(loaded) = next_to_prepare() {
                loaded.deliver();
            }
        }
    }
}

/// The number and the times of a request, for the network panel.
#[derive(Clone, Copy)]
struct Ticket {
    request_id: u32,
    submitted_ms: u32,
    dequeued_ms: u32,
}

fn request_page(request: &FetchRequest) -> Option<u32> {
    match request {
        FetchRequest::Xhr { .. } => None,
        FetchRequest::Navigate { generation, .. } | FetchRequest::NavigatePost { generation, .. }
        | FetchRequest::Css { generation, .. } | FetchRequest::Image { generation, .. }
        | FetchRequest::Video { generation, .. } | FetchRequest::IframeSnapshot { generation, .. }
        | FetchRequest::Font { generation, .. } | FetchRequest::Script { generation, .. }
        | FetchRequest::ModuleScript { generation, .. } => Some(*generation),
    }
}

/// Process a single fetch request.
fn process_request(queued: QueuedFetchRequest, dequeued_ms: u32, pool: &mut ConnPool) {
    let ticket = Ticket {
        request_id: queued.request_id,
        submitted_ms: queued.submitted_ms,
        dequeued_ms,
    };
    pool.page = request_page(&queued.req);
    if pool.page.is_some_and(|page| !PAGES.is_valid(page)) { return; }
    pool.referrer = queued.referrer;
    pool.files = match queued.req {
        FetchRequest::Navigate { .. } | FetchRequest::NavigatePost { .. } => http::Files::HandOver,
        _ => http::Files::Read,
    };
    pool.step = match &queued.req {
        FetchRequest::Navigate { step, .. } | FetchRequest::NavigatePost { step, .. } => Some(step.clone()),
        _ => None,
    };
    let req = queued.req;

    match req {
        FetchRequest::Xhr { job, .. } => {
            if let Some(loaded) = job.load() {
                deliver_xhr(loaded);
            }
        }
        FetchRequest::Navigate { .. } => pages::navigate(req, ticket, pool),
        FetchRequest::NavigatePost { .. } => pages::navigate_post(req, ticket, pool),
        FetchRequest::Css { .. } => resources::style_sheet(req, ticket, pool),
        FetchRequest::Image { .. } => resources::image(req, ticket, pool),
        FetchRequest::Video { .. } => resources::video(req, ticket, pool),
        FetchRequest::IframeSnapshot { .. } => frames::snapshot(req, ticket, pool),
        FetchRequest::Font { .. } => resources::font(req, ticket, pool),
        FetchRequest::Script { .. } => resources::script(req, ticket, pool),
        FetchRequest::ModuleScript { .. } => resources::module(req, ticket, pool),
    }
}
