//! XHR and fetch transport crosses the worker boundary. JS objects never do.
use super::fetch::progress::Delivery;
use super::{
    get_bridge,
    http::{Prepared, Reply},
};
use alloc::{
    boxed::Box,
    rc::Rc,
    sync::{Arc, Weak},
    vec::Vec,
};
use core::{
    cell::RefCell,
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, Ordering},
};
use libjs::{JsValue, Vm};

const MAX_PENDING: usize = 4096;

/// Single producer, single consumer. A null result on completion is a
/// transport failure. Aborting drops the receiver, even during a fetch.
#[derive(Default)]
struct Response {
    ready: AtomicBool,
    reply: AtomicPtr<Reply>,
    // At most one unread prefix per job. A busy JS loop naturally
    // coalesces later chunks, and completion always carries the full body.
    progress: AtomicPtr<Reply>,
}

impl Response {
    fn take(&self) -> Option<Reply> {
        Self::take_from(&self.reply)
    }

    fn take_from(cell: &AtomicPtr<Reply>) -> Option<Reply> {
        let reply = cell.swap(ptr::null_mut(), Ordering::AcqRel);
        if reply.is_null() {
            return None;
        }
        // SAFETY: the single producer publishes an owned Box. swap transfers exclusive
        // ownership to the first consumer, including cleanup after abort.
        Some(*unsafe { Box::from_raw(reply) })
    }
}

impl Drop for Response {
    fn drop(&mut self) {
        drop(self.take());
        drop(Self::take_from(&self.progress));
    }
}

/// A validated transport operation. Dropping an unstarted job delivers
/// an error if its owning request is still waiting for a result.
pub struct XhrJob {
    request: Option<Prepared>,
    response: Weak<Response>,
    streaming: bool,
}

impl XhrJob {
    pub fn url(&self) -> &str {
        self.request.as_ref().unwrap().url()
    }

    pub fn is_live(&self) -> bool {
        self.response.strong_count() != 0
    }

    pub fn run(self) {
        if let Some(loaded) = self.load() {
            loaded.deliver();
        }
    }

    /// Load the response. A thread with a stack of 8 MiB may call
    /// [`Loaded::prepare`] before [`Loaded::deliver`].
    pub fn load(mut self) -> Option<Loaded> {
        if self.is_live() {
            let script = self.request.as_ref().unwrap().loads_script();
            let request = self.request.take().unwrap();
            let reply = if self.streaming {
                let mut sent = 0;
                request.run_with_progress(Some(&mut |mut reply, body| {
                    let Some(slot) = self.response.upgrade() else { return false };
                    if body.len() <= sent || !slot.progress.load(Ordering::Acquire).is_null() {
                        return true;
                    }
                    reply.response.body = body[sent..].to_vec();
                    sent = body.len();
                    slot.progress.store(Box::into_raw(Box::new(reply)), Ordering::Release);
                    true
                }))
            } else {
                request.run()
            };
            return Some(Loaded { reply: reply?, script, job: self });
        }
        None
    }
}

/// A response on its way to the document.
pub struct Loaded {
    reply: Reply,
    script: bool,
    /// Dropped last, which announces the response.
    job: XhrJob,
}

impl Loaded {
    /// Whether preparing saves the document more than handing over costs.
    pub fn is_large_script(&self) -> bool {
        self.script && self.reply.response.body.len() >= 32 * 1024 && (200..300).contains(&self.reply.response.status)
    }

    pub fn prepare(&mut self) {
        if self.job.is_live() {
            self.reply.script = Some(libjs::prepared::Prepared::new(&alloc::string::String::from_utf8_lossy(&self.reply.response.body)));
        }
    }

    pub fn deliver(self) {
        let Self { reply, job, .. } = self;
        if let Some(slot) = job.response.upgrade() {
            slot.reply.store(Box::into_raw(Box::new(reply)), Ordering::Release);
        }
    }
}

impl Drop for XhrJob {
    fn drop(&mut self) {
        if let Some(slot) = self.response.upgrade() {
            slot.ready.store(true, Ordering::Release);
        }
    }
}

// Only the document loop owns these JS references. The network worker
// receives a validated request and a weak reference to its response slot.
pub(super) enum Target {
    Xhr(JsValue),
    Script { script: JsValue, ordered: bool },
    Fetch { promise: JsValue, signal: JsValue, delivery: Delivery },
    Chunk { promise: JsValue, delivery: Delivery },
    /// A subresource of the document, not of a script.
    Late(u32),
}

impl Target {
    pub(super) fn complete(self, vm: &mut Vm, reply: Option<Reply>) -> JsValue {
        match self {
            Self::Xhr(xhr) => super::xhr::complete_on(vm, xhr, reply),
            Self::Script { script, .. } => super::element::complete_external_script(vm, script, reply),
            Self::Fetch { promise, delivery, .. } => delivery.finish(vm, promise, reply),
            Self::Late(_) => JsValue::Undefined,
            Self::Chunk { promise, delivery } => delivery.chunk(vm, promise, reply.unwrap()),
        }
    }
}

#[derive(Clone)]
pub(super) struct Queue {
    pending: Rc<RefCell<Vec<(Target, Arc<Response>)>>>,
    submit: fn(XhrJob),
}

impl Queue {
    pub(super) fn new(submit: fn(XhrJob)) -> Self {
        Self {
            pending: Rc::new(RefCell::new(Vec::new())),
            submit,
        }
    }

    /// An empty queue with the same transport.
    pub(super) fn another(&self) -> Self {
        Self::new(self.submit)
    }

    pub(super) fn pending(&self) -> bool {
        !self.pending.borrow().is_empty()
    }

    pub(super) fn scripts_pending(&self) -> bool {
        self.pending.borrow().iter().any(|(target, _)| matches!(target, Target::Script { .. }))
    }

    pub(super) fn submit(&self, target: Target, request: Option<Prepared>) -> bool {
        if self.pending.borrow().len() >= MAX_PENDING {
            return false;
        }
        let slot = Arc::new(Response::default());
        let job = XhrJob {
            request,
            response: Arc::downgrade(&slot),
            streaming: matches!(target, Target::Fetch { .. }),
        };
        self.pending.borrow_mut().push((target, slot));
        match job.request {
            Some(Prepared::Local(_)) => job.run(),
            Some(_) => (self.submit)(job),
            None => {}
        }
        true
    }

    pub(super) fn delivery(&self, response: &JsValue) -> Option<Delivery> {
        self.pending.borrow().iter().find_map(|(target, _)| match target {
            Target::Fetch { delivery, .. } if delivery.contains(response) => Some(delivery.clone()),
            _ => None,
        })
    }

    /// Whether [`Queue::next`] has something to deliver right away.
    pub(super) fn ready(&self) -> bool {
        Self::first_ready(&self.pending.borrow()).is_some()
    }

    fn first_ready(pending: &[(Target, Arc<Response>)]) -> Option<usize> {
        // Dynamic classic scripts with async=false may fetch concurrently,
        // but only the first such script may execute. Other requests can
        // still complete while it is outstanding.
        let mut ordered_pending = false;
        pending.iter().position(|(target, slot)| {
            if matches!(target, Target::Script { ordered: true, .. }) {
                if ordered_pending {
                    return false;
                }
                ordered_pending = true;
            }
            slot.ready.load(Ordering::Acquire) || !slot.progress.load(Ordering::Acquire).is_null()
        })
    }

    pub(super) fn next(&self) -> Option<(Target, Option<Reply>)> {
        let mut pending = self.pending.borrow_mut();
        // A cancelled reader must not retire a still-active clone.
        pending.retain(|(target, _)| !matches!(target,
            Target::Fetch { delivery, .. } if delivery.cancelled()));
        let index = Self::first_ready(&pending)?;
        if let (Target::Fetch { promise, delivery, .. }, slot) = &pending[index] {
            if let Some(reply) = Response::take_from(&slot.progress) {
                let target = Target::Chunk { promise: promise.clone(), delivery: delivery.clone() };
                // A continuously producing Fetch must not starve other
                // requests. Only rotate Fetch, keeping ordered scripts stable.
                let pending_fetch = pending.remove(index);
                pending.push(pending_fetch);
                return Some((target, Some(reply)));
            }
        }
        let (target, slot) = pending.remove(index);
        Some((target, slot.take()))
    }
}

pub(super) fn queue(vm: &mut Vm) -> Option<Queue> {
    get_bridge(vm)?.http_get.as_ref()?.xhr.clone()
}

/// Retire the document-owned slots before rejecting. Network workers
/// hold only weak references, so a late reply cannot settle them again.
pub(super) fn abort_fetches(vm: &mut Vm, signal: &JsValue, reason: &JsValue) {
    let Some(queue) = queue(vm) else { return };
    let mut promises = Vec::new();
    queue.pending.borrow_mut().retain(|(target, _)| {
        if let Target::Fetch { promise, signal: owner, delivery } = target {
            if owner.strict_eq(signal) {
                promises.push((promise.clone(), delivery.clone()));
                return false;
            }
        }
        true
    });
    for (promise, delivery) in promises {
        delivery.error(vm, reason.clone());
        libjs::vm::native_promise::settle_host_promise(vm, &promise, Err(reason.clone()));
    }
}

pub(super) fn cancel(vm: &mut Vm) {
    if let Some(queue) = queue(vm) {
        queue
            .pending
            .borrow_mut()
            .retain(|(target, _)| !matches!(target, Target::Xhr(xhr) if xhr.strict_eq(&vm.current_this)));
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use crate::{
        html,
        js::{JsRuntime, ScriptResponse},
    };

    #[test]
    fn intermediate_page_navigates_once_after_a_valid_classic_script() {
        let url = "https://example.test/next";
        for path in ["denied", "html", "allowed"] {
            let dom = html::parse("<html><head></head><body></body></html>");
            let mut rt = JsRuntime::new();
            rt.set_script_transport(url, |req| {
                assert!(req.destination == crate::js::Destination::Script && req.cross_origin);
                assert_eq!(req.origin.as_deref(), Some("https://example.test"));
                let origin = if req.url.ends_with("/denied") { "https://other.test" } else { "*" };
                let mime = if req.url.ends_with("/html") { "text/html" } else { "text/javascript" };
                Some(ScriptResponse {
                    status: 200,
                    headers: vec![
                        ("content-type".into(), mime.into()),
                        ("access-control-allow-origin".into(), origin.into()),
                        ("x-content-type-options".into(), "nosniff".into()),
                    ],
                    body: b"location.replace('/images/search?first=1&q=rust')".to_vec(),
                    ..Default::default()
                })
            });
            rt.set_xhr_worker(XhrJob::run);
            rt.execute_script_sources(&dom, url, &[format!(r#"
                var s = document.createElement('script');
                s.crossOrigin = 'anonymous';
                s.src = 'https://cdn.test/{path}';
                document.head.appendChild(s);
            "#)]);
            assert!(rt.take_pending_navigation_requests().is_empty());
            rt.tick_with_budget(&dom, 16, 2);
            let nav = rt.take_pending_navigation_requests();
            if path == "allowed" {
                assert_eq!(nav.len(), 1);
                assert!(nav[0].replace);
                assert_eq!(nav[0].url, "/images/search?first=1&q=rust");
            } else {
                assert!(nav.is_empty());
            }
            rt.tick_with_budget(&dom, 16, 2);
            assert!(rt.take_pending_navigation_requests().is_empty());
        }
    }

    #[test]
    fn short_transport_bursts_leave_room_for_due_timers() {
        let dom = html::parse("<body></body>");
        let mut rt = JsRuntime::new();
        let url = "https://example.test/";
        rt.set_script_transport(url, |_| Some(ScriptResponse {
            status: 204,
            ..Default::default()
        }));
        rt.set_xhr_worker(XhrJob::run);
        rt.execute_script_sources(&dom, url, &[String::from(r#"
            window.results = 0;
            window.timers = 0;
            for (let i=0; i<20; ++i) fetch('/ok').then(() => window.results++);
            for (let i=0; i<5; ++i) setTimeout(() => window.timers++, 0);
        "#)]);
        assert_eq!(rt.tick_with_budget(&dom, 16, 1), 1);
        assert_eq!(rt.tick_with_http_burst(&dom, 16, 4, 6), 10);
        assert_eq!(rt.eval_with_dom("results+','+timers", &dom).to_js_string(), "9,2");
        assert_eq!(rt.tick_with_budget(&dom, 16, 4), 4);
        assert_eq!(rt.eval_with_dom("results+','+timers", &dom).to_js_string(), "11,4");
    }

    #[test]
    fn fetch_abort_preserves_the_reason_and_retires_only_matching_jobs() {
        std::thread_local! {
            static WORK: RefCell<Vec<XhrJob>> = const { RefCell::new(Vec::new()) };
        }
        let dom = html::parse("<body></body>");
        let mut rt = JsRuntime::new();
        let url = "https://example.test/";
        rt.set_script_transport(url, |req| {
            assert_eq!(req.url, "https://example.test/live");
            Some(ScriptResponse { status: 204, ..Default::default() })
        });
        rt.set_xhr_worker(|job| WORK.with(|q| q.borrow_mut().push(job)));
        rt.execute_script_sources(&dom, url, &[String::from(r#"
            const c = new AbortController(), why = {message: "cancel"};
            const s = c.signal;
            window.log = "";
            const removed = () => window.log += "bad";
            s.addEventListener("abort", removed);
            s.removeEventListener("abort", removed);
            s.addEventListener("abort", e => {
                if (e.target === s && s.aborted && s.reason === why) window.log += "L";
            });
            s.onabort = () => window.log += "H";
            fetch(new Request("/queued", {signal:s})).catch(e => window.log += e === why ? "Q" : "bad");
            fetch("/live").then(r => window.log += r.status);
            c.abort(why);
            c.abort("ignored");
            try { s.throwIfAborted(); } catch(e) { if(e === why) window.log += "T"; }
            fetch("/late", {signal:s}).catch(e => window.log += e === why ? "P" : "bad");
            fetch("/default", {signal:AbortSignal.abort()}).catch(e => window.log += e.name);
        "#)]);
        let jobs = WORK.with(|q| core::mem::take(&mut *q.borrow_mut()));
        assert_eq!(jobs.len(), 2);
        assert!(!jobs[0].is_live());
        assert!(jobs[1].is_live());
        for job in jobs {
            job.run();
        }
        rt.tick_with_budget(&dom, 16, 8);
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "LHTQPAbortError204");
    }

    #[test]
    fn abort_timeout_fires_on_the_document_loop_and_ignores_invalid_receivers() {
        let dom = html::parse("<body></body>");
        let mut rt = JsRuntime::new();
        let url = "https://example.test/";
        rt.execute_script_sources(&dom, url, &[String::from(r#"
            const c = new AbortController();
            const t = AbortSignal.timeout(10);
            window.log = "";
            try { c.abort.call({}); } catch(e) { window.log += e.name; }
            if (t instanceof AbortSignal && t instanceof EventTarget && !t.aborted)
                window.log += ":waiting";
            t.onabort = () => window.log += ":" + t.reason.name;
        "#)]);
        rt.tick_with_budget(&dom, 5, 8);
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "TypeError:waiting");
        rt.tick_with_budget(&dom, 6, 8);
        rt.tick_with_budget(&dom, 20, 8);
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "TypeError:waiting:TimeoutError");
    }

    #[test]
    fn composed_and_request_signals_follow_the_first_abort() {
        let dom = html::parse("<body></body>");
        let mut rt = JsRuntime::new();
        let base = "https://example.test/";
        rt.execute_script_sources(&dom, base, &[String::from(r#"
            const a = new AbortController(), b = new AbortController();
            const t = AbortSignal.any([a.signal, b.signal, a.signal]);
            const u = AbortSignal.any([t, b.signal]);
            const r = new Request('/test', {signal: u});
            const copy = r.clone(), reason = {why: 'done'};
            window.log = "";
            a.signal.onabort = () => window.log += copy.signal.aborted ? "A" : "bad";
            t.onabort = () => window.log += "T";
            u.onabort = () => window.log += "U";
            r.signal.onabort = () => window.log += "R";
            copy.signal.onabort = () => window.log += "C";
            a.abort(reason);
            b.abort(2);
            window.log += [t.reason === reason, u.reason === reason, r.signal !== u,
                copy.signal !== r.signal, copy.signal.reason === reason,
                new Request("/").signal instanceof AbortSignal,
                AbortSignal.any([b.signal, a.signal]).reason === 2].every(Boolean);
        "#)]);
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "ATURCtrue");
    }

    #[test]
    fn fetch_runs_off_thread_and_settles_only_on_the_document_loop() {
        std::thread_local! {
            static WORK: RefCell<Vec<XhrJob>> = const { RefCell::new(Vec::new()) };
        }
        let dom = html::parse("<body></body>");
        let mut rt = JsRuntime::new();
        let url = "https://example.test/";
        rt.set_script_transport(url, |req| {
            assert!(!req.url.ends_with("/stale"));
            Some(ScriptResponse {
                status: 404,
                body: b"missing".to_vec(),
                ..Default::default()
            })
        });
        rt.set_xhr_worker(|job| WORK.with(|q| q.borrow_mut().push(job)));
        rt.execute_script_sources(&dom, url, &[String::from(r#"
            window.log = "";
            fetch("/missing").then(r => { window.log += r.status; return r.text(); })
                .then(body => window.log += body);
            fetch("https://other.test/denied").catch(() => window.log += "C");
            fetch("/dropped").catch(() => window.log += "D");
        "#)]);
        let mut jobs = WORK.with(|q| core::mem::take(&mut *q.borrow_mut()));
        assert_eq!(jobs.len(), 3);
        drop(jobs.pop());
        std::thread::spawn(move || {
            for job in jobs {
                job.run();
            }
        }).join().unwrap();
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "");
        rt.tick_with_budget(&dom, 16, 1);
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "404missing");
        rt.tick_with_budget(&dom, 16, 2);
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "404missingCD");
        rt.eval_with_dom("fetch('/stale')", &dom);
        rt.reset();
        WORK.with(|q| {
            let job = q.borrow_mut().pop().unwrap();
            assert!(!job.is_live());
            job.run();
        });
        assert!(!rt.has_pending_js_work());
    }

    #[test]
    fn xhr_delivers_only_to_the_live_request_on_its_document_loop() {
        std::thread_local! {
            static WORK: RefCell<Vec<XhrJob>> = const { RefCell::new(Vec::new()) };
        }
        let dom = html::parse("<body></body>");
        let mut rt = JsRuntime::new();
        let url = "https://example.test/";
        rt.set_script_transport(url, |req| {
            assert!(!req.url.ends_with("/stale"));
            Some(ScriptResponse {
                status: 200,
                body: b"ok".to_vec(),
                ..Default::default()
            })
        });
        rt.set_xhr_worker(|job| WORK.with(|q| q.borrow_mut().push(job)));
        rt.execute_script_sources(
            &dom,
            url,
            &[String::from(
                r#"
            window.log = "";
            function get(url, asyncFlag) {
                const x = new XMLHttpRequest();
                x.open("GET", url, asyncFlag);
                x.onload = () => window.log += x.responseText;
                x.onerror = () => window.log += "E";
                x.send();
                return x;
            }
            get("/sync", false);
            var first = get("/stale", true);
            first.abort();
            var second = get("/stale", true);
            second.open("GET", "/other");
            get("/live", true);
            get("https://other.test/denied", true);
        "#,
            )],
        );
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "ok");
        let jobs = WORK.with(|q| core::mem::take(&mut *q.borrow_mut()));
        assert_eq!(jobs.len(), 4);
        std::thread::spawn(move || {
            for job in jobs {
                job.run();
            }
        })
        .join()
        .unwrap();
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "ok");
        rt.tick_with_budget(&dom, 16, 1);
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "okok");
        rt.tick_with_budget(&dom, 16, 1);
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "okokE");
        rt.eval_with_dom("get('/stale', true)", &dom);
        rt.reset();
        WORK.with(|q| {
            let job = q.borrow_mut().pop().unwrap();
            assert!(!job.is_live());
            job.run();
        });
        assert!(!rt.has_pending_js_work());
    }
}
