//! One pending request per document. Only an opaque ticket leaves the realm.
use super::{events, get_bridge, JsValue, Vm};
use crate::WebView;
use alloc::rc::Rc;
use core::{cell::Cell, sync::atomic::{AtomicU64, Ordering}};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PrintJob(u64);

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Requested,
    Scheduled,
    Active(PrintJob),
}

#[derive(Default, Clone)]
pub(super) struct Requests(Rc<Cell<Phase>>);

impl Requests {
    fn request(&self) {
        if self.0.get() == Phase::Idle {
            self.0.set(Phase::Requested);
        }
    }
}

pub(super) fn request(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    if let Some(bridge) = get_bridge(vm) {
        bridge.printing.request();
    }
    JsValue::Undefined
}

impl WebView {
    /// Invalidate outstanding callbacks without notifying a replacement page.
    pub fn discard_print(&self) {
        self.js_runtime.printing.0.set(Phase::Idle);
    }

    /// Queue the same request as window.print from a host command.
    pub fn request_print(&self) {
        self.js_runtime.printing.request();
    }

    /// Claim a request once for delivery after the current event or script.
    pub fn schedule_print(&self) -> bool {
        let phase = &self.js_runtime.printing.0;
        if phase.get() != Phase::Requested || self.dom_val.is_none() {
            return false;
        }
        phase.set(Phase::Scheduled);
        true
    }

    pub fn printing(&self) -> bool {
        matches!(self.js_runtime.printing.0.get(), Phase::Active(_) | Phase::Scheduled)
    }

    pub fn owns_print(&self, job: PrintJob) -> bool {
        self.js_runtime.printing.0.get() == Phase::Active(job)
    }

    fn print_notice(&mut self, name: &str) {
        let Some(mut dom) = self.dom_val.take() else { return };
        self.sync_native_form_controls_into_dom(&mut dom);
        self.js_runtime.prepare_for_load(&dom, &self.current_url);
        self.js_runtime.run_with_dom(&dom, |engine| events::window_notice(engine.vm(), name));
        if !self.js_runtime.mutations.is_empty() {
            self.flush_pending_mutations(&mut dom);
        }
        self.dom_val = Some(dom);
    }

    /// The host must drain navigation and validate the original page again
    /// after this call, before showing the dialog.
    pub fn begin_print(&mut self) -> Option<PrintJob> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if self.js_runtime.printing.0.get() != Phase::Scheduled || self.dom_val.is_none() {
            return None;
        }
        let job = PrintJob(NEXT.fetch_add(1, Ordering::Relaxed));
        self.js_runtime.printing.0.set(Phase::Active(job));
        self.print_notice("beforeprint");
        Some(job)
    }

    /// Keep the re-entry guard through afterprint and its microtasks.
    pub fn finish_print(&mut self, job: PrintJob) -> bool {
        if !self.owns_print(job) || self.dom_val.is_none() {
            return false;
        }
        self.print_notice("afterprint");
        self.js_runtime.printing.0.set(Phase::Idle);
        true
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    fn page() -> WebView {
        let mut view = WebView::new_headless(400, 200);
        view.set_html(r#"<title>T</title><body><script>
            window.addEventListener('beforeprint',()=>{document.title+='B';window.print()});
            window.addEventListener('afterprint',()=>{document.title+='A';window.print()});
            window.print();window.print();
        </script>"#);
        assert!(view.schedule_print());
        assert!(!view.schedule_print());
        view
    }

    #[test]
    fn print_completion_follows_the_original_document_once() {
        let (mut a, mut b) = (page(), page());
        let first = a.begin_print().unwrap();
        let other = b.begin_print().unwrap();
        assert!(!a.finish_print(other));
        assert!(b.finish_print(other));
        assert_eq!(b.get_title().as_deref(), Some("TBA"));
        assert_eq!(a.get_title().as_deref(), Some("TB"));
        assert!(a.finish_print(first));
        assert!(!a.schedule_print());
        a.request_print();
        assert!(a.schedule_print());
        let next = a.begin_print().unwrap();
        assert!(!a.finish_print(first));
        assert!(a.finish_print(next));
        assert_eq!(a.get_title().as_deref(), Some("TBABA"));
    }

    #[test]
    fn print_handlers_can_navigate_without_reopening_the_dialog() {
        for event in ["beforeprint", "afterprint"] {
            let mut view = WebView::new_headless(400, 200);
            view.set_url("https://site.test/a");
            view.set_html(&alloc::format!(r#"<body><script>
                window.addEventListener('{event}',()=>{{ window.print(); location.assign('/next'); }});
                window.print();
            </script>"#));
            assert!(view.schedule_print());
            let job = view.begin_print().unwrap();
            if event == "afterprint" {
                assert!(view.finish_print(job));
            }
            assert_eq!(view.take_pending_navigation_requests().len(), 1);
            view.discard_print();
            assert!(!view.finish_print(job));
            assert!(!view.schedule_print());
        }
    }

    #[test]
    fn socket_and_stream_work_resume_after_print_cancellation() {
        use crate::js::websocket::Event;
        let mut view = WebView::new_headless(400, 200);
        view.set_url("https://site.test/a");
        view.set_html(r#"<title>T</title><body><script>
            window.addEventListener('afterprint', () => document.title += 'A');
            const socket = new WebSocket('/socket'), stream = new EventSource('/events');
            socket.addEventListener('message', e => document.title += e.data);
            stream.addEventListener('message', e => document.title += e.data);
            window.print();
        </script>"#);
        let socket = view.js_runtime().take_socket_connects()[0].id;
        let stream = view.js_runtime().take_event_source_connects()[0].id;
        assert!(view.schedule_print());
        assert!(view.take_js_execution_state().is_none());
        let job = view.begin_print().unwrap();
        assert!(view.take_js_execution_state().is_none());
        assert!(view.finish_print(job));
        let mut worker = view.take_js_execution_state().unwrap();
        worker.socket_event(socket, Event::Open { protocol: "test".into() });
        worker.socket_event(socket, Event::Text("W".into()));
        view.finish_js_execution_state(worker);
        let mut worker = view.take_js_execution_state().unwrap();
        worker.event_source_opened(stream);
        worker.event_source_bytes(stream, b"data: S\n\n");
        view.finish_js_execution_state(worker);
        assert_eq!(view.get_title().as_deref(), Some("TAWS"));
        view.request_print();
        assert!(view.schedule_print());
        let next = view.begin_print().unwrap();
        assert!(view.finish_print(next));
        assert_eq!(view.get_title().as_deref(), Some("TAWSA"));
    }

    #[test]
    fn replacement_document_does_not_inherit_the_print_dialog() {
        let mut a = page();
        let first = a.begin_print().unwrap();
        a.set_html("<title>replacement</title>");
        assert!(!a.finish_print(first));
        assert!(!a.printing());
        assert_eq!(a.get_title().as_deref(), Some("replacement"));
    }
}
