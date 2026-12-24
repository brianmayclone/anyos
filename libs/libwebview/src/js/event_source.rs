//! EventSource and the incremental UTF-8 server-sent event stream parser.

use super::{arg_string, event_target, get_bridge, JsRuntime};
use crate::dom::Dom;
use alloc::{rc::Rc, string::String, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};
use libjs::{vm::native_fn, JsValue, Vm};

const MAX_EVENT_BYTES: usize = 1024 * 1024;
const MAX_EVENT_ID_BYTES: usize = 8 * 1024;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct PendingEventSourceConnect {
    pub id: u64,
    pub url: String,
    pub with_credentials: bool,
    pub last_event_id: String,
}

#[derive(Default)]
pub(super) struct EventSources {
    connects: Vec<PendingEventSourceConnect>,
    closes: Vec<u64>,
    sources: Vec<Source>,
}

struct Source {
    id: u64,
    target: JsValue,
    origin: String,
    parser: Parser,
}

#[derive(Default)]
struct Parser {
    line: Vec<u8>,
    data: String,
    event: String,
    last_id: Rc<str>,
    pending_id: Rc<str>,
    oversized_line: bool,
    oversized_event: bool,
    retry: Option<u64>,
    skip_lf: bool,
    started: bool,
}

struct Message {
    event: String,
    data: String,
    last_id: Rc<str>,
}

impl Parser {
    fn reset_stream(&mut self) {
        self.line.clear();
        self.data.clear();
        self.event.clear();
        self.skip_lf = false;
        self.started = false;
        self.pending_id = self.last_id.clone();
        self.oversized_line = false;
        self.oversized_event = false;
    }

    fn feed(&mut self, bytes: &[u8]) -> Vec<Message> {
        let mut messages = Vec::new();
        for &byte in bytes {
            if core::mem::take(&mut self.skip_lf) && byte == b'\n' {
                continue;
            }
            if byte == b'\r' || byte == b'\n' {
                self.skip_lf = byte == b'\r';
                self.finish_line(&mut messages);
            } else if self.line.len() < MAX_EVENT_BYTES {
                self.line.push(byte);
            } else {
                self.oversized_line = true;
            }
        }
        messages
    }

    fn finish_line(&mut self, messages: &mut Vec<Message>) {
        let bytes = core::mem::take(&mut self.line);
        if core::mem::take(&mut self.oversized_line) {
            self.started = true;
            self.oversized_event = true;
            self.data.clear();
            return;
        }
        let line = String::from_utf8_lossy(&bytes);
        let line = if !core::mem::replace(&mut self.started, true) {
            line.strip_prefix('\u{feff}').unwrap_or(&line)
        } else {
            &line
        };
        if line.is_empty() {
            if core::mem::take(&mut self.oversized_event) {
                self.data.clear();
                self.event.clear();
                self.pending_id = self.last_id.clone();
                return;
            }
            self.last_id = self.pending_id.clone();
            if !self.data.is_empty() {
                self.data.pop();
                messages.push(Message {
                    event: if self.event.is_empty() {
                        "message".into()
                    } else {
                        core::mem::take(&mut self.event)
                    },
                    data: core::mem::take(&mut self.data),
                    last_id: self.last_id.clone(),
                });
            }
            self.event.clear();
            return;
        }
        if self.oversized_event {
            return;
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => self.event = value.into(),
            "data"
                if self
                    .data
                    .len()
                    .saturating_add(value.len())
                    .saturating_add(1)
                    <= MAX_EVENT_BYTES =>
            {
                self.data.push_str(value);
                self.data.push('\n');
            }
            "data" => {
                self.oversized_event = true;
                self.data.clear();
            }
            // The identifier is reflected in a reconnect request header.
            "id" if !value.contains('\0') && value.len() <= MAX_EVENT_ID_BYTES => {
                self.pending_id = value.into();
            }
            "retry" if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {
                if let Ok(ms) = value.parse::<u64>() {
                    self.retry = Some(ms);
                }
            }
            _ => {}
        }
    }
}

pub(super) fn constructor(vm: &mut Vm) -> JsValue {
    let parent = vm.get_global("window").get_property("EventTarget");
    let parent_proto = match &parent {
        JsValue::Function(function) => function.borrow().prototype.clone(),
        _ => None,
    };
    let ctor = super::window::make_native_constructor(vm, "EventSource", construct, parent_proto);
    let proto = match &ctor {
        JsValue::Function(function) => function.borrow().prototype.clone(),
        _ => None,
    };
    if let Some(proto) = proto {
        let mut proto = proto.borrow_mut();
        event_target::install(&mut proto);
        proto.set("close".into(), native_fn("close", close));
        for (name, value) in [("CONNECTING", 0.0), ("OPEN", 1.0), ("CLOSED", 2.0)] {
            proto.set(name.into(), JsValue::Number(value));
            ctor.set_property(name.into(), JsValue::Number(value));
        }
    }
    ctor
}

fn construct(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !vm.is_in_constructor_call() {
        vm.throw_native(vm.make_type_error("EventSource requires new"));
        return JsValue::Undefined;
    }
    let argument = arg_string(vm, args, 0);
    let url = super::http::resolve_request_url(vm, &argument);
    if args.is_empty() || !(url.starts_with("http://") || url.starts_with("https://")) {
        vm.throw_native(vm.make_type_error("Invalid EventSource URL"));
        return JsValue::Undefined;
    }
    let with_credentials = args
        .get(1)
        .is_some_and(|v| v.get_property("withCredentials").to_boolean());
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let target = vm.current_this.clone();
    let JsValue::Object(instance) = &target else {
        return JsValue::Undefined;
    };
    let mut obj = instance.borrow_mut();
    obj.internal_tag = Some("EventSource".into());
    obj.set("readyState".into(), JsValue::Number(0.0));
    obj.set("url".into(), JsValue::String(url.clone().into()));
    obj.set("withCredentials".into(), JsValue::Bool(with_credentials));
    for name in ["onopen", "onmessage", "onerror"] {
        obj.set(name.into(), JsValue::Null);
    }
    drop(obj);
    target.set_hidden_property("__eventSourceId".into(), JsValue::Number(id as f64));
    if let Some(bridge) = get_bridge(vm) {
        let mut sources = bridge.event_sources.borrow_mut();
        let origin = super::extract_origin(&url);
        sources.connects.push(PendingEventSourceConnect {
            id,
            url,
            with_credentials,
            last_event_id: String::new(),
        });
        sources.sources.push(Source {
            id,
            target: target.clone(),
            origin,
            parser: Parser::default(),
        });
    }
    target
}

fn close(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let id = vm.current_this.get_property("__eventSourceId").to_number() as u64;
    vm.current_this
        .set_property("readyState".into(), JsValue::Number(2.0));
    if let Some(bridge) = get_bridge(vm) {
        let mut sources = bridge.event_sources.borrow_mut();
        sources.sources.retain(|s| s.id != id);
        sources.connects.retain(|s| s.id != id);
        if !sources.closes.contains(&id) {
            sources.closes.push(id);
        }
    }
    JsValue::Undefined
}

impl JsRuntime {
    pub fn take_event_source_connects(&mut self) -> Vec<PendingEventSourceConnect> {
        core::mem::take(&mut self.event_sources.borrow_mut().connects)
    }
    pub fn take_event_source_closes(&mut self) -> Vec<u64> {
        core::mem::take(&mut self.event_sources.borrow_mut().closes)
    }
    pub fn event_source_active(&self, id: u64) -> bool {
        self.event_sources
            .borrow()
            .sources
            .iter()
            .any(|s| s.id == id)
    }
    pub fn event_source_last_id(&self, id: u64) -> String {
        self.event_sources
            .borrow()
            .sources
            .iter()
            .find(|s| s.id == id)
            .map(|s| String::from(s.parser.last_id.as_ref()))
            .unwrap_or_default()
    }
    pub fn event_source_retry_ms(&self, id: u64) -> u64 {
        self.event_sources
            .borrow()
            .sources
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.parser.retry)
            .unwrap_or(3000)
    }

    pub fn event_source_opened(&mut self, dom: &Dom, id: u64) {
        let target = self.event_source_target(id);
        if let Some(target) = target {
            target.set_property("readyState".into(), JsValue::Number(1.0));
            self.deliver_event_source(dom, target, "open", None, "");
        }
    }
    pub fn event_source_bytes(&mut self, dom: &Dom, id: u64, bytes: &[u8]) {
        let (messages, origin) = {
            let mut sources = self.event_sources.borrow_mut();
            let Some(source) = sources.sources.iter_mut().find(|s| s.id == id) else {
                return;
            };
            (source.parser.feed(bytes), source.origin.clone())
        };
        for message in messages {
            let Some(target) = self.event_source_target(id) else {
                break;
            };
            self.deliver_event_source(dom, target, &message.event.clone(), Some(message), &origin);
        }
    }
    pub fn event_source_error(&mut self, dom: &Dom, id: u64, retry: bool) {
        let Some(target) = self.event_source_target(id) else {
            return;
        };
        target.set_property(
            "readyState".into(),
            JsValue::Number(if retry { 0.0 } else { 2.0 }),
        );
        {
            let mut sources = self.event_sources.borrow_mut();
            if retry {
                if let Some(source) = sources.sources.iter_mut().find(|s| s.id == id) {
                    source.parser.reset_stream();
                }
            } else {
                sources.sources.retain(|s| s.id != id);
            }
        }
        self.deliver_event_source(dom, target, "error", None, "");
    }

    fn event_source_target(&self, id: u64) -> Option<JsValue> {
        self.event_sources
            .borrow()
            .sources
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.target.clone())
    }

    fn deliver_event_source(
        &mut self,
        dom: &Dom,
        target: JsValue,
        name: &str,
        message: Option<Message>,
        origin: &str,
    ) {
        self.run_with_dom(dom, |engine| {
            let vm = engine.vm();
            vm.steps = 0;
            let evt = if let Some(message) = message {
                let event = super::window::messages::event(
                    vm,
                    target.clone(),
                    JsValue::String(message.data.into()),
                );
                event.set_property("type".into(), JsValue::String(name.into()));
                super::window::messages::set_field(&event, "lastEventId",
                    JsValue::String(String::from(message.last_id.as_ref()).into()),
                );
                super::window::messages::set_field(&event, "origin", JsValue::String(origin.into()));
                event
            } else {
                super::build_event_object(
                    vm,
                    name,
                    &super::EventData::None,
                    target.clone(),
                    false,
                    false,
                )
            };
            let prev = core::mem::replace(&mut vm.current_this, target);
            event_target::dispatch_event(vm, name, evt);
            vm.current_this = prev;
            vm.drain_microtasks();
            JsValue::Undefined
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_handles_split_utf8_crlf_bom_and_named_messages() {
        let mut parser = Parser::default();
        let input =
            "\u{feff}: comment\r\nid: 42\r\nretry: 500\nevent: state\ndata: ä\ndata: next\n\n";
        let mut messages = Vec::new();
        for byte in input.bytes() {
            messages.extend(parser.feed(&[byte]));
        }
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].event, "state");
        assert_eq!(messages[0].data, "ä\nnext");
        assert_eq!(messages[0].last_id.as_ref(), "42");
        assert_eq!(parser.retry, Some(500));
        assert!(parser.feed(b"data: incomplete").is_empty());
        parser.reset_stream();
        let messages = parser.feed(b"data:\n\n");
        assert_eq!(messages[0].data, "");
        assert_eq!(messages[0].last_id.as_ref(), "42");
    }

    #[test]
    fn reconnect_preserves_only_complete_event_ids() {
        let mut parser = Parser::default();
        assert!(parser.feed(b"id: old\n\n").is_empty());
        assert!(parser.feed(b"id: ne").is_empty());
        assert!(parser.feed(b"w\ndata: incomplete\n").is_empty());
        assert_eq!(parser.last_id.as_ref(), "old");
        parser.reset_stream();
        let messages = parser.feed(b"data: again\n\n");
        assert_eq!(messages[0].last_id.as_ref(), "old");
        let messages = parser.feed(b"id:\ndata: reset\n\n");
        assert_eq!(messages[0].last_id.as_ref(), "");
    }

    #[test]
    fn oversized_event_is_discarded_until_separator() {
        let mut parser = Parser::default();
        parser.feed(b"data: ");
        parser.feed(&alloc::vec![b'x'; MAX_EVENT_BYTES + 1]);
        let messages = parser.feed(b"\ndata: ignored\n\ndata: valid\n\n");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].data, "valid");
    }

    #[test]
    fn event_source_dispatches_named_events_in_document_context() {
        let dom = crate::html::parse("<html><body><p id='output'></p></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "http://example.com/page", &[
            String::from("var source = new EventSource('/events'); var received = ''; var sawSecond = false; var sawMicrotask = false; var shapeOk = source instanceof EventSource && source instanceof EventTarget && EventSource.OPEN === 1 && window.EventSource === EventSource; source.addEventListener('state', e => { received = e.data + ':' + e.lastEventId; document.getElementById('output').textContent = received; Promise.resolve().then(() => { sawMicrotask = true; }); }); source.addEventListener('state', e => { sawSecond = e.target === source && e instanceof MessageEvent; });")
        ]);
        let requests = runtime.take_event_source_connects();
        assert_eq!(requests.len(), 1);
        let id = requests[0].id;
        assert_eq!(requests[0].url, "http://example.com/events");
        runtime.event_source_opened(&dom, id);
        runtime.event_source_bytes(&dom, id, b"id: 1\nevent: state\ndata: ready\n\n");
        assert_eq!(
            runtime.engine.vm().get_global("received").to_js_string(),
            "ready:1"
        );
        assert!(!runtime.mutations.is_empty());
        for key in ["shapeOk", "sawSecond", "sawMicrotask"] {
            assert!(runtime.engine.vm().get_global(key).to_boolean(), "{key}");
        }
        runtime.event_source_error(&dom, id, true);
        assert!(runtime.event_source_active(id));
        assert_eq!(runtime.event_source_last_id(id), "1");
        runtime.event_source_opened(&dom, id);
        runtime.eval_with_dom("source.close()", &dom);
        assert!(!runtime.event_source_active(id));
        assert_eq!(runtime.take_event_source_closes(), [id]);
    }
}
