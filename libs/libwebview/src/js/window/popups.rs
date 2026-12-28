//! Auxiliary browsing contexts. Only serialized messages and liveness cross
//! the worker boundary. Each realm keeps its own JavaScript window handles.
use super::{exception, get_bridge, messages, native_fn, url, JsValue, Property, Vm};
use crate::dom::Dom;
use crate::js::{element::live_frame, JsRuntime};
use alloc::{
    rc::Rc,
    string::String,
    sync::{Arc, Weak},
    vec::Vec,
};
use anyos_std::lock::Lock;
use core::{
    cell::RefCell,
    sync::atomic::{AtomicBool, Ordering},
};
use libjs::vm::{accessor_fn, native_json::json_parse};

struct Packet {
    source: Weak<Endpoint>,
    origin: String,
    target: String,
    data: String,
}

struct Endpoint {
    closed: AtomicBool,
    inbox: Lock<Vec<Packet>>,
}

impl Endpoint {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            closed: AtomicBool::new(false),
            inbox: Lock::new(Vec::new()),
        })
    }

    fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

/// Owned by the host for the lifetime of a tab, including document changes.
pub struct BrowsingContext {
    endpoint: Arc<Endpoint>,
    opener: Option<Weak<Endpoint>>,
    children: Vec<Weak<Endpoint>>,
    auxiliary: bool,
    isolated: bool,
}

impl Default for BrowsingContext {
    fn default() -> Self {
        Self {
            endpoint: Endpoint::new(),
            opener: None,
            children: Vec::new(),
            auxiliary: false,
            isolated: false,
        }
    }
}

impl Drop for BrowsingContext {
    fn drop(&mut self) {
        self.endpoint.closed.store(true, Ordering::Release);
    }
}

fn origin(address: &str) -> Option<String> {
    let record = url::Record::parse(address, None)?;
    matches!(record.scheme.as_str(), "http" | "https").then(|| record.origin())
}

impl BrowsingContext {
    /// Called only for a committed document, before its first script.
    pub fn attach(&mut self, runtime: &mut JsRuntime, address: &str, headers: &str) {
        let site = origin(address);
        // Keep restrictive policies isolated even for unsupported policy values.
        self.isolated = site.is_none()
            || headers
                .lines()
                .filter_map(|line| line.split_once(':'))
                .any(|(key, value)| {
                    key.trim()
                        .eq_ignore_ascii_case("cross-origin-opener-policy")
                        && value.trim() != "unsafe-none"
                });
        if self.isolated {
            self.endpoint.closed.store(true, Ordering::Release);
            self.endpoint = Endpoint::new();
            self.opener = None;
            self.children.clear();
        }
        self.endpoint.inbox.with(|queue| queue.clear());
        runtime.popup = site.map(|origin| {
            self.children
                .retain(|child| child.upgrade().is_some_and(|c| !c.closed()));
            let mut peers: Vec<_> = self
                .children
                .iter()
                .map(|child| Peer::new(child.clone(), true))
                .collect();
            if let Some(opener) = self.opener.clone() {
                peers.push(Peer::new(opener, false));
            }
            Page(Rc::new(RefCell::new(Document {
                endpoint: self.endpoint.clone(),
                origin,
                peers,
                auxiliary: self.auxiliary,
                isolated: self.isolated,
                activated: false,
                request: None,
            })))
        });
    }

    /// Keep the relationship across reloads, never the old realm's objects.
    pub fn take_popup(&mut self, runtime: &mut JsRuntime) -> Option<(String, BrowsingContext)> {
        let mut page = runtime.popup.as_ref()?.0.borrow_mut();
        if !Arc::ptr_eq(&page.endpoint, &self.endpoint) {
            return None;
        }
        let (url, child) = page.request.take()?;
        if child.opener.is_some() {
            self.children
                .retain(|c| c.upgrade().is_some_and(|c| !c.closed()));
            self.children.push(Arc::downgrade(&child.endpoint));
        }
        Some((url, child))
    }

    pub fn close_requested(&self) -> bool {
        self.auxiliary && self.endpoint.closed()
    }
}

#[derive(Clone)]
pub(in crate::js) struct Page(Rc<RefCell<Document>>);

struct Document {
    endpoint: Arc<Endpoint>,
    origin: String,
    peers: Vec<Peer>,
    auxiliary: bool,
    isolated: bool,
    activated: bool,
    request: Option<(String, BrowsingContext)>,
}

struct Peer {
    object: JsValue,
    endpoint: Weak<Endpoint>,
    child: bool,
}

impl Peer {
    fn new(endpoint: Weak<Endpoint>, child: bool) -> Self {
        let object = JsValue::new_object();
        object.set_property("postMessage".into(), native_fn("postMessage", post));
        object.set_property("close".into(), native_fn("close", close_peer));
        if let JsValue::Object(obj) = &object {
            obj.borrow_mut().properties.insert(
                "closed".into(),
                Property::accessor(Some(accessor_fn("closed", false, closed)), None),
            );
        }
        Self {
            object,
            endpoint,
            child,
        }
    }
}

impl Page {
    pub(in crate::js) fn install(&self, win: &JsValue) {
        let page = self.0.borrow();
        if let Some(parent) = page.peers.iter().find(|peer| !peer.child) {
            win.set_property("opener".into(), parent.object.clone());
        }
        win.set_property("closed".into(), JsValue::Bool(false));
        win.set_property("close".into(), native_fn("close", close_self));
    }
}

fn page(vm: &mut Vm) -> Option<Page> {
    get_bridge(vm)?.popup.clone()
}

fn peer(vm: &mut Vm) -> Option<(Arc<Endpoint>, bool)> {
    let page = page(vm)?;
    let doc = page.0.borrow();
    let peer = doc
        .peers
        .iter()
        .find(|peer| peer.object.strict_eq(&vm.current_this))?;
    Some((peer.endpoint.upgrade()?, peer.child))
}

fn closed(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    JsValue::Bool(peer(vm).is_none_or(|(endpoint, _)| endpoint.closed()))
}

fn close_peer(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    if let Some((endpoint, true)) = peer(vm) {
        endpoint.closed.store(true, Ordering::Release);
    }
    JsValue::Undefined
}

fn close_self(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    if let Some(page) = page(vm) {
        let doc = page.0.borrow();
        if doc.auxiliary {
            doc.endpoint.closed.store(true, Ordering::Release);
        }
    }
    JsValue::Undefined
}

fn detached(features: &str) -> bool {
    features.split(',').any(|item| {
        let (key, value) = item.split_once('=').unwrap_or((item, ""));
        (key.trim().eq_ignore_ascii_case("noopener")
            || key.trim().eq_ignore_ascii_case("noreferrer"))
            && !matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "0" | "no" | "false"
            )
    })
}

pub(super) fn open(vm: &mut Vm, address: Option<String>, features: &str) -> JsValue {
    let (Some(page), Some(address)) = (page(vm), address) else {
        return JsValue::Null;
    };
    let mut doc = page.0.borrow_mut();
    if doc.endpoint.closed() || doc.request.is_some() || !core::mem::take(&mut doc.activated) {
        return JsValue::Null;
    }
    let mut child = BrowsingContext::default();
    child.auxiliary = true;
    let mut result = JsValue::Null;
    if !doc.isolated && !detached(features) {
        child.opener = Some(Arc::downgrade(&doc.endpoint));
        let peer = Peer::new(Arc::downgrade(&child.endpoint), true);
        result = peer.object.clone();
        doc.peers.push(peer);
    }
    doc.request = Some((address, child));
    result
}

fn post(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let (Some(page), Some((dest, _))) = (page(vm), peer(vm)) else {
        return JsValue::Undefined;
    };
    let target = match args.get(1) {
        Some(options @ JsValue::Object(_)) => options.get_property("targetOrigin"),
        value => value.cloned().unwrap_or(JsValue::Undefined),
    };
    let target = if target.is_undefined() {
        String::from("/")
    } else {
        target.to_js_string()
    };
    let target = match target.as_str() {
        "*" => target,
        "/" => page.0.borrow().origin.clone(),
        _ => match origin(&target) {
            Some(site) => site,
            None => return exception::throw(vm, "SyntaxError", "Invalid target origin"),
        },
    };
    let Some(data) = live_frame::messages::text(vm, args.first()) else {
        return JsValue::Undefined;
    };
    let doc = page.0.borrow();
    if !dest.closed() && !doc.endpoint.closed() && vm.pending_exception.is_none() {
        let packet = Packet {
            source: Arc::downgrade(&doc.endpoint),
            origin: doc.origin.clone(),
            target,
            data,
        };
        dest.inbox.with(|queue| {
            if queue.len() < 32
                && queue.iter().map(|p| p.data.len()).sum::<usize>() + packet.data.len()
                    <= 512 * 1024
            {
                queue.push(packet);
            }
        });
    }
    JsValue::Undefined
}

impl JsRuntime {
    pub(crate) fn activate_popup(&mut self, active: bool) {
        if let Some(page) = &self.popup {
            page.0.borrow_mut().activated = active;
        }
    }

    pub(in crate::js) fn popup_pending(&self) -> bool {
        self.popup.as_ref().is_some_and(|page| {
            page.0
                .borrow()
                .endpoint
                .inbox
                .with(|queue| !queue.is_empty())
        })
    }

    pub(in crate::js) fn deliver_popup_message(&mut self, dom: &Dom) -> bool {
        let Some(page) = &self.popup else {
            return false;
        };
        let doc = page.0.borrow();
        let Some(packet) = doc
            .endpoint
            .inbox
            .with(|queue| (!queue.is_empty()).then(|| queue.remove(0)))
        else {
            return false;
        };
        if doc.endpoint.closed() || (packet.target != "*" && packet.target != doc.origin) {
            return true;
        }
        let Some(peer) = doc
            .peers
            .iter()
            .find(|p| Weak::ptr_eq(&p.endpoint, &packet.source))
        else {
            return true;
        };
        let source = peer.object.clone();
        drop(doc);
        self.run_with_dom(dom, |engine| {
            let vm = engine.vm();
            let data = json_parse(vm, &[JsValue::String(packet.data.into())]);
            let window = vm.get_global("window");
            let event = messages::event(vm, window, data);
            messages::set_field(&event, "origin", JsValue::String(packet.origin.into()));
            messages::set_field(&event, "source", source);
            messages::deliver(vm, &event);
            JsValue::Undefined
        });
        true
    }
}

#[cfg(all(test, feature = "host"))]
mod tests;
