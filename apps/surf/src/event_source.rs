//! Background transport for server-sent events.
//!
//! Each stream has a dedicated worker, so an idle HTTP response never occupies
//! a normal resource-fetch lane. Only the UI thread calls the JS runtime.

use crate::http::{CookieJar, Url};
use alloc::{collections::VecDeque, string::String, sync::Arc, vec::Vec};
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, Ordering},
};

#[path = "event_source_queue.rs"]
mod queue;

pub enum Notice {
    Headers { url: Url, headers: String },
    Open,
    Data(Vec<u8>),
    Error(bool),
}

struct Mailbox {
    lock: AtomicBool,
    cancelled: AtomicBool,
    notices: UnsafeCell<VecDeque<Notice>>,
}

// The queue is accessed only while holding lock.
unsafe impl Sync for Mailbox {}

impl Mailbox {
    fn new() -> Self {
        Self {
            lock: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            notices: UnsafeCell::new(VecDeque::new()),
        }
    }

    fn with_queue<T>(&self, f: impl FnOnce(&mut VecDeque<Notice>) -> T) -> T {
        while self.lock.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        let result = f(unsafe { &mut *self.notices.get() });
        self.lock.store(false, Ordering::Release);
        result
    }

    fn push(&self, mut notice: Notice) -> bool {
        while !self.cancelled.load(Ordering::Acquire) {
            match self.with_queue(|pending| queue::enqueue(pending, notice)) {
                Ok(()) => return true,
                Err(pending) => notice = pending,
            }
            anyos_std::process::sleep(20);
        }
        false
    }
}

struct Job {
    url: Url,
    cookies: CookieJar,
    last_id: String,
    mailbox: Arc<Mailbox>,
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
    let mailbox = &job.mailbox;
    let retry = crate::http::event_stream(
        &job.url,
        &job.cookies,
        &job.last_id,
        &mailbox.cancelled,
        |notice| mailbox.push(notice),
    );
    mailbox.push(Notice::Error(retry));
}

pub struct Stream {
    pub generation: u32,
    pub id: u64,
    url: Option<Url>,
    mailbox: Option<Arc<Mailbox>>,
    retry_at: Option<u32>,
    retry_pending: bool,
    pending: Vec<Notice>,
}

impl Stream {
    pub fn new(generation: u32, id: u64, url: Option<Url>) -> Self {
        Self {
            generation,
            id,
            url,
            mailbox: None,
            retry_at: None,
            retry_pending: false,
            pending: Vec::new(),
        }
    }

    pub fn start(&mut self, cookies: &CookieJar, last_id: String) {
        self.retry_at = None;
        let mailbox = Arc::new(Mailbox::new());
        let Some(url) = self.url.clone() else {
            mailbox.push(Notice::Error(false));
            self.mailbox = Some(mailbox);
            return;
        };
        with_jobs(|jobs| {
            jobs.push_back(Job {
                url,
                cookies: cookies.clone(),
                last_id,
                mailbox: mailbox.clone(),
            })
        });
        const STACK: usize = 1024 * 1024;
        match anyos_std::process::Thread::spawn_with_stack(worker, STACK, "surf-event-source") {
            Ok(thread) => crate::track_worker(thread, STACK),
            Err(_) => {
                with_jobs(|jobs| jobs.retain(|job| !Arc::ptr_eq(&job.mailbox, &mailbox)));
                mailbox.push(Notice::Error(false));
            }
        }
        self.mailbox = Some(mailbox);
    }

    pub fn next(&self) -> Option<Notice> {
        self.mailbox.as_ref()?.with_queue(|queue| queue.pop_front())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(mailbox) = &self.mailbox {
            mailbox.cancelled.store(true, Ordering::Release);
        }
    }
}

pub(crate) fn connect_pending(index: usize) {
    let st = crate::state();
    let Some(tab) = st.tabs.get_mut(index) else {
        return;
    };
    if tab.js_worker_busy
        || matches!(
            tab.load_state.phase,
            crate::tab::PageLoadPhase::FetchingDocument
        )
    {
        return;
    }
    let generation = tab.load_state.generation;
    let base = tab.current_url.clone();
    let requests = tab.webview.js_runtime().take_event_source_connects();
    let closes = tab.webview.js_runtime().take_event_source_closes();
    st.event_streams
        .retain(|stream| stream.generation != generation || !closes.contains(&stream.id));
    for req in requests {
        if closes.contains(&req.id) {
            continue;
        }
        let parsed = crate::http::parse_url(&req.url).ok();
        let allowed = parsed
            .as_ref()
            .zip(base.as_ref())
            .is_some_and(|(url, base)| {
                url.scheme == base.scheme
                    && url.port == base.port
                    && url.host.eq_ignore_ascii_case(&base.host)
            });
        // Even policy failures dispatch asynchronously so an error handler
        // observes the same navigation/render scheduling as a network error.
        let active_count = st
            .event_streams
            .iter()
            .filter(|stream| stream.url.is_some())
            .count();
        let url = if allowed && active_count < 32 {
            parsed
        } else {
            None
        };
        let mut stream = Stream::new(generation, req.id, url);
        stream.start(&st.cookies, req.last_event_id);
        st.event_streams.push(stream);
    }
    if st.event_stream_timer == 0 && !st.event_streams.is_empty() {
        st.event_stream_timer = libanyui_client::set_timer(50, poll);
    }
}

fn poll() {
    for index in 0..crate::state().tabs.len() {
        connect_pending(index);
    }
    let streams = core::mem::take(&mut crate::state().event_streams);
    let mut keep = Vec::new();
    let mut dispatched = Vec::new();
    for mut stream in streams {
        let st = crate::state();
        let Some(index) = st
            .tabs
            .iter()
            .position(|tab| tab.load_state.generation_matches(stream.generation))
        else {
            continue;
        };
        if st.tabs[index].js_worker_busy {
            keep.push(stream);
            continue;
        }
        if matches!(
            st.tabs[index].load_state.phase,
            crate::tab::PageLoadPhase::FetchingDocument
        ) {
            continue;
        }
        if !st.tabs[index]
            .webview
            .js_runtime()
            .event_source_active(stream.id)
        {
            continue;
        }
        if stream.retry_pending {
            let retry_ms = st.tabs[index]
                .webview
                .js_runtime()
                .event_source_retry_ms(stream.id)
                .min(0x7fff_ffff) as u32;
            stream.retry_at = Some(anyos_std::sys::uptime_ms().wrapping_add(retry_ms));
            stream.retry_pending = false;
        }
        if let Some(due) = stream.retry_at {
            if anyos_std::sys::uptime_ms().wrapping_sub(due) < 0x8000_0000 {
                let last_id = st.tabs[index]
                    .webview
                    .js_runtime()
                    .event_source_last_id(stream.id);
                stream.start(&st.cookies, last_id);
            }
        }
        // Drain a bounded batch only after the previous worker job has
        // returned this page's DOM. If worker allocation fails, preserve the
        // batch in the stream for the next poll instead of running JS inline.
        if stream.pending.is_empty() {
            for _ in 0..16 {
                let Some(notice) = stream.next() else {
                    break;
                };
                match notice {
                    // The network worker has already applied Set-Cookie to
                    // the shared session, before delivering any events.
                    Notice::Headers { .. } => {}
                    other => stream.pending.push(other),
                }
            }
        }
        if stream.pending.is_empty() {
            keep.push(stream);
            continue;
        }

        let Some(js_state) = st.tabs[index].webview.take_js_execution_state() else {
            keep.push(stream);
            continue;
        };
        st.tabs[index].js_worker_busy = true;
        let terminal = stream
            .pending
            .iter()
            .any(|notice| matches!(notice, Notice::Error(false)));
        let retry = stream
            .pending
            .iter()
            .any(|notice| matches!(notice, Notice::Error(true)));
        let request = crate::js_worker::JsWorkerRequest {
            cancelled: st.tabs[index].load_state.cancelled.clone(),
            tab_index: index,
            job: crate::js_worker::JsWorkerJob::EventSource {
                id: stream.id,
                notices: core::mem::take(&mut stream.pending),
            },
            state: js_state,
            generation: stream.generation,
        };
        match crate::js_worker::submit(request) {
            Ok(()) => {
                crate::ensure_js_worker_poll_timer();
                if !terminal {
                    stream.retry_pending = retry;
                    dispatched.push(stream);
                }
            }
            Err(request) => {
                let st = crate::state();
                st.tabs[index]
                    .webview
                    .finish_js_execution_state(request.state);
                st.tabs[index].js_worker_busy = false;
                if let crate::js_worker::JsWorkerJob::EventSource { notices, .. } = request.job {
                    stream.pending = notices;
                }
                keep.push(stream);
            }
        }
    }
    let st = crate::state();
    st.event_streams.extend(keep);
    // Other streams on the same page get the next opportunity to claim its
    // single JS runtime when a busy stream keeps receiving data.
    st.event_streams.extend(dispatched);
    // A message callback can construct another source, even if its own
    // stream just closed. Drain these before deciding the timer is idle.
    for index in 0..st.tabs.len() {
        connect_pending(index);
    }
    let st = crate::state();
    if st.event_streams.is_empty() && st.event_stream_timer != 0 {
        crate::defer_kill_timer(st.event_stream_timer);
        st.event_stream_timer = 0;
    }
}
