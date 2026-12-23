//! WebSocket connections of the open pages.
//!
//! Each connection has a thread of its own (`http::web_socket`), so neither a
//! slow server nor a quiet one holds up the browser. The UI thread only moves
//! events to the script worker and the page's messages to the connection.

use crate::http::CookieJar;
use crate::mailbox::Mailbox;
use crate::tab::PageLoadPhase;
use alloc::{collections::VecDeque, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};
use libwebview::js::websocket::{Command, Connect, Event};

/// Open connections of the whole browser.
const MAX_SOCKETS: usize = 64;

struct Job {
    request: Connect,
    cookies: CookieJar,
    inbox: Arc<Mailbox<Event>>,
    outbox: Arc<Mailbox<Command>>,
}

static JOB_LOCK: AtomicBool = AtomicBool::new(false);
static mut JOBS: VecDeque<Job> = VecDeque::new();

fn with_jobs<T>(f: impl FnOnce(&mut VecDeque<Job>) -> T) -> T {
    while JOB_LOCK.swap(true, Ordering::Acquire) {
        core::hint::spin_loop();
    }
    let result = f(unsafe { &mut *core::ptr::addr_of_mut!(JOBS) });
    JOB_LOCK.store(false, Ordering::Release);
    result
}

fn worker() {
    let Some(job) = with_jobs(|jobs| jobs.pop_front()) else {
        return;
    };
    crate::http::web_socket(
        &job.request,
        &job.cookies,
        &job.inbox.cancelled,
        || job.outbox.with_queue(|queue| queue.pop_front()),
        |event| job.inbox.push(event),
    );
}

pub struct Socket {
    generation: u32,
    id: u64,
    inbox: Arc<Mailbox<Event>>,
    outbox: Arc<Mailbox<Command>>,
    /// Taken from the inbox, but the script worker had no room.
    pending: Vec<Event>,
}

impl Socket {
    /// Runs on the UI thread: a thread ends with the one that started it.
    fn open(generation: u32, request: Connect, cookies: &CookieJar, allowed: bool) -> Self {
        let socket = Self {
            generation,
            id: request.id,
            inbox: Arc::new(Mailbox::new()),
            outbox: Arc::new(Mailbox::new()),
            pending: Vec::new(),
        };
        if !allowed {
            socket.inbox.push(Event::failure());
            return socket;
        }
        with_jobs(|jobs| {
            jobs.push_back(Job {
                request,
                cookies: cookies.clone(),
                inbox: socket.inbox.clone(),
                outbox: socket.outbox.clone(),
            })
        });
        const STACK: usize = 1024 * 1024;
        match anyos_std::process::Thread::spawn_with_stack(worker, STACK, "surf-websocket") {
            Ok(thread) => crate::track_worker(thread, STACK),
            Err(_) => {
                with_jobs(|jobs| jobs.retain(|job| !Arc::ptr_eq(&job.inbox, &socket.inbox)));
                socket.inbox.push(Event::failure());
            }
        }
        socket
    }
}

impl Drop for Socket {
    /// The thread says goodbye to the server and closes the connection.
    fn drop(&mut self) {
        self.inbox.cancelled.store(true, Ordering::Release);
    }
}

/// A secure page may only talk to secure servers, except on this machine.
fn may_connect(request: &Connect) -> bool {
    let host = request.url.split("://").nth(1).unwrap_or("").split(['/', ':', '?']).next().unwrap_or("");
    !request.origin.starts_with("https:")
        || request.url.starts_with("wss:")
        || matches!(host, "localhost" | "127.0.0.1")
}

/// Pass on what the scripts of tab `index` asked for since the last call.
pub(crate) fn pump(index: usize) {
    let st = crate::state();
    let Some(tab) = st.tabs.get_mut(index) else {
        return;
    };
    // The worker holds the page's runtime; it is asked again afterwards.
    if tab.js_worker_busy || matches!(tab.load_state.phase, PageLoadPhase::FetchingDocument) {
        return;
    }
    let generation = tab.load_state.generation;
    for request in tab.webview.js_runtime().take_socket_connects() {
        let allowed = may_connect(&request) && st.sockets.len() < MAX_SOCKETS;
        st.sockets.push(Socket::open(generation, request, &st.cookies, allowed));
    }
    for (id, command) in tab.webview.js_runtime().take_socket_commands() {
        if let Some(socket) = st.sockets.iter().find(|s| s.id == id) {
            socket.outbox.with_queue(|queue| queue.push_back(command));
        }
    }
    if st.socket_timer == 0 && !st.sockets.is_empty() {
        st.socket_timer = libanyui_client::set_timer(50, poll);
    }
}

fn poll() {
    for index in 0..crate::state().tabs.len() {
        pump(index);
    }
    let mut waiting = Vec::new();
    let mut served = Vec::new();
    for mut socket in core::mem::take(&mut crate::state().sockets) {
        let st = crate::state();
        // Dropping the socket of a page that was left ends its connection.
        let Some(index) = st.tabs.iter().position(|tab| tab.load_state.generation_matches(socket.generation)) else {
            continue;
        };
        let tab = &mut st.tabs[index];
        if matches!(tab.load_state.phase, PageLoadPhase::FetchingDocument) {
            continue;
        }
        if tab.js_worker_busy {
            waiting.push(socket);
            continue;
        }
        while socket.pending.len() < 16 {
            let Some(event) = socket.inbox.with_queue(|queue| queue.pop_front()) else {
                break;
            };
            socket.pending.push(event);
        }
        if socket.pending.is_empty() {
            waiting.push(socket);
            continue;
        }
        let Some(state) = tab.webview.take_js_execution_state() else {
            waiting.push(socket);
            continue;
        };
        tab.js_worker_busy = true;
        let ended = socket.pending.iter().any(|event| matches!(event, Event::Closed { .. }));
        let request = crate::js_worker::JsWorkerRequest {
            cancelled: tab.load_state.cancelled.clone(),
            tab_index: index,
            job: crate::js_worker::JsWorkerJob::WebSocket {
                id: socket.id,
                events: core::mem::take(&mut socket.pending),
            },
            state,
            generation: socket.generation,
        };
        match crate::js_worker::submit(request) {
            Ok(()) => {
                crate::ensure_js_worker_poll_timer();
                if !ended {
                    served.push(socket);
                }
            }
            Err(request) => {
                let tab = &mut crate::state().tabs[index];
                tab.webview.finish_js_execution_state(request.state);
                tab.js_worker_busy = false;
                if let crate::js_worker::JsWorkerJob::WebSocket { events, .. } = request.job {
                    socket.pending = events;
                }
                waiting.push(socket);
            }
        }
    }
    let st = crate::state();
    // A busy socket goes to the end, so the others of its page get a turn.
    st.sockets.extend(waiting);
    st.sockets.extend(served);
    if st.sockets.is_empty() && st.socket_timer != 0 {
        crate::defer_kill_timer(st.socket_timer);
        st.socket_timer = 0;
    }
}
