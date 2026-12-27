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
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use libanyui_client as ui_lib;

use crate::mailboxes::Mailboxes;
use crate::page_numbers::PAGES;
use crate::http::{self, ConnPool, CookieJar, FetchError, Url};
use crate::not_opened::{Cause, Refusal};

pub(crate) struct DecodedCss {
    pub sheet: libwebview::css::Stylesheet,
    /// What the sheet was made from, with complete addresses.
    pub text: String,
}

/// Header line of ours, also in the cache: a redirect led to another origin,
/// so the address of the request does not tell who sent the answer.
pub(crate) const LEFT_ORIGIN: &str = "x-surf-left-origin";

pub(crate) struct DecodedRaster {
    pub pixels: Vec<u32>,
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub suspicious_black_ppm: Option<u32>,
    pub ratio_only: bool,
    pub drawing: Option<libwebview::Drawing>,
}

macro_rules! surf_net_log {
    ($($arg:tt)*) => {
        anyos_std::println!(
            "[surf-net {:>8}ms] {}",
            anyos_std::sys::uptime_ms(),
            libwebview::url_privacy::diagnostic(&alloc::format!($($arg)*))
        )
    };
}

// ═══════════════════════════════════════════════════════════
// Request / result types
// ═══════════════════════════════════════════════════════════

/// A fetch request submitted by the UI thread.
pub(crate) enum FetchRequest {
    Xhr {
        url: Url,
        job: libwebview::js::XhrJob,
    },
    Video {
        tab_index: usize,
        node_id: usize,
        src: String,
        url: Url,
        generation: u32,
    },
    /// Full page navigation (GET): fetch HTML, return body + headers + cookies.
    Navigate {
        tab_index: usize,
        url: Url,
        cookies: CookieJar,
        generation: u32,
    },
    /// Full page navigation (POST): fetch HTML with form body.
    NavigatePost {
        tab_index: usize,
        url: Url,
        posted: http::Posted,
        cookies: CookieJar,
        generation: u32,
    },
    /// External CSS stylesheet fetch.
    Css {
        link_serial: usize,
        source_order: Vec<usize>,
        tab_index: usize,
        href: String,
        url: Url,
        generation: u32,
    },
    /// External image fetch.
    Image {
        tab_index: usize,
        src: String,
        url: Url,
        target_width: Option<u32>,
        target_height: Option<u32>,
        priority: ImagePriority,
        from_deferred: bool,
        generation: u32,
    },
    /// Same-origin/remote iframe document fetch used to render a snapshot into
    /// libwebview's iframe replacement image.
    IframeSnapshot {
        tab_index: usize,
        /// Frame elements that lead to the page with the frame.
        within: Vec<usize>,
        node_id: usize,
        src: String,
        url: Url,
        width: u32,
        height: u32,
        /// What the `sandbox` of the element permits.
        runs_scripts: bool,
        saves_files: bool,
        generation: u32,
    },
    /// Web font fetch (@font-face src).
    Font {
        tab_index: usize,
        family: String,
        weight: u32,
        italic: bool,
        url: Url,
        display: libwebview::css::FontDisplay,
        generation: u32,
    },
    /// External `<script src="...">` fetch.
    Script {
        tab_index: usize,
        /// Slot index in the tab's `pending_scripts` array (preserves document order).
        slot: usize,
        src: String,
        url: Url,
        generation: u32,
    },
    /// ES module dependency fetch discovered from a script import.
    ModuleScript {
        tab_index: usize,
        specifier: String,
        url: Url,
        generation: u32,
    },
}

struct QueuedFetchRequest {
    req: FetchRequest,
    request_id: u32,
    submitted_ms: u32,
    referrer: libwebview::js::Referrer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImagePriority {
    Viewport,
    Deferred,
}

/// A completed fetch result returned by the worker thread.
pub(crate) enum FetchResult {
    VideoDone {
        tab_index: usize,
        node_id: usize,
        src: String,
        url: Url,
        response: Option<http::Response>,
        generation: u32,
    },
    /// The address of an embedded page leads to a file to keep.
    FrameFile {
        tab_index: usize,
        response: http::Response,
        generation: u32,
    },
    /// Navigation completed successfully.
    NavDone {
        tab_index: usize,
        response: http::Response,
        url: Url,
        cookies: CookieJar,
        generation: u32,
    },
    /// Navigation failed.
    NavError {
        tab_index: usize,
        error_msg: &'static str,
        unknown_host: bool,
        not_opened: Box<Refusal>,
        generation: u32,
    },
    /// CSS fetch completed successfully.
    CssDone {
        link_serial: usize,
        source_order: Vec<usize>,
        tab_index: usize,
        href: String,
        url: Url,
        body: Vec<u8>,
        headers: String,
        parsed: Option<DecodedCss>,
        timing: Option<http::RequestTiming>,
        from_cache: bool,
        generation: u32,
    },
    /// Image fetch completed successfully.
    ImageDone {
        tab_index: usize,
        src: String,
        url: Url,
        body: Vec<u8>,
        encoded_len: usize,
        headers: String,
        decoded_raster: Option<DecodedRaster>,
        priority: ImagePriority,
        from_deferred: bool,
        timing: Option<http::RequestTiming>,
        from_cache: bool,
        generation: u32,
    },
    /// Iframe document fetch completed.
    IframeSnapshotDone {
        tab_index: usize,
        within: Vec<usize>,
        node_id: usize,
        src: String,
        url: Url,
        body_len: usize,
        /// The worker transfers sole ownership of a headless document.
        child_frame: Option<alloc::boxed::Box<libwebview::WebView>>,
        pixels: Vec<u32>,
        render_width: u32,
        render_height: u32,
        stylesheet_count: usize,
        script_count: usize,
        render_ms: u32,
        width: u32,
        height: u32,
        timing: Option<http::RequestTiming>,
        from_cache: bool,
        generation: u32,
    },
    /// Web font fetch completed successfully.
    FontDone {
        tab_index: usize,
        family: String,
        weight: u32,
        italic: bool,
        url: Url,
        body: Vec<u8>,
        display: libwebview::css::FontDisplay,
        timing: Option<http::RequestTiming>,
        from_cache: bool,
        generation: u32,
    },
    /// External script fetch completed successfully.
    ScriptDone {
        tab_index: usize,
        /// Slot index — matches the request's `slot` so the UI thread can
        /// place the fetched text at the correct position in document order.
        slot: usize,
        url: Url,
        body: Vec<u8>,
        headers: String,
        timing: Option<http::RequestTiming>,
        from_cache: bool,
        generation: u32,
    },
    /// ES module dependency fetch completed.
    ModuleScriptDone {
        tab_index: usize,
        specifier: String,
        url: Url,
        body: Vec<u8>,
        headers: String,
        timing: Option<http::RequestTiming>,
        from_cache: bool,
        generation: u32,
    },
}

impl FetchResult {
    pub(crate) fn tab_index(&self) -> usize {
        match self {
            FetchResult::NavDone { tab_index, .. }
            | FetchResult::NavError { tab_index, .. }
            | FetchResult::CssDone { tab_index, .. }
            | FetchResult::ImageDone { tab_index, .. }
            | FetchResult::FrameFile { tab_index, .. }
            | FetchResult::VideoDone { tab_index, .. }
            | FetchResult::IframeSnapshotDone { tab_index, .. }
            | FetchResult::FontDone { tab_index, .. }
            | FetchResult::ScriptDone { tab_index, .. }
            | FetchResult::ModuleScriptDone { tab_index, .. } => *tab_index,
        }
    }

    /// The page this was loaded for.
    pub(crate) fn page(&self) -> u32 {
        match self {
            FetchResult::NavDone { generation, .. }
            | FetchResult::NavError { generation, .. }
            | FetchResult::CssDone { generation, .. }
            | FetchResult::ImageDone { generation, .. }
            | FetchResult::FrameFile { generation, .. }
            | FetchResult::VideoDone { generation, .. }
            | FetchResult::IframeSnapshotDone { generation, .. }
            | FetchResult::FontDone { generation, .. }
            | FetchResult::ScriptDone { generation, .. }
            | FetchResult::ModuleScriptDone { generation, .. } => *generation,
        }
    }

    /// The tab of the page may have moved since the request.
    fn set_tab_index(&mut self, index: usize) {
        match self {
            FetchResult::NavDone { tab_index, .. }
            | FetchResult::NavError { tab_index, .. }
            | FetchResult::CssDone { tab_index, .. }
            | FetchResult::ImageDone { tab_index, .. }
            | FetchResult::FrameFile { tab_index, .. }
            | FetchResult::VideoDone { tab_index, .. }
            | FetchResult::IframeSnapshotDone { tab_index, .. }
            | FetchResult::FontDone { tab_index, .. }
            | FetchResult::ScriptDone { tab_index, .. }
            | FetchResult::ModuleScriptDone { tab_index, .. } => *tab_index = index,
        }
    }
}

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
        FetchRequest::IframeSnapshot { url, tab_index, .. } => {
            crate::devtools::record_request_started(*tab_index, "GET", "iframe", url)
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
    let Some(page) = results.first().map(FetchResult::page) else { return };
    with_mailboxes(|boxes| {
        if PAGES.is_valid(page) {
            boxes.put_back(page, results);
        }
    });
    notify_result_ready();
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
                    FetchRequest::Navigate { .. } | FetchRequest::NavigatePost { .. } => true,
                    FetchRequest::Css { generation, .. }
                    | FetchRequest::Image { generation, .. }
                    | FetchRequest::Video { generation, .. }
                    | FetchRequest::IframeSnapshot { generation, .. }
                    | FetchRequest::Font { generation, .. }
                    | FetchRequest::Script { generation, .. }
                    | FetchRequest::ModuleScript { generation, .. } => PAGES.is_valid(*generation),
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
// Sub-resource cache
// ═══════════════════════════════════════════════════════════

/// Maximum number of cached sub-resource responses.
const MAX_CACHE_ENTRIES: usize = 1024;
const MAX_CACHE_BYTES: usize = 512 * 1024 * 1024;
const MAX_CACHEABLE_BODY_BYTES: usize = 32 * 1024 * 1024;
const MAX_CACHEABLE_IMAGE_BODY_BYTES: usize = 16 * 1024 * 1024;
const MAX_DISK_CACHEABLE_BODY_BYTES: usize = 32 * 1024 * 1024;
const DISK_CACHE_MIN_FREE_BYTES: u64 = 512 * 1024 * 1024;
const DISK_CACHE_DEFAULT_MAX_AGE_SECS: u32 = 60 * 60;
const MAX_IFRAME_STYLESHEETS: usize = 24;
const MAX_IFRAME_SCRIPTS: usize = 96;
/// A cached HTTP response for a sub-resource.
struct CacheEntry {
    /// Cache key: fully-qualified URL string.
    url_key: String,
    /// Raw response body.
    body: Vec<u8>,
    /// Response headers.
    headers: String,
    /// Unix timestamp when the response entered the cache.
    stored_secs: u32,
}

/// Shared sub-resource cache for CSS, scripts, images, and fonts.
struct SubResourceCache {
    entries: Vec<CacheEntry>,
    total_bytes: usize,
}

impl SubResourceCache {
    fn new() -> Self {
        SubResourceCache {
            entries: Vec::new(),
            total_bytes: 0,
        }
    }

    fn get(&self, url_key: &str) -> Option<(Vec<u8>, String)> {
        self.entries
            .iter()
            .find(|e| {
                e.url_key == url_key && cache_stored_response_is_fresh(e.stored_secs, &e.headers)
            })
            .map(|e| (e.body.clone(), e.headers.clone()))
    }

    fn put(&mut self, url_key: String, body: Vec<u8>, headers: String) {
        if body.len() > MAX_CACHEABLE_BODY_BYTES {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|e| e.url_key == url_key) {
            let old = self.entries.remove(pos);
            self.total_bytes = self.total_bytes.saturating_sub(old.body.len());
        }
        while self.entries.len() >= MAX_CACHE_ENTRIES
            || self.total_bytes.saturating_add(body.len()) > MAX_CACHE_BYTES
        {
            if self.entries.is_empty() {
                break;
            }
            let old = self.entries.remove(0);
            self.total_bytes = self.total_bytes.saturating_sub(old.body.len());
        }
        self.total_bytes = self.total_bytes.saturating_add(body.len());
        self.entries.push(CacheEntry {
            url_key,
            body,
            headers,
            stored_secs: current_unix_secs(),
        });
    }
}

fn cache_get(url_key: &str) -> Option<(Vec<u8>, String)> {
    if libwebview::url_privacy::sign_in(url_key) { return None; }
    acquire(&CACHE_LOCK);
    let hit = unsafe {
        SUBRESOURCE_CACHE
            .as_ref()
            .and_then(|cache| cache.get(url_key))
    };
    release(&CACHE_LOCK);
    if hit.is_some() {
        return hit;
    }
    disk_cache_get(url_key).map(|(body, headers)| {
        cache_put_memory_only(String::from(url_key), body.clone(), headers.clone());
        (body, headers)
    })
}

fn cache_put(url_key: String, body: Vec<u8>, headers: String) {
    if libwebview::url_privacy::sign_in(&url_key) { return; }
    if body.is_empty() || !headers_cacheable(&headers) {
        return;
    }
    if body.len() <= MAX_DISK_CACHEABLE_BODY_BYTES {
        crate::disk_writer::put(&url_key, &body, &headers);
    }
    cache_put_memory_only(url_key, body, headers);
}

fn cache_put_memory_only(url_key: String, body: Vec<u8>, headers: String) {
    acquire(&CACHE_LOCK);
    unsafe {
        if let Some(cache) = SUBRESOURCE_CACHE.as_mut() {
            cache.put(url_key, body, headers);
        }
    }
    release(&CACHE_LOCK);
}

fn disk_cache_get(url_key: &str) -> Option<(Vec<u8>, String)> {
    let (body_path, headers_path) = disk_cache_paths(url_key);
    let headers = anyos_std::fs::read_to_string(&headers_path).ok()?;
    if !disk_cache_is_fresh(&body_path, &headers) {
        let _ = anyos_std::fs::unlink(&body_path);
        let _ = anyos_std::fs::unlink(&headers_path);
        return None;
    }
    let body = anyos_std::fs::read_to_vec(&body_path).ok()?;
    surf_net_log!("disk cache hit: {} ({} bytes)", url_key, body.len());
    Some((body, headers))
}

pub(crate) fn disk_cache_put(url_key: &str, body: &[u8], headers: &str) {
    if body.is_empty() || body.len() > MAX_DISK_CACHEABLE_BODY_BYTES || !headers_cacheable(headers)
    {
        return;
    }
    if !disk_cache_has_space_for(body.len()) {
        return;
    }

    let (body_path, headers_path) = disk_cache_paths(url_key);
    if !ensure_disk_cache_dir(url_key) {
        return;
    }
    if anyos_std::fs::write_bytes(&body_path, body).is_err() {
        return;
    }
    let _ = anyos_std::fs::write_bytes(&headers_path, headers.as_bytes());
}

fn ensure_disk_cache_dir(url_key: &str) -> bool {
    let root = disk_cache_root();
    if !ensure_dir_recursive(&root) {
        return false;
    }
    let mut dir = root;
    dir.push('/');
    append_hex64(&mut dir, hash_str64(url_key));
    ensure_dir_recursive(&dir)
}

fn disk_cache_paths(url_key: &str) -> (String, String) {
    let mut dir = disk_cache_root();
    dir.push('/');
    append_hex64(&mut dir, hash_str64(url_key));
    dir.push('/');
    let mut name = cache_file_name(url_key);
    if name.is_empty() {
        name.push_str("asset.bin");
    }
    if name.len() > 72 {
        name.truncate(72);
    }
    let mut body = dir;
    body.push_str(&name);
    let mut headers = body.clone();
    headers.push_str(".headers");
    (body, headers)
}

fn disk_cache_root() -> String {
    let mut home_buf = [0u8; 256];
    let home_len = anyos_std::env::get("HOME", &mut home_buf);
    let home = if home_len != u32::MAX && home_len > 0 {
        String::from(core::str::from_utf8(&home_buf[..home_len as usize]).unwrap_or("/Users/root"))
    } else {
        let uid = anyos_std::process::getuid();
        let mut name_buf = [0u8; 64];
        let name_len = anyos_std::process::getusername(uid, &mut name_buf);
        let username = if name_len != u32::MAX && name_len > 0 {
            core::str::from_utf8(&name_buf[..name_len as usize]).unwrap_or("root")
        } else {
            "root"
        };
        let mut fallback = String::from("/Users/");
        fallback.push_str(username);
        fallback
    };
    let mut root = String::from(home.trim_end_matches('/'));
    root.push_str("/.cache/surf/http");
    root
}

/// statfs result cache for the disk cache writer.
///
/// Asset bursts write dozens of cache files per page; issuing a statfs
/// syscall per file hammered the kernel VFS from every network worker at
/// once. The free-space estimate only needs to be approximately right (we
/// keep a 512 MB safety floor), so refresh it at most every few seconds and
/// decrement the estimate locally as bytes are written.
const DISK_FREE_REFRESH_MS: u32 = 5_000;
static DISK_FREE_ESTIMATE: AtomicU64 = AtomicU64::new(0);
static DISK_FREE_CHECKED_AT_MS: AtomicU32 = AtomicU32::new(0);

fn disk_cache_free_bytes_uncached() -> Option<u64> {
    let mut candidate = disk_cache_root();
    loop {
        if let Some(stats) = anyos_std::fs::statfs(&candidate) {
            return Some(stats.free_bytes);
        }
        if candidate == "/" {
            return None;
        }
        while candidate.len() > 1 && candidate.ends_with('/') {
            candidate.pop();
        }
        match candidate.rfind('/') {
            Some(0) | None => {
                candidate.truncate(1);
            }
            Some(idx) => candidate.truncate(idx),
        }
    }
}

fn disk_cache_has_space_for(bytes: usize) -> bool {
    let needed = (bytes as u64).saturating_add(DISK_CACHE_MIN_FREE_BYTES);
    let now = anyos_std::sys::uptime_ms();
    let checked_at = DISK_FREE_CHECKED_AT_MS.load(Ordering::Relaxed);
    if checked_at != 0 && now.wrapping_sub(checked_at) < DISK_FREE_REFRESH_MS {
        let estimate = DISK_FREE_ESTIMATE.load(Ordering::Relaxed);
        if estimate >= needed {
            DISK_FREE_ESTIMATE.fetch_sub(bytes as u64, Ordering::Relaxed);
            return true;
        }
        // Estimate says we are short — fall through and confirm with a real
        // statfs before rejecting the write.
    }

    let Some(free) = disk_cache_free_bytes_uncached() else {
        // No statfs info for any ancestor (e.g. exotic mount): keep the old
        // permissive behaviour.
        return true;
    };
    DISK_FREE_ESTIMATE.store(free.saturating_sub(bytes as u64), Ordering::Relaxed);
    DISK_FREE_CHECKED_AT_MS.store(now.max(1), Ordering::Relaxed);
    free >= needed
}

fn ensure_dir_recursive(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    let mut current = String::new();
    let mut saw_component = false;
    for part in path.split('/') {
        if part.is_empty() {
            if current.is_empty() {
                current.push('/');
            }
            continue;
        }
        if current.len() > 1 && !current.ends_with('/') {
            current.push('/');
        }
        current.push_str(part);
        saw_component = true;

        let mut stat = [0u32; 7];
        if anyos_std::fs::stat(&current, &mut stat) == 0 {
            if stat[0] != 1 {
                return false;
            }
            continue;
        }
        if anyos_std::fs::mkdir(&current) != 0 {
            let mut stat_after = [0u32; 7];
            if anyos_std::fs::stat(&current, &mut stat_after) != 0 || stat_after[0] != 1 {
                return false;
            }
        }
    }
    saw_component
}

fn cache_file_name(url_key: &str) -> String {
    let path_part = url_key
        .split('?')
        .next()
        .unwrap_or(url_key)
        .rsplit('/')
        .next()
        .unwrap_or("asset.bin");
    let mut out = String::new();
    for ch in path_part.chars() {
        let keep = ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_');
        out.push(if keep { ch } else { '_' });
    }
    if out.is_empty() || out == "." || out == ".." {
        String::from("asset.bin")
    } else {
        out
    }
}

fn disk_cache_is_fresh(body_path: &str, headers: &str) -> bool {
    let mut stat = [0u32; 7];
    if anyos_std::fs::stat(body_path, &mut stat) != 0 {
        return false;
    }
    cache_stored_response_is_fresh(stat[6], headers)
}

fn cache_stored_response_is_fresh(stored_secs: u32, headers: &str) -> bool {
    let max_age = match cache_max_age_secs(headers) {
        Some(age) => age,
        None if headers_cacheable(headers) => DISK_CACHE_DEFAULT_MAX_AGE_SECS,
        None => return false,
    };
    let now = current_unix_secs();
    now == 0 || stored_secs == 0 || now <= stored_secs || now.saturating_sub(stored_secs) <= max_age
}

fn headers_cacheable(headers: &str) -> bool {
    let cc = header_value(headers, "cache-control").unwrap_or_default();
    let lower = cc.to_ascii_lowercase();
    !lower.contains("no-store") && !lower.contains("no-cache") && !lower.contains("must-revalidate")
}

fn cache_max_age_secs(headers: &str) -> Option<u32> {
    let value = header_value(headers, "cache-control")?;
    for part in value.split(',') {
        let part = part.trim();
        let lower = part.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("max-age=") {
            if let Ok(v) = rest.parse::<u32>() {
                return Some(v);
            }
        }
    }
    None
}

fn header_value(headers: &str, name: &str) -> Option<String> {
    for line in headers.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case(name) {
                return Some(String::from(v.trim()));
            }
        }
    }
    None
}

pub(crate) fn current_unix_secs() -> u32 {
    let mut buf = [0u8; 8];
    if anyos_std::sys::time(&mut buf) == u32::MAX {
        return 0;
    }
    let year = u16::from_le_bytes([buf[0], buf[1]]) as i32;
    let month = buf[2] as i32;
    let day = buf[3] as i32;
    let hour = buf[4] as i32;
    let minute = buf[5] as i32;
    let second = buf[6] as i32;
    if year < 1970 || month < 1 || month > 12 || day < 1 || day > 31 {
        return 0;
    }
    let days = http::days_from_civil(year, month, day);
    let secs = days
        .saturating_mul(86_400)
        .saturating_add(hour.saturating_mul(3_600))
        .saturating_add(minute.saturating_mul(60))
        .saturating_add(second);
    if secs < 0 {
        0
    } else {
        secs as u32
    }
}

fn hash_str64(s: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &b in s.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn append_hex64(out: &mut String, value: u64) {
    for shift in (0..64).step_by(4).rev() {
        let n = ((value >> shift) & 0xF) as u8;
        out.push(if n < 10 {
            (b'0' + n) as char
        } else {
            (b'a' + (n - 10)) as char
        });
    }
}

fn decode_image_in_worker(
    src: &str,
    body: &[u8],
    headers: &str,
    target_width: Option<u32>,
    target_height: Option<u32>,
) -> Option<DecodedRaster> {
    let is_svg = crate::resources::is_svg(src, headers);
    let decoded = if is_svg {
        crate::resources::decode_svg_to_image(body).map_err(|_| {
            surf_net_log!("worker svg decode failed: src={} bytes={}", src, body.len());
            libimage_client::ImageError::InvalidData
        })
    } else {
        crate::resources::decode_raster_to_image(body, target_width, target_height).map_err(|err| {
            surf_net_log!(
                "worker image decode failed: src={} bytes={} err={:?}",
                src,
                body.len(),
                err
            );
            err
        })
    };

    match decoded {
        Ok(image) => Some(DecodedRaster {
            pixels: image.pixels,
            width: image.width,
            height: image.height,
            format: image.format,
            suspicious_black_ppm: image.suspicious_black_ppm,
            ratio_only: image.ratio_only,
            drawing: image.drawing,
        }),
        Err(_) => None,
    }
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

/// Keep the child module registry independent of the top-level page. The
/// worker loads the graph before the new child's first script runs.
#[derive(Default)]
pub(crate) struct FrameScripts {
    pub entries: Vec<String>,
    pub modules: Vec<(Vec<String>, String)>,
}

fn collect_iframe_subresources(
    document_url: &http::Url,
    body: &[u8],
    headers: &str,
    runs_scripts: bool,
    pool: &mut ConnPool,
) -> (Vec<libwebview::css::Stylesheet>, FrameScripts) {
    let html = crate::resources::decode_http_body(body, headers);
    if html.trim().is_empty() {
        return (Vec::new(), FrameScripts::default());
    }
    let dom = libwebview::html::parse(&html);
    let base = http::document_base(document_url, &dom);
    let mut stylesheets = Vec::new();
    for (node_id, node) in dom.nodes.iter().enumerate() {
        if stylesheets.len() >= MAX_IFRAME_STYLESHEETS {
            break;
        }
        if !matches!(
            &node.node_type,
            libwebview::dom::NodeType::Element {
                tag: libwebview::dom::Tag::Link,
                ..
            }
        ) {
            continue;
        }
        let rel = dom.attr(node_id, "rel").unwrap_or("");
        if !rel
            .split_ascii_whitespace()
            .any(|tok| tok.eq_ignore_ascii_case("stylesheet"))
        {
            continue;
        }
        let Some(href) = dom.attr(node_id, "href") else {
            continue;
        };
        if href.trim().is_empty() {
            continue;
        }
        let css_url = http::resolve_url(&base, href);
        if let Some((css_body, css_headers)) =
            fetch_cached_subresource(&css_url, http::FetchDestination::Style, pool)
        {
            let css_text = crate::resources::decode_http_body(&css_body, &css_headers);
            let css_text = crate::resources::resolve_css_resource_urls(&css_text, &css_url);
            stylesheets.push(libwebview::css::parse_stylesheet(&css_text));
        }
    }

    if !runs_scripts {
        return (stylesheets, FrameScripts::default());
    }

    use libwebview::js::{ScriptEntry, ScriptMode};
    let mut scripts = FrameScripts::default();
    let mut dependencies = Vec::new();
    let page_url = crate::module_url_key(document_url);
    let mut seen = alloc::collections::BTreeSet::new();
    let mut schedule_imports = |url: &Url, source: &str| {
        let mut next = Vec::new();
        for spec in libwebview::js::extract_module_specifiers_for_page(source, &page_url) {
            if seen.len() >= MAX_IFRAME_SCRIPTS {
                break;
            }
            let child = http::resolve_url(url, &spec);
            if seen.insert(crate::module_url_key(&child)) {
                next.push((spec, child));
            }
        }
        next
    };
    for entry in libwebview::js::JsRuntime::collect_script_entries(&dom) {
        if scripts.entries.len() >= MAX_IFRAME_SCRIPTS {
            break;
        }
        match entry {
            ScriptEntry::Inline { text, mode: ScriptMode::Module } => {
                let key = alloc::format!("<inline-module-{}>", scripts.entries.len());
                dependencies.extend(schedule_imports(&base, &text));
                scripts.entries.push(crate::module_import_wrapper(&key));
                scripts.modules.push((alloc::vec![key],text));
            }
            ScriptEntry::Inline { text, .. } => scripts.entries.push(text),
            ScriptEntry::External { src, mode } => {
                if src.trim().is_empty() {
                    continue;
                }
                let url = http::resolve_url(&base, &src);
                let Some((body, headers)) =
                    fetch_cached_subresource(&url, http::FetchDestination::Script, pool)
                else {continue};
                let source = crate::resources::decode_http_body(&body, &headers);
                if matches!(mode, ScriptMode::Module) {
                    dependencies.extend(schedule_imports(&url, &source));
                    scripts.entries.push(crate::module_import_wrapper(&crate::module_url_key(&url)));
                    scripts.modules.push((crate::module_source_aliases(&src,&url),source));
                } else {
                    scripts.entries.push(source);
                }
            }
        }
    }
    while let Some((specifier,url)) = dependencies.pop() {
        let Some((body,headers))=fetch_cached_subresource(&url,http::FetchDestination::Script,pool)
        else {continue};
        let source=crate::resources::decode_http_body(&body,&headers);
        dependencies.extend(schedule_imports(&url,&source));
        scripts.modules.push((crate::module_source_aliases(&specifier,&url),source));
    }
    (stylesheets, scripts)
}

fn render_iframe_snapshot_offthread(
    url: &http::Url,
    body: &[u8],
    headers: &str,
    width: u32,
    height: u32,
    runs_scripts: bool,
    pool: &mut ConnPool,
) -> (Vec<u32>, u32, u32, usize, usize, u32, Option<alloc::boxed::Box<libwebview::WebView>>) {
    let (stylesheets, scripts) = collect_iframe_subresources(url, body, headers, runs_scripts, pool);
    let stylesheet_count = stylesheets.len();
    let script_count = scripts.entries.len();
    let start_ms = anyos_std::sys::uptime_ms();
    let rendered = crate::resources::render_iframe_snapshot_pixels(
        url,
        body,
        headers,
        stylesheets,
        scripts,
        width,
        height,
        runs_scripts,
    );
    let render_ms = anyos_std::sys::uptime_ms().wrapping_sub(start_ms);
    match rendered {
        Some((pixels, render_width, render_height, frame)) => (
            pixels,
            render_width,
            render_height,
            stylesheet_count,
            script_count,
            render_ms,
            Some(frame),
        ),
        None => (Vec::new(), 0, 0, stylesheet_count, script_count, render_ms, None),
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

/// Process a single fetch request.
fn process_request(queued: QueuedFetchRequest, dequeued_ms: u32, pool: &mut ConnPool) {
    let request_id = queued.request_id;
    let submitted_ms = queued.submitted_ms;
    pool.referrer = queued.referrer;
    pool.files = match queued.req {
        FetchRequest::Navigate { .. } | FetchRequest::NavigatePost { .. } => http::Files::HandOver,
        _ => http::Files::Read,
    };
    let req = queued.req;

    match req {
        FetchRequest::Xhr { job, .. } => {
            if let Some(loaded) = job.load() {
                deliver_xhr(loaded);
            }
        }
        FetchRequest::Navigate {
            tab_index,
            url,
            mut cookies,
            generation,
        } => {
            surf_net_log!("navigate: {}://{}{}", url.scheme, url.host, url.path);

            match http::fetch(&url, &mut cookies, pool) {
                Ok(mut response) => {
                    // Preserve the server response, including challenge pages.
                    // An alternate search provider requires a new user navigation.
                    stamp_worker_timing(
                        &mut response.timing,
                        request_id,
                        submitted_ms,
                        dequeued_ms,
                    );
                    enqueue_result(FetchResult::NavDone {
                        tab_index,
                        response,
                        url,
                        cookies,
                        generation,
                    });
                }
                Err(e) => {
                    enqueue_result(FetchResult::NavError {
                        tab_index,
                        unknown_host: matches!(e, FetchError::DnsFailure),
                        not_opened: refusal(&e, &url, None),
                        error_msg: fetch_error_msg(e),
                        generation,
                    });
                }
            }
        }

        FetchRequest::NavigatePost {
            tab_index,
            url,
            posted,
            mut cookies,
            generation,
        } => {
            surf_net_log!("navigate POST: {}://{}{}", url.scheme, url.host, url.path);

            match http::fetch_post(&url, &posted, &mut cookies, pool) {
                Ok(mut response) => {
                    stamp_worker_timing(
                        &mut response.timing,
                        request_id,
                        submitted_ms,
                        dequeued_ms,
                    );
                    enqueue_result(FetchResult::NavDone {
                        tab_index,
                        response,
                        url,
                        cookies,
                        generation,
                    });
                }
                Err(e) => {
                    enqueue_result(FetchResult::NavError {
                        tab_index,
                        unknown_host: matches!(e, FetchError::DnsFailure),
                        not_opened: refusal(&e, &url, Some(&posted)),
                        error_msg: fetch_error_msg(e),
                        generation,
                    });
                }
            }
        }

        FetchRequest::Css {
            link_serial,
            source_order,
            tab_index,
            href,
            url,
            generation,
        } => {
            if !PAGES.is_valid(generation) {
                return;
            }

            let key = cache_key(&url);

            // Check sub-resource cache first.
            if let Some((body_vec, headers_string)) = cache_get(&key) {
                surf_net_log!("CSS cache hit: {}", href);
                let css_text = crate::resources::decode_http_body(&body_vec, &headers_string);
                let css_text = crate::resources::resolve_css_resource_urls(&css_text, &url);
                let parsed = Some(DecodedCss {
                    sheet: libwebview::css::parse_stylesheet(&css_text),
    text: css_text,
                });
                enqueue_result(FetchResult::CssDone {
                    link_serial,
                    source_order,
                    tab_index,
                    href,
                    url,
                    body: body_vec,
                    headers: headers_string,
                    parsed,
                    timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                    from_cache: true,
                    generation,
                });
                return;
            }

            surf_net_log!("fetching CSS: {}", href);
            let mut css_cookies = CookieJar::new();
            match http::fetch_with_destination(
                &url,
                &mut css_cookies,
                pool,
                http::FetchDestination::Style,
            ) {
                Ok(mut resp) if resp.status >= 200 && resp.status < 400 => {
                    stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
                    if !resp.final_url.as_ref().is_some_and(|last| http::same_origin(last, &url)) {
                        resp.headers.push_str(&alloc::format!("\r\n{LEFT_ORIGIN}: 1\r\n"));
                    }
                    // Cache the response for future requests.
                    cache_put(key, resp.body.clone(), resp.headers.clone());
                    let css_text = crate::resources::decode_http_body(&resp.body, &resp.headers);
                    let css_text = crate::resources::resolve_css_resource_urls(&css_text, &url);
                    let parsed = Some(DecodedCss {
                        sheet: libwebview::css::parse_stylesheet(&css_text),
    text: css_text,
                    });
                    enqueue_result(FetchResult::CssDone {
                        link_serial,
                        source_order,
                        tab_index,
                        href,
                        url,
                        body: resp.body,
                        headers: resp.headers,
                        parsed,
                        timing: Some(resp.timing),
                        from_cache: false,
                        generation,
                    });
                }
                Ok(mut resp) => {
                    stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
                    surf_net_log!("CSS fetch failed: {} ({})", href, key);
                    // Do not leave the page stuck waiting forever on a failed
                    // stylesheet; the UI thread still needs a completion signal
                    // so it can decrement `pending_stylesheet_count`.
                    enqueue_result(FetchResult::CssDone {
                        link_serial,
                        source_order,
                        tab_index,
                        href,
                        url,
                        body: Vec::new(),
                        headers: resp.headers,
                        parsed: None,
                        timing: Some(resp.timing),
                        from_cache: false,
                        generation,
                    });
                }
                Err(_) => {
                    surf_net_log!("CSS fetch failed: {} ({})", href, key);
                    enqueue_result(FetchResult::CssDone {
                        link_serial,
                        source_order,
                        tab_index,
                        href,
                        url,
                        body: Vec::new(),
                        headers: String::new(),
                        parsed: None,
                        timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                        from_cache: false,
                        generation,
                    });
                }
            }
        }

        FetchRequest::Image {
            tab_index,
            src,
            url,
            target_width,
            target_height,
            priority,
            from_deferred,
            generation,
        } => {
            if !PAGES.is_valid(generation) {
                return;
            }

            let key = cache_key(&url);

            // A sprite is a document of symbol definitions. Decoding the
            // entire file into one bitmap loses the individual <use> targets.
            let decode = |body: Vec<u8>, headers: &str| {
                if src.starts_with(crate::svg_sprites::PREFIX) {
                    if body.len() <= crate::svg_sprites::MAX_BYTES
                        && crate::resources::is_svg(&src, headers)
                    {
                        return (None, body);
                    }
                    return (None, Vec::new());
                }
                let raster = decode_image_in_worker(
                    &src, &body, headers, target_width, target_height,
                );
                (raster, Vec::new())
            };
            // Check sub-resource cache first.
            if let Some((body_vec, headers_string)) = cache_get(&key) {
                surf_net_log!("image cache hit: {}", src);
                let encoded_len = body_vec.len();
                let (decoded_raster, body) = decode(body_vec, &headers_string);
                enqueue_result(FetchResult::ImageDone {
                    tab_index,
                    src,
                    url,
                    encoded_len,
                    body,
                    headers: headers_string,
                    decoded_raster,
                    priority,
                    from_deferred,
                    timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                    from_cache: true,
                    generation,
                });
                return;
            }

            match http::fetch_with_destination(
                &url,
                &mut CookieJar::new(),
                pool,
                http::FetchDestination::Image,
            ) {
                Ok(mut resp) if resp.status >= 200 && resp.status < 400 => {
                    stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
                    let is_svg = crate::resources::is_svg(&src, &resp.headers);
                    let encoded_len = resp.body.len();
                    if is_svg || encoded_len <= MAX_CACHEABLE_IMAGE_BODY_BYTES {
                        cache_put(key, resp.body.clone(), resp.headers.clone());
                    }
                    let (decoded_raster, body) = decode(resp.body, &resp.headers);
                    enqueue_result(FetchResult::ImageDone {
                        tab_index,
                        src,
                        url,
                        encoded_len,
                        body,
                        headers: resp.headers,
                        decoded_raster,
                        priority,
                        from_deferred,
                        timing: Some(resp.timing),
                        from_cache: false,
                        generation,
                    });
                }
                Ok(mut resp) => {
                    stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
                    // The record with the address may be left out of the log.
                    surf_net_log!("image fetch HTTP failure: status={} bytes={}", resp.status, resp.body.len());
                    surf_net_log!("image without picture: {}", src);
                    enqueue_result(FetchResult::ImageDone {
                        tab_index,
                        src,
                        url,
                        body: Vec::new(),
                        encoded_len: resp.body.len(),
                        headers: resp.headers,
                        decoded_raster: None,
                        priority,
                        from_deferred,
                        timing: Some(resp.timing),
                        from_cache: false,
                        generation,
                    });
                }
                Err(e) => {
                    surf_net_log!("image fetch failed: {}", fetch_error_msg(e));
                    surf_net_log!("image without picture: {}", src);
                    enqueue_result(FetchResult::ImageDone {
                        tab_index,
                        src,
                        url,
                        body: Vec::new(),
                        encoded_len: 0,
                        headers: String::new(),
                        decoded_raster: None,
                        priority,
                        from_deferred,
                        timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                        from_cache: false,
                        generation,
                    });
                }
            }
        }

        FetchRequest::Video { tab_index, node_id, src, url, generation } => {
            let response = http::fetch_with_destination(
                &url, &mut CookieJar::new(), pool, http::FetchDestination::Video,
            ).ok();
            enqueue_result(FetchResult::VideoDone { tab_index, node_id, src, url, response, generation });
        }
        FetchRequest::IframeSnapshot {
            tab_index,
            within,
            node_id,
            src,
            url,
            width,
            height,
            runs_scripts,
            saves_files,
            generation,
        } => {
            if !PAGES.is_valid(generation) {
                return;
            }

            // The generic subresource cache loses the final redirect
            // origin. Only unredirected frame documents use this namespace.
            let key = alloc::format!("frame:{}", cache_key(&url));
            if let Some((body, headers)) = cache_get(&key) {
                surf_net_log!("iframe cache hit: node={} {}", node_id, src);
                let body_len = body.len();
                let (
                    pixels,
                    render_width,
                    render_height,
                    stylesheet_count,
                    script_count,
                    render_ms,
                    child_frame,
                ) = render_iframe_snapshot_offthread(&url, &body, &headers, width, height, runs_scripts, pool);
                surf_net_log!(
                    "iframe rendered: node={} css={} scripts={} pixels={} render_ms={} src={}",
                    node_id,
                    stylesheet_count,
                    script_count,
                    pixels.len(),
                    render_ms,
                    src
                );
                enqueue_result(FetchResult::IframeSnapshotDone {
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
                    width,
                    height,
                    timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                    from_cache: true,
                    generation,
                });
                return;
            }

            surf_net_log!("fetching iframe: node={} {}", node_id, src);
            // Only the document itself, not what it needs.
            pool.files = http::Files::HandOver;
            let loaded = http::fetch_with_destination(
                &url,
                &mut CookieJar::new(),
                pool,
                http::FetchDestination::Document,
            );
            pool.files = http::Files::Read;
            match loaded {
                Ok(mut resp) if resp.status >= 200 && resp.status < 400 && resp.transfer.is_none() => {
                    stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
                    if resp.timing.redirects == 0 && resp.final_url.is_some() {
                        cache_put(key, resp.body.clone(), resp.headers.clone());
                    }
                    let body_len = resp.body.len();
                    let (
                        pixels,
                        render_width,
                        render_height,
                        stylesheet_count,
                        script_count,
                        render_ms,
                        child_frame,
                    ) = render_iframe_snapshot_offthread(
                        resp.final_url.as_ref().unwrap_or(&url),
                        &resp.body,
                        &resp.headers,
                        width,
                        height,
                        runs_scripts,
                        pool,
                    );
                    surf_net_log!(
                        "iframe rendered: node={} css={} scripts={} pixels={} render_ms={} src={}",
                        node_id,
                        stylesheet_count,
                        script_count,
                        pixels.len(),
                        render_ms,
                        src
                    );
                    enqueue_result(FetchResult::IframeSnapshotDone {
                        tab_index,
                        within,
                        node_id,
                        src,
                        url,
                        body_len,
                        child_frame: resp.final_url.as_ref().and(child_frame),
                        pixels,
                        render_width,
                        render_height,
                        stylesheet_count,
                        script_count,
                        render_ms,
                        width,
                        height,
                        timing: Some(resp.timing),
                        from_cache: false,
                        generation,
                    });
                }
                Ok(mut resp) => {
                    stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
                    surf_net_log!(
                        "iframe without a document: node={} status={} bytes={} src={}",
                        node_id,
                        resp.status,
                        resp.body.len(),
                        src
                    );
                    enqueue_result(FetchResult::IframeSnapshotDone {
                        tab_index,
                        within,
                        node_id,
                        src,
                        url,
                        body_len: resp.body.len(),
                        child_frame: None,
                        pixels: Vec::new(),
                        render_width: 0,
                        render_height: 0,
                        stylesheet_count: 0,
                        script_count: 0,
                        render_ms: 0,
                        width,
                        height,
                        timing: Some(resp.timing),
                        from_cache: false,
                        generation,
                    });
                    if saves_files && resp.transfer.is_some() && http::download::kept_from_frame(&resp.headers) {
                        enqueue_result(FetchResult::FrameFile { tab_index, response: resp, generation });
                    }
                }
                Err(e) => {
                    surf_net_log!(
                        "iframe fetch failed: node={} {} ({})",
                        node_id,
                        src,
                        fetch_error_msg(e)
                    );
                    enqueue_result(FetchResult::IframeSnapshotDone {
                        tab_index,
                        within,
                        node_id,
                        src,
                        url,
                        body_len: 0,
                        child_frame: None,
                        pixels: Vec::new(),
                        render_width: 0,
                        render_height: 0,
                        stylesheet_count: 0,
                        script_count: 0,
                        render_ms: 0,
                        width,
                        height,
                        timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                        from_cache: false,
                        generation,
                    });
                }
            }
        }

        FetchRequest::Font {
            tab_index,
            family,
            weight,
            italic,
            url,
            display,
            generation,
        } => {
            if !PAGES.is_valid(generation) {
                return;
            }

            let key = cache_key(&url);

            if let Some((body, _headers)) = cache_get(&key) {
                surf_net_log!("font cache hit: {}", family);
                enqueue_result(FetchResult::FontDone {
                    tab_index,
                    family,
                    weight,
                    italic,
                    url,
                    body,
                    display,
                    timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                    from_cache: true,
                    generation,
                });
                return;
            }

            match http::fetch_with_destination(
                &url,
                &mut CookieJar::new(),
                pool,
                http::FetchDestination::Font,
            ) {
                Ok(mut resp) if resp.status >= 200 && resp.status < 400 => {
                    stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
                    cache_put(key, resp.body.clone(), resp.headers.clone());
                    enqueue_result(FetchResult::FontDone {
                        tab_index,
                        family,
                        weight,
                        italic,
                        url,
                        body: resp.body,
                        display,
                        timing: Some(resp.timing),
                        from_cache: false,
                        generation,
                    });
                }
                Ok(mut resp) => {
                    stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
                    surf_net_log!(
                        "font fetch HTTP failure: status={} bytes={} family={}",
                        resp.status,
                        resp.body.len(),
                        family
                    );
                    enqueue_result(FetchResult::FontDone {
                        tab_index,
                        family,
                        weight,
                        italic,
                        url,
                        body: Vec::new(),
                        display,
                        timing: Some(resp.timing),
                        from_cache: false,
                        generation,
                    });
                }
                Err(e) => {
                    surf_net_log!("font fetch failed: {} ({})", family, fetch_error_msg(e));
                    enqueue_result(FetchResult::FontDone {
                        tab_index,
                        family,
                        weight,
                        italic,
                        url,
                        body: Vec::new(),
                        display,
                        timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                        from_cache: false,
                        generation,
                    });
                }
            }
        }

        FetchRequest::Script {
            tab_index,
            slot,
            src,
            url,
            generation,
        } => {
            if !PAGES.is_valid(generation) {
                return;
            }

            let key = cache_key(&url);

            if let Some((body, headers)) = cache_get(&key) {
                surf_net_log!("script cache hit: {}", src);
                enqueue_result(FetchResult::ScriptDone {
                    tab_index,
                    slot,
                    url,
                    body: body.to_vec(),
                    headers: String::from(headers),
                    timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                    from_cache: true,
                    generation,
                });
                return;
            }

            surf_net_log!("fetching script: {}", src);
            match http::fetch_with_destination(
                &url,
                &mut CookieJar::new(),
                pool,
                http::FetchDestination::Script,
            ) {
                Ok(mut resp) if resp.status >= 200 && resp.status < 400 => {
                    stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
                    surf_net_log!(
                        "script fetch OK: slot={} status={} bytes={} src={}",
                        slot,
                        resp.status,
                        resp.body.len(),
                        src
                    );
                    cache_put(key, resp.body.clone(), resp.headers.clone());
                    enqueue_result(FetchResult::ScriptDone {
                        tab_index,
                        slot,
                        url,
                        body: resp.body,
                        headers: resp.headers,
                        timing: Some(resp.timing),
                        from_cache: false,
                        generation,
                    });
                }
                Ok(mut resp) => {
                    stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
                    surf_net_log!(
                        "script fetch HTTP failure: slot={} status={} bytes={} src={}",
                        slot,
                        resp.status,
                        resp.body.len(),
                        src
                    );
                    enqueue_result(FetchResult::ScriptDone {
                        tab_index,
                        slot,
                        url,
                        body: Vec::new(),
                        headers: resp.headers,
                        timing: Some(resp.timing),
                        from_cache: false,
                        generation,
                    });
                }
                _ => {
                    surf_net_log!("script fetch failed: {} ({})", src, key);
                    // Send an empty body so the slot is filled and JS execution
                    // is not blocked forever waiting for this slot.
                    enqueue_result(FetchResult::ScriptDone {
                        tab_index,
                        slot,
                        url,
                        body: Vec::new(),
                        headers: String::new(),
                        timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                        from_cache: false,
                        generation,
                    });
                }
            }
        }

        FetchRequest::ModuleScript {
            tab_index,
            specifier,
            url,
            generation,
        } => {
            if !PAGES.is_valid(generation) {
                return;
            }

            let key = cache_key(&url);

            if let Some((body, headers)) = cache_get(&key) {
                surf_net_log!("module script cache hit: {}", specifier);
                enqueue_result(FetchResult::ModuleScriptDone {
                    tab_index,
                    specifier,
                    url,
                    body: body.to_vec(),
                    headers: String::from(headers),
                    timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                    from_cache: true,
                    generation,
                });
                return;
            }

            surf_net_log!("fetching module script: {}", specifier);
            match http::fetch_with_destination(
                &url,
                &mut CookieJar::new(),
                pool,
                http::FetchDestination::Script,
            ) {
                Ok(mut resp) if resp.status >= 200 && resp.status < 400 => {
                    stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
                    cache_put(key, resp.body.clone(), resp.headers.clone());
                    enqueue_result(FetchResult::ModuleScriptDone {
                        tab_index,
                        specifier,
                        url,
                        body: resp.body,
                        headers: resp.headers,
                        timing: Some(resp.timing),
                        from_cache: false,
                        generation,
                    });
                }
                Ok(mut resp) => {
                    stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
                    surf_net_log!(
                        "module script HTTP failure: status={} bytes={} specifier={}",
                        resp.status,
                        resp.body.len(),
                        specifier
                    );
                    enqueue_result(FetchResult::ModuleScriptDone {
                        tab_index,
                        specifier,
                        url,
                        body: Vec::new(),
                        headers: resp.headers,
                        timing: Some(resp.timing),
                        from_cache: false,
                        generation,
                    });
                }
                Err(e) => {
                    surf_net_log!(
                        "module script fetch failed: {} ({})",
                        specifier,
                        fetch_error_msg(e)
                    );
                    enqueue_result(FetchResult::ModuleScriptDone {
                        tab_index,
                        specifier,
                        url,
                        body: Vec::new(),
                        headers: String::new(),
                        timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                        from_cache: false,
                        generation,
                    });
                }
            }
        }
    }
}

/// Map a `FetchError` to a static error message string.
fn fetch_error_msg(e: FetchError) -> &'static str {
    match e {
        FetchError::InvalidUrl => "Invalid URL",
        FetchError::DnsFailure => "DNS lookup failed",
        FetchError::ConnectFailure => "Connection failed",
        FetchError::SendFailure => "Send failed",
        FetchError::NoResponse => "No response",
        FetchError::TooManyRedirects => "Too many redirects",
        FetchError::TlsHandshakeFailed => "TLS handshake failed",
        FetchError::Untrusted { .. } => "The server could not prove its identity",
    }
}

fn refusal(error: &FetchError, url: &Url, posted: Option<&http::Posted>) -> Box<Refusal> {
    let (host, cause) = match error {
        FetchError::Untrusted { host, code } => (host.clone(), Cause::Certificate(*code)),
        _ => (url.host.clone(), Cause::Connection(match error {
            FetchError::InvalidUrl => "This address is not valid.",
            FetchError::DnsFailure => "There is no server with this name, or this computer is not connected to the internet.",
            FetchError::ConnectFailure => "The server cannot be reached. It may be switched off, or this computer is not connected to the internet.",
            FetchError::TooManyRedirects => "The server only ever leads to other addresses and never to a page.",
            FetchError::TlsHandshakeFailed => "No secure connection to the server could be made.",
            _ => "The server ended the connection without an answer.",
        })),
    };
    Box::new(Refusal {
        host,
        asked: !matches!(cause, Cause::Certificate(code) if libtls::may_be_trusted(code)),
        cause,
        url: crate::ui::format_url(url),
        posted: posted.cloned(),
        replace: false,
        allowed: false,
    })
}
