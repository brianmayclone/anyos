//! The lock manager behind `navigator.locks`.
//! https://w3c.github.io/web-locks/
//!
//! Every page and worker has an engine of its own, on a thread of its tab.
//! Locks count for the whole origin, so the list of them belongs to the
//! program. An engine takes part as a `Client`. Its locks end with it, also
//! when a tab closes in the middle of a script. `locks.js` asks for the state
//! of its requests; nothing here calls into an engine.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

#[cfg(not(feature = "host"))]
use libstd::sync::Mutex;
#[cfg(feature = "host")]
use std::sync::Mutex;

use libjs::{JsValue, Vm};

use super::super::get_bridge;

#[derive(Clone, Copy, PartialEq)]
enum State {
    Waiting,
    Held,
    /// Another request took the lock away.
    Stolen,
}

struct Request {
    id: u64,
    client: u64,
    client_name: String,
    origin: String,
    name: String,
    exclusive: bool,
    state: State,
}

/// Requests in the order in which they get their turn.
static REQUESTS: Mutex<Vec<Request>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

/// The part of one engine in the lock manager.
pub(in crate::js) struct Client(u64);

impl Default for Client {
    fn default() -> Self {
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let Ok(mut requests) = REQUESTS.lock() else { return };
        while let Some(at) = requests.iter().position(|request| request.client == self.0) {
            remove(&mut requests, at);
        }
    }
}

/// Take a request out and let the next ones have their turn.
fn remove(requests: &mut Vec<Request>, at: usize) {
    let gone = requests.remove(at);
    grant(requests, &gone.origin, &gone.name);
}

/// Grant from the front of the queue until a request has to wait.
fn grant(requests: &mut [Request], origin: &str, name: &str) {
    let same = |request: &Request| request.origin == origin && request.name == name;
    let held = |exclusive: bool, requests: &[Request]| {
        requests.iter().any(|request| same(request) && request.state == State::Held && (request.exclusive || !exclusive))
    };
    for at in 0..requests.len() {
        if !same(&requests[at]) || requests[at].state != State::Waiting {
            continue;
        }
        // An exclusive lock tolerates no other, a shared one no exclusive one.
        if held(!requests[at].exclusive, requests) {
            return;
        }
        requests[at].state = State::Held;
    }
}

impl Client {
    /// The number of the request, or `None` if it does not want to wait.
    fn request(&self, origin: &str, name: &str, client_name: String, exclusive: bool, how: &str) -> Option<u64> {
        let mut requests = REQUESTS.lock().ok()?;
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let request = Request {
            id, client: self.0, client_name, origin: origin.into(), name: name.into(), exclusive, state: State::Waiting,
        };
        if how == "steal" {
            for other in requests.iter_mut() {
                if other.origin == origin && other.name == name && other.state == State::Held {
                    other.state = State::Stolen;
                }
            }
            requests.insert(0, request);
        } else {
            requests.push(request);
        }
        grant(&mut requests, origin, name);
        if how == "available" {
            let at = requests.iter().position(|request| request.id == id)?;
            if requests[at].state == State::Waiting {
                requests.remove(at);
                return None;
            }
        }
        Some(id)
    }

    fn state(&self, id: u64) -> State {
        let Ok(requests) = REQUESTS.lock() else { return State::Waiting };
        requests.iter().find(|request| request.id == id && request.client == self.0)
            .map_or(State::Stolen, |request| request.state)
    }

    fn end(&self, id: u64) {
        let Ok(mut requests) = REQUESTS.lock() else { return };
        if let Some(at) = requests.iter().position(|request| request.id == id && request.client == self.0) {
            remove(&mut requests, at);
        }
    }
}

/// The function `__locks` of a window, which only reaches its own origin.
pub(in crate::js) fn install(window: &JsValue, origin: &str) {
    let function = super::native_fn("locks", native);
    if let JsValue::Function(function) = &function {
        function.borrow_mut().bound_args.push(JsValue::String(origin.into()));
    }
    window.set_hidden_property("__locks".into(), function);
}

fn native(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let text = |index: usize| args.get(index).map(JsValue::to_js_string).unwrap_or_default();
    let number = |index: usize| args.get(index).map_or(0, |value| value.to_number() as u64);
    let origin = text(0);
    let Some(client) = get_bridge(vm).map(|bridge| bridge.locks.clone()) else { return JsValue::Null };
    match text(1).as_str() {
        "allowed" => JsValue::Bool(!origin.is_empty()),
        // name, own name of the client, exclusive, "wait", "available" or "steal"
        "request" => {
            let exclusive = args.get(4).is_some_and(JsValue::to_boolean);
            client.request(&origin, &text(2), text(3).as_str().into(), exclusive, &text(5))
                .map_or(JsValue::Null, |id| JsValue::Number(id as f64))
        }
        "state" => JsValue::String(match client.state(number(2)) {
            State::Waiting => "waiting",
            State::Held => "held",
            State::Stolen => "stolen",
        }.into()),
        "end" => {
            client.end(number(2));
            JsValue::Undefined
        }
        "list" => {
            let Ok(requests) = REQUESTS.lock() else { return JsValue::Null };
            JsValue::new_array(requests.iter()
                .filter(|request| request.origin == origin.as_str() && request.state != State::Stolen)
                .map(|request| JsValue::new_array(alloc::vec![
                    JsValue::Bool(request.state == State::Held),
                    JsValue::String(request.name.as_str().into()),
                    JsValue::Bool(request.exclusive),
                    JsValue::String(request.client_name.as_str().into()),
                ])).collect())
        }
        _ => JsValue::Undefined,
    }
}
