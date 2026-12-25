//! Document-owned cancellation signals. No JS references cross to network workers.
use super::{event_instance, get_bridge, illegal_constructor, make_native_constructor};
use crate::js::{self, element, xhr_async};
use alloc::{
    collections::BTreeSet,
    rc::{Rc, Weak},
    vec,
    vec::Vec,
};
use core::cell::RefCell;
use libjs::{
    value::{JsObject, Property},
    vm::native_fn,
    JsValue, Vm,
};

pub(super) fn install(vm: &Vm, window: &mut JsObject, parent: Option<Rc<RefCell<JsObject>>>) {
    let ctor = make_native_constructor(vm, "AbortSignal", illegal_constructor, parent);
    if let JsValue::Function(f) = &ctor {
        if let Some(proto) = f.borrow().prototype.clone() {
            window.set_hidden(
                "__nativeAbortSignalPrototype".into(),
                JsValue::Object(proto.clone()),
            );
            let mut proto = proto.borrow_mut();
            proto.set(
                "throwIfAborted".into(),
                native_fn("throwIfAborted", |vm, _| {
                    if vm.current_this.get_property("aborted").to_boolean() {
                        vm.throw_native(vm.current_this.get_property("reason"));
                    }
                    JsValue::Undefined
                }),
            );
            proto.properties.insert(
                "onabort".into(),
                Property::accessor(
                    Some(native_fn("get onabort", |vm, _| {
                        vm.current_this.get_property("__handler")
                    })),
                    Some(native_fn("set onabort", set_handler)),
                ),
            );
        }
    }
    ctor.set_property(
        "abort".into(),
        native_fn("abort", |vm, args| signal(vm, Some(reason(vm, args)))),
    );
    ctor.set_property("timeout".into(), native_fn("timeout", timeout));
    ctor.set_property("any".into(), native_fn("any", any));
    window.set("AbortSignal".into(), ctor);
    let ctor = make_native_constructor(vm, "AbortController", controller, None);
    if let Some(proto) = ctor_prototype(&ctor) {
        let mut proto = proto.borrow_mut();
        proto.properties.insert("signal".into(), Property::accessor(Some(native_fn("get signal", |vm, _| {
            own_signal(vm).unwrap_or(JsValue::Undefined)
        })), None));
        proto.set("abort".into(), native_fn("abort", |vm, args| {
            if let Some(signal) = own_signal(vm) {
                abort(vm, signal, reason(vm, args));
            }
            JsValue::Undefined
        }));
        proto.invalidate_shape();
    }
    window.set("AbortController".into(), ctor);
}

fn readonly(target: &JsValue, key: &str, value: JsValue) {
    if let JsValue::Object(o) = target {
        o.borrow_mut()
            .properties
            .insert(key.into(), Property::readonly(value));
    }
}

fn signal(vm: &mut Vm, reason: Option<JsValue>) -> JsValue {
    let sig = event_instance(vm, "AbortSignal");
    if let JsValue::Object(obj) = &sig {
        obj.borrow_mut().internal_tag = Some("AbortSignal".into());
    }
    sig.set_hidden_property("__eventTargetListeners".into(), JsValue::new_object());
    sig.set_hidden_property("__handler".into(), JsValue::Null);
    readonly(&sig, "aborted", JsValue::Bool(reason.is_some()));
    readonly(&sig, "reason", reason.unwrap_or(JsValue::Undefined));
    sig
}

fn exception(vm: &Vm, name: &str, message: &str) -> JsValue {
    let err = vm.make_error(message);
    err.set_property("name".into(), JsValue::String(name.into()));
    err
}

fn reason(vm: &Vm, args: &[JsValue]) -> JsValue {
    args.first()
        .filter(|v| !v.is_undefined())
        .cloned()
        .unwrap_or_else(|| exception(vm, "AbortError", "The operation was aborted"))
}

// Keep the event-handler slot in registration order across replacements.
fn set_handler(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let sig = vm.current_this.clone();
    let handler = args
        .first()
        .filter(|v| v.is_function())
        .cloned()
        .unwrap_or(JsValue::Null);
    let was_set = sig.get_property("__handler").is_function();
    if was_set != handler.is_function() {
        let table = sig.get_property("__eventTargetListeners");
        let mut listeners = match table.get_property("abort") {
            JsValue::Array(a) => a.borrow().values_vec(),
            _ => vec![],
        };
        if was_set {
            let slot = sig.get_property("__handlerSlot");
            listeners.retain(|v| !v.strict_eq(&slot));
        } else {
            let slot = native_fn("onabort", |vm, args| {
                let target = vm.current_this.clone();
                vm.call_value(&target.get_property("__handler"), args, target)
            });
            sig.set_hidden_property("__handlerSlot".into(), slot.clone());
            listeners.push(slot);
        }
        table.set_property("abort".into(), JsValue::new_array(listeners));
    }
    sig.set_hidden_property("__handler".into(), handler);
    JsValue::Undefined
}

type WeakSignal = Weak<RefCell<JsObject>>;

/// Each document maintains weak edges from original signals to dependents.
/// Flattening chains at construction keeps cancellation iterative and allows
/// temporary intermediate signals to be dropped before a source fires.
#[derive(Default)]
pub(in crate::js) struct Links {
    edges: Vec<(WeakSignal, WeakSignal)>,
    sweep_at: usize,
}

impl Links {
    fn follow(&mut self, sources: &[JsValue], target: &JsValue) {
        let JsValue::Object(target) = target else {
            return;
        };
        if self.edges.len() >= self.sweep_at {
            self.edges.retain(|(source, target)| {
                source.strong_count() != 0 && target.strong_count() != 0
            });
            self.sweep_at = self.edges.len().saturating_mul(2).max(64);
        }
        let mut composed = BTreeSet::new();
        let mut roots = BTreeSet::new();
        let mut pending = Vec::new();
        for source in sources {
            let JsValue::Object(source) = source else {
                continue;
            };
            if source.borrow().internal_tag.as_deref() == Some("DependentAbortSignal") {
                composed.insert(Rc::as_ptr(source));
            } else if roots.insert(Rc::as_ptr(source)) {
                pending.push(Rc::downgrade(source));
            }
        }
        // Only composite inputs require a lookup. Edges already refer
        // directly to original sources, even for nested compositions.
        if !composed.is_empty() {
            for (root, dep) in &self.edges {
                if composed.contains(&dep.as_ptr())
                    && root.strong_count() != 0
                    && roots.insert(root.as_ptr())
                {
                    pending.push(root.clone());
                }
            }
        }
        self.edges.extend(
            pending
                .into_iter()
                .map(|root| (root, Rc::downgrade(target))),
        );
    }

    fn take(&mut self, source: &JsValue) -> Vec<JsValue> {
        let mut targets = Vec::new();
        if let JsValue::Object(source) = source {
            self.edges.retain(|(root, dependent)| {
                if root.as_ptr() == Rc::as_ptr(source) {
                    if let Some(obj) = dependent.upgrade() {
                        let target = JsValue::Object(obj);
                        if !target.get_property("aborted").to_boolean() {
                            targets.push(target);
                        }
                    }
                    false
                } else {
                    root.strong_count() != 0 && dependent.strong_count() != 0
                }
            });
        }
        targets
    }
}

fn abort(vm: &mut Vm, sig: JsValue, reason: JsValue) {
    if sig.get_property("aborted").to_boolean() {
        return;
    }
    let dependents = get_bridge(vm)
        .map(|b| b.abort_links.borrow_mut().take(&sig))
        .unwrap_or_default();
    // Listeners on the source can observe every dependent's reason. Never
    // retain a link-table borrow across reentrant listener calls.
    for target in core::iter::once(&sig).chain(dependents.iter()) {
        readonly(target, "aborted", JsValue::Bool(true));
        readonly(target, "reason", reason.clone());
    }
    for target in core::iter::once(sig).chain(dependents) {
        xhr_async::abort_fetches(vm, &target, &reason);
        let event = js::build_event_object(
            vm,
            "abort",
            &js::EventData::None,
            target.clone(),
            false,
            false,
        );
        let previous = core::mem::replace(&mut vm.current_this, target);
        element::el_dispatch_event(vm, &[event]);
        vm.current_this = previous;
    }
}

fn controller(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    if !vm.is_in_constructor_call() {
        vm.throw_native(vm.make_type_error("AbortController requires new"));
        return JsValue::Undefined;
    }
    let ctrl = vm.current_this.clone();
    if let JsValue::Object(o) = &ctrl {
        o.borrow_mut().internal_tag = Some("AbortController".into());
    }
    let signal = signal(vm, None);
    ctrl.set_hidden_property(SIGNAL.into(), signal);
    ctrl
}

fn ctor_prototype(ctor: &JsValue) -> Option<Rc<RefCell<JsObject>>> {
    match ctor {
        JsValue::Function(f) => f.borrow().prototype.clone(),
        _ => None,
    }
}

/// Slot of a controller, hidden from scripts by its first character.
const SIGNAL: &str = "\0signal";

/// The signal of the controller a member was called on.
fn own_signal(vm: &mut Vm) -> Option<JsValue> {
    if matches!(&vm.current_this, JsValue::Object(o) if o.borrow().internal_tag.as_deref() == Some("AbortController")) {
        return Some(vm.current_this.get_property(SIGNAL));
    }
    vm.throw_native(vm.make_type_error("Illegal invocation"));
    None
}

fn timeout(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let delay = args.first().map_or(f64::NAN, JsValue::to_number);
    if !(0.0..18446744073709551616.0).contains(&delay) {
        vm.throw_native(vm.make_type_error("Invalid timeout"));
        return JsValue::Undefined;
    }
    let sig = signal(vm, None);
    let delay_ms = delay as u64;
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        js::push_pending_timer(
            &mut bridge.timers,
            js::PendingTimer {
                id,
                callback: native_fn("timeout", |vm, _| {
                    abort(
                        vm,
                        vm.current_this.clone(),
                        exception(vm, "TimeoutError", "The operation timed out"),
                    );
                    JsValue::Undefined
                }),
                this_arg: sig.clone(),
                args: vec![],
                delay_ms,
                repeat: false,
                elapsed_ms: 0,
                kind: crate::js::TimerKind::Ordinary,
            },
        );
    }
    sig
}

fn any(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(JsValue::Array(arr)) = args.first() else {
        vm.throw_native(vm.make_type_error("AbortSignal.any requires an array of signals"));
        return JsValue::Undefined;
    };
    let sources = arr.borrow().values_vec();
    if !sources.iter().all(|s| matches!(s, JsValue::Object(obj) if matches!(obj.borrow().internal_tag.as_deref(), Some("AbortSignal" | "DependentAbortSignal")))) {
        vm.throw_native(vm.make_type_error("AbortSignal.any requires signals"));
        return JsValue::Undefined;
    }
    dependent(vm, &sources)
}

pub(in crate::js) fn dependent(vm: &mut Vm, sources: &[JsValue]) -> JsValue {
    for source in sources {
        if source.get_property("aborted").to_boolean() {
            return signal(vm, Some(source.get_property("reason")));
        }
    }
    let sig = signal(vm, None);
    if let JsValue::Object(obj) = &sig {
        obj.borrow_mut().internal_tag = Some("DependentAbortSignal".into());
    }
    if !sources.is_empty() {
        if let Some(b) = get_bridge(vm) {
            b.abort_links.borrow_mut().follow(sources, &sig);
        }
    }
    sig
}

#[test]
fn abandoned_compositions_do_not_retain_their_targets() {
    let source = JsValue::new_object();
    let mut links = Links::default();
    for _ in 0..1024 {
        let target = JsValue::new_object();
        links.follow(core::slice::from_ref(&source), &target);
    }
    assert!(links.edges.len() <= 64);
    assert!(links.take(&source).is_empty());
    assert!(links.edges.is_empty());
}
