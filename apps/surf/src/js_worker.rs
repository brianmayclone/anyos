// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Background JavaScript worker for Surf.
//!
//! Large scripts must not run on the UI thread. The UI detaches the DOM/JS
//! runtime bundle from a tab, submits it here, and later reattaches the result.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use anyos_std::ipc;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use libanyui_client as ui_lib;

pub(crate) enum JsWorkerJob {
    Script {
        debug: Option<alloc::sync::Arc<crate::debugger::Session>>,
        slot: usize,
        label: String,
        script_label: String,
        script: String,
    },
    EventSource {
        id: u64,
        notices: Vec<crate::event_source::Notice>,
    },
    WebSocket {
        id: u64,
        events: Vec<libwebview::js::websocket::Event>,
    },
    Timer {
        delta_ms: u64,
        callback_budget: usize,
    },
}

pub(crate) struct JsWorkerRequest {
    pub(crate) cancelled: alloc::sync::Arc<AtomicBool>,
    pub(crate) tab_index: usize,
    pub(crate) job: JsWorkerJob,
    pub(crate) state: libwebview::JsExecutionState,
    pub(crate) generation: u32,
}

pub(crate) enum JsWorkerResultKind {
    Script {
        slot: usize,
        label: String,
        script_label: String,
    },
    /// Events of an `EventSource` or a `WebSocket`.
    Stream,
    Timer {
        fired: usize,
    },
}

pub(crate) struct JsWorkerResult {
    pub(crate) tab_index: usize,
    pub(crate) kind: JsWorkerResultKind,
    pub(crate) state: libwebview::JsExecutionState,
    pub(crate) exec_ms: u32,
    pub(crate) generation: u32,
}

static REQUEST_LOCK: AtomicBool = AtomicBool::new(false);
static RESULT_LOCK: AtomicBool = AtomicBool::new(false);
static RESULT_NOTIFY_PENDING: AtomicBool = AtomicBool::new(false);
// Only the sleeping worker publishes a subscription. The event carries no
// request data. REQUEST_QUEUE remains the authoritative source of work.
static WAKE_CHANNEL: AtomicU32 = AtomicU32::new(0);
static WAITING_SUB: AtomicU32 = AtomicU32::new(0);
static ACTIVE_WORKERS: AtomicU32 = AtomicU32::new(0);
/// Identifies the worker that serves the queue. A worker replaced while it was
/// stuck in the script of an abandoned page finds another number and exits.
static WORKER_EPOCH: AtomicU32 = AtomicU32::new(0);
/// The number the newest serving worker took. A thread that starts late can
/// meet the number of its replacement, and only one of them may serve.
static CLAIMED_EPOCH: AtomicU32 = AtomicU32::new(0);
const JS_WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;

/// When the job at the head of the queue began to wait, or the running one
/// was taken. Written under `REQUEST_LOCK`.
static WAITING_SINCE: AtomicU32 = AtomicU32::new(0);
/// A queued job is taken within milliseconds while no other one runs.
const TAKEN_WITHIN_MS: u32 = 2000;
/// Repeats the report about a long job.
const LONG_JOB_MS: u32 = 5000;

static mut REQUEST_QUEUE: Option<VecDeque<JsWorkerRequest>> = None;
static mut RESULT_QUEUE: Option<Vec<JsWorkerResult>> = None;
/// Cancellation flag of the running job, guarded by `REQUEST_LOCK`.
static mut RUNNING: Option<Arc<AtomicBool>> = None;

fn acquire(lock: &AtomicBool) {
    while lock
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn release(lock: &AtomicBool) {
    lock.store(false, Ordering::Release);
}

pub(crate) fn init() {
    WAKE_CHANNEL.store(ipc::evt_chan_create("surf.js.worker"), Ordering::Release);
    acquire(&REQUEST_LOCK);
    acquire(&RESULT_LOCK);
    unsafe {
        REQUEST_QUEUE = Some(VecDeque::new());
        RESULT_QUEUE = Some(Vec::new());
    }
    release(&RESULT_LOCK);
    release(&REQUEST_LOCK);
}

extern "C" fn result_ready_cb(_userdata: u64) {
    RESULT_NOTIFY_PENDING.store(false, Ordering::Release);
    crate::handle_js_worker_results_ready();
}

fn notify_result_ready() {
    if RESULT_NOTIFY_PENDING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
        .is_ok()
    {
        ui_lib::marshal_dispatch(result_ready_cb, 0);
    }
}

pub(crate) fn submit(req: JsWorkerRequest) -> Result<(), JsWorkerRequest> {
    if !ensure_worker() {
        return Err(req);
    }
    acquire(&REQUEST_LOCK);
    unsafe {
        if let Some(queue) = REQUEST_QUEUE.as_mut() {
            if queue.is_empty() {
                WAITING_SINCE.store(anyos_std::sys::uptime_ms(), Ordering::Relaxed);
            }
            queue.push_back(req);
        }
    }
    let waiting = WAITING_SUB.swap(0, Ordering::AcqRel);
    release(&REQUEST_LOCK);
    if waiting != 0 {
        ipc::evt_chan_emit_to(WAKE_CHANNEL.load(Ordering::Acquire), waiting, &[0; 5]);
    }
    if ensure_worker() {
        Ok(())
    } else {
        acquire(&REQUEST_LOCK);
        let recovered = unsafe { REQUEST_QUEUE.as_mut().and_then(|queue| queue.pop_back()) };
        release(&REQUEST_LOCK);
        match recovered {
            Some(req) => Err(req),
            None => Ok(()),
        }
    }
}

/// Only for the UI thread, which also starts a worker for jobs left behind.
pub(crate) fn drain_results() -> Vec<JsWorkerResult> {
    acquire(&REQUEST_LOCK);
    let queued = unsafe { REQUEST_QUEUE.as_ref().is_some_and(|q| !q.is_empty()) };
    release(&REQUEST_LOCK);
    if queued {
        ensure_worker();
    }
    acquire(&RESULT_LOCK);
    let results = unsafe {
        RESULT_QUEUE
            .as_mut()
            .map(|queue| core::mem::replace(queue, Vec::new()))
            .unwrap_or_default()
    };
    release(&RESULT_LOCK);
    results
}

pub(crate) fn has_pending_activity() -> bool {
    acquire(&REQUEST_LOCK);
    // Work of an abandoned page never holds up the page that follows it.
    let running = unsafe { (*(&raw const RUNNING)).as_ref() }
        .is_some_and(|cancelled| !cancelled.load(Ordering::Relaxed));
    let request_pending = unsafe {
        REQUEST_QUEUE.as_ref().is_some_and(|q| q.iter().any(|req| !req.cancelled.load(Ordering::Relaxed)))
    };
    release(&REQUEST_LOCK);
    if running || request_pending {
        return true;
    }
    acquire(&RESULT_LOCK);
    let result_pending = unsafe { RESULT_QUEUE.as_ref().is_some_and(|q| !q.is_empty()) };
    release(&RESULT_LOCK);
    result_pending
}

/// A long native operation does not look at the cancellation flag. Leave a
/// worker caught in one to itself so that the next page gets a new one.
fn release_abandoned_worker() {
    acquire(&REQUEST_LOCK);
    let running = unsafe { &mut *(&raw mut RUNNING) };
    if running.as_ref().is_some_and(|cancelled| cancelled.load(Ordering::Relaxed)) {
        *running = None;
        WORKER_EPOCH.fetch_add(1, Ordering::SeqCst);
        ACTIVE_WORKERS.store(0, Ordering::SeqCst);
        crate::surf_log!("[surf] replacing the JS worker of an abandoned page");
    }
    release(&REQUEST_LOCK);
}

/// Look after the worker while its jobs are awaited. One that leaves the
/// queue alone is replaced, or no script of any page would ever run again.
pub(crate) fn watch() {
    RESULT_NOTIFY_PENDING.store(false, Ordering::Release);
    let now = anyos_std::sys::uptime_ms();
    acquire(&REQUEST_LOCK);
    let waited = now.wrapping_sub(WAITING_SINCE.load(Ordering::Relaxed));
    let running = unsafe { (*(&raw const RUNNING)).is_some() };
    let queued = unsafe { REQUEST_QUEUE.as_ref().map_or(0, |q| q.len()) };
    let ignored = !running && queued != 0 && waited >= TAKEN_WITHIN_MS;
    let long = running && waited >= LONG_JOB_MS;
    if ignored || long {
        WAITING_SINCE.store(now, Ordering::Relaxed);
    }
    if ignored {
        WORKER_EPOCH.fetch_add(1, Ordering::SeqCst);
        ACTIVE_WORKERS.store(0, Ordering::SeqCst);
    }
    release(&REQUEST_LOCK);
    if ignored {
        crate::surf_log!("[surf] JS worker left {} job(s) waiting for {} ms, replacing it", queued, waited);
        ensure_worker();
    } else if long {
        crate::surf_log!("[surf] JS worker is busy with one job for {} ms, {} waiting", waited, queued);
    }
}

/// Whether this worker still serves the queue after its job.
fn finish_job(epoch: u32) -> bool {
    acquire(&REQUEST_LOCK);
    let current = WORKER_EPOCH.load(Ordering::SeqCst) == epoch;
    if current {
        unsafe { RUNNING = None };
        WAITING_SINCE.store(anyos_std::sys::uptime_ms(), Ordering::Relaxed);
    }
    release(&REQUEST_LOCK);
    current
}

fn ensure_worker() -> bool {
    release_abandoned_worker();
    if ACTIVE_WORKERS
        .compare_exchange(0, 1, Ordering::SeqCst, Ordering::Relaxed)
        .is_err()
    {
        return true;
    }
    WORKER_EPOCH.fetch_add(1, Ordering::SeqCst);
    match anyos_std::process::Thread::spawn_with_stack(
        worker_entry,
        JS_WORKER_STACK_BYTES,
        "surf-js",
    ) {
        Ok(handle) => {
            crate::track_worker(handle, JS_WORKER_STACK_BYTES);
            anyos_std::println!(
                "[surf-js-worker {:>8}ms] worker thread started (stack={} bytes)",
                anyos_std::sys::uptime_ms(),
                JS_WORKER_STACK_BYTES
            );
            true
        }
        Err(_) => {
            ACTIVE_WORKERS.store(0, Ordering::SeqCst);
            anyos_std::println!(
                "[surf-js-worker {:>8}ms] ERROR: failed to spawn worker thread",
                anyos_std::sys::uptime_ms()
            );
            false
        }
    }
}

/// The next job, or whether this worker was replaced meanwhile.
fn take_request(sub: u32, epoch: u32) -> Result<Option<JsWorkerRequest>, ()> {
    acquire(&REQUEST_LOCK);
    if WORKER_EPOCH.load(Ordering::SeqCst) != epoch {
        release(&REQUEST_LOCK);
        return Err(());
    }
    let req = unsafe {
        REQUEST_QUEUE.as_mut().and_then(|queue| {
            if queue.is_empty() {
                None
            } else {
                queue.pop_front()
            }
        })
    };
    // Publish before unlocking to close the gap between checking the
    // queue and waiting. A pre-wait notification stays in the inbox.
    match &req {
        Some(req) => {
            WAITING_SINCE.store(anyos_std::sys::uptime_ms(), Ordering::Relaxed);
            unsafe { RUNNING = Some(req.cancelled.clone()) }
        }
        None => WAITING_SUB.store(sub, Ordering::Release),
    }
    release(&REQUEST_LOCK);
    Ok(req)
}

// A request submitted just before timeout keeps this worker alive. After
// publishing retirement under the queue lock only the UI can start a new
// worker, so handles always belong to the UI thread.
fn retire_if_idle(epoch: u32) -> bool {
    acquire(&REQUEST_LOCK);
    if WORKER_EPOCH.load(Ordering::SeqCst) != epoch {
        release(&REQUEST_LOCK);
        return true;
    }
    let idle = unsafe { REQUEST_QUEUE.as_ref().is_none_or(|q| q.is_empty()) };
    if idle {
        WAITING_SUB.store(0, Ordering::Release);
        ACTIVE_WORKERS.store(0, Ordering::SeqCst);
    }
    release(&REQUEST_LOCK);
    idle
}

fn push_result(result: JsWorkerResult) {
    acquire(&RESULT_LOCK);
    unsafe {
        if let Some(queue) = RESULT_QUEUE.as_mut() {
            queue.push(result);
        }
    }
    release(&RESULT_LOCK);
    notify_result_ready();
}

pub(crate) fn run_event_source_job(
    state: &mut libwebview::JsExecutionState,
    id: u64,
    notices: Vec<crate::event_source::Notice>,
    cancelled: &AtomicBool,
) {
    use crate::event_source::Notice;
    for notice in notices {
        if cancelled.load(Ordering::Relaxed) {
            break;
        }
        match notice {
            Notice::Open => state.event_source_opened(id),
            Notice::Data(bytes) => state.event_source_bytes(id, &bytes),
            Notice::Error(retry) => state.event_source_error(id, retry),
            Notice::Headers { .. } => {}
        }
    }
}

pub(crate) fn run_web_socket_job(
    state: &mut libwebview::JsExecutionState,
    id: u64,
    events: Vec<libwebview::js::websocket::Event>,
    cancelled: &AtomicBool,
) {
    for event in events {
        if cancelled.load(Ordering::Relaxed) {
            break;
        }
        state.socket_event(id, event);
    }
}

/// Freeing a large page takes long. Leave the queue to another worker first,
/// so that the page that follows does not wait for it.
fn free_abandoned(state: libwebview::JsExecutionState, epoch: u32) {
    acquire(&REQUEST_LOCK);
    if WORKER_EPOCH.load(Ordering::SeqCst) == epoch {
        unsafe { RUNNING = None };
        WAITING_SINCE.store(anyos_std::sys::uptime_ms(), Ordering::Relaxed);
        WORKER_EPOCH.fetch_add(1, Ordering::SeqCst);
        ACTIVE_WORKERS.store(0, Ordering::SeqCst);
    }
    release(&REQUEST_LOCK);
    notify_result_ready();
    let start_ms = anyos_std::sys::uptime_ms();
    drop(state);
    let ms = anyos_std::sys::uptime_ms().wrapping_sub(start_ms);
    if ms >= 100 {
        crate::surf_log!("[surf-perf] freed an abandoned page in {} ms", ms);
    }
}

fn worker_entry() {
    let epoch = WORKER_EPOCH.load(Ordering::SeqCst);
    if CLAIMED_EPOCH.swap(epoch, Ordering::SeqCst) == epoch {
        anyos_std::process::exit(0);
    }
    let channel = WAKE_CHANNEL.load(Ordering::Acquire);
    let sub = ipc::evt_chan_subscribe(channel, 0);
    let mut last_active = anyos_std::sys::uptime_ms();
    loop {
        let Ok(next) = take_request(sub, epoch) else { break };
        let Some(mut req) = next else {
            let elapsed = anyos_std::sys::uptime_ms().wrapping_sub(last_active);
            if elapsed >= 500 {
                if retire_if_idle(epoch) {
                    break;
                }
                continue;
            }
            if sub == 0 || channel == 0 {
                anyos_std::process::sleep(5);
            } else {
                ipc::evt_chan_wait(channel, sub, 500 - elapsed);
                ipc::evt_chan_poll(channel, sub, &mut [0; 5]);
            }
            continue;
        };
        if req.cancelled.load(Ordering::Relaxed) {
            free_abandoned(req.state, epoch);
            break;
        }
        req.state.set_cancellation(Some(req.cancelled.clone()));
        let start_ms = anyos_std::sys::uptime_ms();
        let layout_start = libwebview::JsExecutionState::forced_layout_ms();
        let kind = match req.job {
            JsWorkerJob::Script {
                debug,
                slot,
                label,
                script_label,
                script,
            } => {
                if let Some(session) = debug {
                    req.state.execute_script_with_hook(Some(slot), script, Some(alloc::boxed::Box::new(
                        move |line, depth| session.statement(line, depth)
                    )));
                } else {
                    req.state.execute_script_at(Some(slot), script);
                }
                JsWorkerResultKind::Script {
                    slot,
                    label,
                    script_label,
                }
            }
            JsWorkerJob::EventSource { id, notices } => {
                run_event_source_job(&mut req.state, id, notices, &req.cancelled);
                JsWorkerResultKind::Stream
            }
            JsWorkerJob::WebSocket { id, events } => {
                run_web_socket_job(&mut req.state, id, events, &req.cancelled);
                JsWorkerResultKind::Stream
            }
            JsWorkerJob::Timer {
                delta_ms,
                callback_budget,
            } => {
                let fired = req.state.run_worker_tasks(delta_ms, callback_budget);
                JsWorkerResultKind::Timer { fired }
            }
        };
        let script_end = anyos_std::sys::uptime_ms();
        if req.cancelled.load(Ordering::Relaxed) {
            if option_env!("SURF_TRACE_WORKERS").is_some() {
                crate::surf_log!("[surf] cancelled stale JS generation {}", req.generation);
            }
            free_abandoned(req.state, epoch);
            break;
        }
        req.state.set_cancellation(None);
        // Keep headless frame layout, SVG rasterization and pixel inspection
        // off the UI thread. The UI validates the generation before commit.
        let prepared = req.state.prepare_child_snapshots();
        last_active = anyos_std::sys::uptime_ms();
        let exec_ms = script_end.wrapping_sub(start_ms);
        if exec_ms >= 250 {
            crate::surf_log!("[surf-perf] long script task: tab={} exec_ms={} layout_ms={} timer={}",
                req.tab_index, exec_ms, libwebview::JsExecutionState::forced_layout_ms().wrapping_sub(layout_start), matches!(&kind, JsWorkerResultKind::Timer { .. }));
        }
        if option_env!("SURF_TRACE_WORKERS").is_some() && prepared != 0 {
            crate::surf_log!(
                "[surf-perf] JS worker prepared {} frames: tab={} render_ms={}",
                prepared,
                req.tab_index,
                last_active.wrapping_sub(script_end)
            );
        }
        let current = finish_job(epoch);
        push_result(JsWorkerResult {
            tab_index: req.tab_index,
            kind,
            state: req.state,
            exec_ms,
            generation: req.generation,
        });
        if !current {
            break;
        }
    }
    if sub != 0 {
        ipc::evt_chan_unsubscribe(channel, sub);
    }
    anyos_std::process::exit(0);
}
