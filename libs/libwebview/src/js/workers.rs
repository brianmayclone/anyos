//! Dedicated workers.
//! https://html.spec.whatwg.org/multipage/workers.html
//!
//! A worker is an engine of its own with an empty document that its scripts
//! cannot see. It takes turns with the page on the page's thread: scripts
//! never share an object, and messages are copied (`workers/message.rs`).

use alloc::{
    boxed::Box,
    collections::{BTreeMap, VecDeque},
    rc::Rc,
    string::String,
    vec::Vec,
};
use core::cell::RefCell;

use libjs::{JsValue, Vm};

use super::{get_bridge, http, xhr_async, HttpTransport, JsRuntime};
use crate::dom::Dom;

mod message;
#[cfg(all(test, feature = "host"))]
mod tests;

use message::{Outbox, Plain, Report, SharedOutbox};

const SCOPE: &str = include_str!("workers/scope.js");
/// Messages one worker takes before the page gets its turn again.
const TURN: usize = 8;

enum Task {
    Run { text: String, url: String, module: bool },
    Message(Plain),
}

struct Worker {
    /// The `Worker` object of the page.
    object: JsValue,
    name: String,
    runtime: Option<Box<JsRuntime>>,
    dom: Dom,
    tasks: VecDeque<Task>,
    outbox: SharedOutbox,
    /// Set once its script is there. Messages wait until then.
    started: bool,
}

/// The workers of one engine, and its own line out if it is a worker.
#[derive(Default)]
pub(super) struct Workers {
    list: BTreeMap<u32, Worker>,

    next: u32,
    name: String,
    outbox: Option<SharedOutbox>,
}

impl Worker {
    fn due(&self) -> bool {
        !self.outbox.borrow().reports.is_empty() || self.started && !self.tasks.is_empty()
    }

    fn delay_ms(&self) -> Option<u64> {
        if self.due() {
            return Some(0);
        }
        self.runtime.as_ref()?.next_delay_ms()
    }

    fn fail(&self, text: String, file: &str) {
        self.outbox.borrow_mut().reports.push(Report::Error { text, file: file.into(), line: 0.0 });
    }

    fn start(&mut self, transport: Option<&HttpTransport>, text: String, url: String, module: bool) {
        let mut runtime = Box::new(JsRuntime::new());
        runtime.http_get = transport.map(|page| {
            let mut own = page.clone();
            // Scripts without an address of their own belong to the page.
            if http::serialized_origin(&url).is_some() {
                own.document_url = url.clone();
            }
            own.xhr = page.xhr.as_ref().map(xhr_async::Queue::another);
            own
        });
        {
            let mut own = runtime.workers.borrow_mut();
            own.outbox = Some(self.outbox.clone());
            own.name = self.name.clone();
        }
        runtime.prepare_window(&self.dom, &url);
        let result = core::cell::RefCell::new(Ok(()));
        runtime.run_with_dom(&self.dom, |engine| {
            let vm = engine.vm();
            let mut run = |vm: &mut Vm, text: &str| libjs::vm::builtins::run_inserted_script(vm, text);
            let mut done = run(vm, SCOPE);
            vm.hide_window();
            if done.is_ok() {
                done = if module {
                    vm.module_sources.insert(url.clone(), Rc::new(text));
                    let address = JsValue::string(url.clone());
                    vm.set_global("__entry", address);
                    run(vm, "import(__entry).catch(function (error) { reportError(error); })")
                } else {
                    run(vm, &text)
                };
            }
            *result.borrow_mut() = done;
            JsValue::Undefined
        });
        if let Err(error) = result.into_inner() {
            self.fail(alloc::format!("Uncaught {error}"), &url);
        }
        self.runtime = Some(runtime);
    }

    fn turn(&mut self, transport: Option<&HttpTransport>, delta_ms: u64, max_callbacks: usize) {
        for _ in 0..TURN {
            if !self.started || self.outbox.borrow().closed {
                break;
            }
            match self.tasks.pop_front() {
                Some(Task::Run { text, url, module }) => self.start(transport, text, url, module),
                Some(Task::Message(data)) => {
                    if let Some(runtime) = &mut self.runtime {
                        runtime.run_with_dom(&self.dom, |engine| {
                            let vm = engine.vm();
                            let receive = vm.get_global("window").get_property("__receive");
                            let data = data.into_value(vm);
                            vm.call_value(&receive, &[data], JsValue::Undefined)
                        });
                    }
                }
                None => break,
            }
        }
        if let Some(runtime) = self.runtime.as_mut().filter(|_| !self.outbox.borrow().closed) {
            if runtime.has_pending_js_work() {
                runtime.tick_with_budget(&self.dom, delta_ms, max_callbacks);
            }
            // Nobody shows or navigates the document of a worker.
            runtime.mutations.clear();
            runtime.pending_navigation_requests.clear();
        }
    }
}

impl JsRuntime {
    fn next_delay_ms(&self) -> Option<u64> {
        if self.has_pending_microtasks() { Some(0) } else { self.next_timer_delay_ms() }
    }

    pub(super) fn workers_pending(&self) -> bool {
        self.workers.borrow().list.values().any(|worker| {
            worker.due() || worker.runtime.as_ref().is_some_and(|runtime| runtime.has_pending_js_work())
        })
    }

    pub(super) fn workers_delay_ms(&self) -> Option<u64> {
        self.workers.borrow().list.values().filter_map(Worker::delay_ms).min()
    }

    /// Give every worker a turn and deliver what they report.
    pub(super) fn run_workers(&mut self, dom: &Dom, delta_ms: u64, max_callbacks: usize) {
        if self.workers.borrow().list.is_empty() {
            return;
        }
        let ids: Vec<u32> = self.workers.borrow().list.keys().copied().collect();
        for id in ids {
            // Its scripts may not see this list, and the page may stop it
            // while its reports are delivered.
            let Some(mut worker) = self.workers.borrow_mut().list.remove(&id) else { continue };
            worker.turn(self.http_get.as_ref(), delta_ms, max_callbacks);
            if let Some(runtime) = &mut worker.runtime {
                self.console.append(&mut runtime.console);
            }
            let reports = core::mem::take(&mut worker.outbox.borrow_mut().reports);
            let closed = worker.outbox.borrow().closed;
            let object = worker.object.clone();
            if closed {
                drop(worker);
            } else {
                self.workers.borrow_mut().list.insert(id, worker);
            }
            for report in reports {
                if !closed && !self.workers.borrow().list.contains_key(&id) {
                    break;
                }
                self.run_with_dom(dom, |engine| {
                    let vm = engine.vm();
                    let window = vm.get_global("window");
                    let codec = vm.get_property_invoking_getter(&window, "__workerCodec");
                    let receive = codec.get_property("receive");
                    let mut args = alloc::vec![object.clone()];
                    match report {
                        Report::Message(data) => {
                            args.push(JsValue::string(String::from("message")));
                            args.push(data.into_value(vm));
                        }
                        Report::Error { text, file, line } => {
                            args.push(JsValue::string(String::from("error")));
                            args.extend([JsValue::string(text), JsValue::string(file), JsValue::Number(line)]);
                        }
                    }
                    vm.call_value(&receive, &args, JsValue::Undefined)
                });
            }
        }
    }
}

/// `__workers(operation, …)` for `webapi/worker.js` and `workers/scope.js`.
pub(super) fn native(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let arg = |at: usize| args.get(at).cloned().unwrap_or(JsValue::Undefined);
    let text = |at: usize| String::from(arg(at).to_js_string().as_str());
    let Some(workers) = get_bridge(vm).map(|bridge| bridge.workers.clone()) else { return JsValue::Undefined };
    let id = arg(1).to_number() as u32;
    match text(0).as_str() {
        "create" => {
            let mut workers = workers.borrow_mut();
            workers.next += 1;
            let id = workers.next;
            workers.list.insert(id, Worker {
                object: arg(1),
                name: text(2),
                runtime: None,
                dom: crate::html::parse("<html><head></head><body></body></html>"),
                tasks: VecDeque::new(),
                outbox: Rc::default(),
                started: false,
            });
            return JsValue::Number(id as f64);
        }
        "run" => {
            if let Some(worker) = workers.borrow_mut().list.get_mut(&id) {
                worker.tasks.push_front(Task::Run { text: text(2), url: text(3), module: arg(4).to_boolean() });
                worker.started = true;
            }
        }
        "post" => {
            if let (Some(worker), Some(data)) = (workers.borrow_mut().list.get_mut(&id), Plain::of(&arg(2))) {
                worker.tasks.push_back(Task::Message(data));
            }
        }
        "stop" => {
            let stopped = workers.borrow_mut().list.remove(&id);
            drop(stopped);
        }
        // The rest is for the worker itself.
        "bytes" => return arg(1),
        "name" => return JsValue::string(workers.borrow().name.clone()),
        "hide" => {
            let name = text(1);
            if let JsValue::Object(window) = vm.get_global("window") {
                window.borrow_mut().properties.remove(name.as_str());
                window.borrow_mut().invalidate_shape();
            }
            let mut globals = vm.globals.borrow_mut();
            globals.properties.remove(name.as_str());
            globals.invalidate_shape();
        }
        "send" => {
            if let (Some(outbox), Some(data)) = (&workers.borrow().outbox, Plain::of(&arg(1))) {
                outbox.borrow_mut().reports.push(Report::Message(data));
            }
        }
        "fail" => {
            if let Some(outbox) = &workers.borrow().outbox {
                outbox.borrow_mut().reports.push(Report::Error { text: text(1), file: text(2), line: arg(3).to_number() });
            }
        }
        "close" => {
            if let Some(outbox) = &workers.borrow().outbox {
                outbox.borrow_mut().closed = true;
            }
        }
        "import" => import(vm, &arg(1)),
        _ => {}
    }
    JsValue::Undefined
}

/// `importScripts(url)` waits for the script and runs it.
fn import(vm: &mut Vm, url: &JsValue) {
    let source = super::element::fetch_classic_script(vm, url);
    let Some(source) = source else {
        let error = vm.make_error(&alloc::format!("The script at '{}' failed to load.", url.to_js_string()));
        error.set_property("name".into(), JsValue::string(String::from("NetworkError")));
        vm.throw_native(error);
        return;
    };
    if let Err(error) = libjs::vm::builtins::run_prepared_script(vm, source) {
        let error = vm.make_error(&error);
        vm.throw_native(error);
    }
}
