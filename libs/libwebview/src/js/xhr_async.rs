//! XHR transport crosses the worker boundary. JS objects never do.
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

const MAX_PENDING: usize = 256;

/// Single producer, single consumer. A null result on completion is a
/// transport failure. Aborting drops the receiver, even during a fetch.
#[derive(Default)]
struct Response {
    ready: AtomicBool,
    reply: AtomicPtr<Reply>,
}

impl Response {
    fn take(&self) -> Option<Reply> {
        let reply = self.reply.swap(ptr::null_mut(), Ordering::AcqRel);
        if reply.is_null() {
            return None;
        }
        // SAFETY: run publishes exactly one Box. swap transfers exclusive
        // ownership to the first consumer, including cleanup after abort.
        Some(*unsafe { Box::from_raw(reply) })
    }
}

impl Drop for Response {
    fn drop(&mut self) {
        drop(self.take());
    }
}

/// A validated transport operation. Dropping an unstarted job delivers
/// an error if its owning request is still waiting for a result.
pub struct XhrJob {
    request: Option<Prepared>,
    response: Weak<Response>,
}

impl XhrJob {
    pub fn url(&self) -> &str {
        self.request.as_ref().unwrap().url()
    }

    pub fn is_live(&self) -> bool {
        self.response.strong_count() != 0
    }

    pub fn run(mut self) {
        if self.is_live() {
            let reply = self.request.take().and_then(Prepared::run);
            if let (Some(slot), Some(reply)) = (self.response.upgrade(), reply) {
                slot.reply
                    .store(Box::into_raw(Box::new(reply)), Ordering::Release);
            }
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

#[derive(Clone)]
pub(super) struct Queue {
    pending: Rc<RefCell<Vec<(JsValue, Arc<Response>)>>>,
    submit: fn(XhrJob),
}

impl Queue {
    pub(super) fn new(submit: fn(XhrJob)) -> Self {
        Self {
            pending: Rc::new(RefCell::new(Vec::new())),
            submit,
        }
    }

    pub(super) fn pending(&self) -> bool {
        !self.pending.borrow().is_empty()
    }

    pub(super) fn submit(&self, target: JsValue, request: Option<Prepared>) -> bool {
        if self.pending.borrow().len() >= MAX_PENDING {
            return false;
        }
        let slot = Arc::new(Response::default());
        let job = XhrJob {
            request,
            response: Arc::downgrade(&slot),
        };
        self.pending.borrow_mut().push((target, slot));
        if job.request.is_some() {
            (self.submit)(job);
        }
        true
    }

    pub(super) fn next(&self) -> Option<(JsValue, Option<Reply>)> {
        let mut pending = self.pending.borrow_mut();
        let index = pending
            .iter()
            .position(|(_, slot)| slot.ready.load(Ordering::Acquire))?;
        let (target, slot) = pending.remove(index);
        Some((target, slot.take()))
    }
}

pub(super) fn queue(vm: &mut Vm) -> Option<Queue> {
    get_bridge(vm)?.http_get.as_ref()?.xhr.clone()
}

pub(super) fn cancel(vm: &mut Vm) {
    if let Some(queue) = queue(vm) {
        queue
            .pending
            .borrow_mut()
            .retain(|(target, _)| !target.strict_eq(&vm.current_this));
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
