//! Promise resolution and reaction jobs.
//!
//! Since our VM is single-threaded, Promise reactions are queued as
//! microtasks and drained by the VM between macrotasks.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::{native_fn, Vm};
use crate::value::*;

// ═══════════════════════════════════════════════════════════
// Promise constructor
// ═══════════════════════════════════════════════════════════

/// `new Promise(executor)` — creates a Promise and runs executor synchronously.
pub fn ctor_promise(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let executor = args.first().cloned().unwrap_or(JsValue::Undefined);
    if !callable(&executor) {
        let error = vm.make_type_error("Promise resolver is not a function");
        vm.throw_native(error);
        return JsValue::Undefined;
    }

    // Tag `this` (created by `new_object` with the correct prototype chain).
    if let JsValue::Object(obj_rc) = &vm.current_this {
        let mut o = obj_rc.borrow_mut();
        o.internal_tag = Some(String::from("__promise__"));
        o.set_hidden(
            String::from("__state"),
            JsValue::String(String::from("pending").into()),
        );
        o.set_hidden(String::from("__value"), JsValue::Undefined);
        o.set_hidden(String::from("__then_cbs"), JsValue::new_array(Vec::new()));
        o.set_hidden(String::from("__catch_cbs"), JsValue::new_array(Vec::new()));
    }

    let promise = vm.current_this.clone();

    // Execute the executor(resolve, reject) synchronously
    if executor.is_function() {
        let (resolve, reject) = resolving_functions(&promise);
        vm.call_value(&executor, &[resolve, reject.clone()], JsValue::Undefined);
        if let Some(exc) = vm.last_exception.take() {
            vm.call_value(&reject, &[exc], JsValue::Undefined);
        }
    }

    JsValue::Undefined // Return undefined → new_object uses this
}

fn promise_proto(vm: &Vm) -> Option<Rc<RefCell<JsObject>>> {
    match vm.globals.borrow().get("Promise") {
        JsValue::Function(func) => func.borrow().prototype.clone(),
        _ => None,
    }
}

fn attach_promise_shape(
    obj: &mut JsObject,
    proto: Option<Rc<RefCell<JsObject>>>,
    state: &str,
    value: JsValue,
) {
    obj.internal_tag = Some(String::from("__promise__"));
    obj.prototype = proto;
    obj.set_hidden(
        String::from("__state"),
        JsValue::String(String::from(state).into()),
    );
    obj.set_hidden(String::from("__value"), value);
    obj.set_hidden(String::from("__then_cbs"), JsValue::new_array(Vec::new()));
    obj.set_hidden(String::from("__catch_cbs"), JsValue::new_array(Vec::new()));
}

fn make_promise(vm: &Vm, state: &str, value: JsValue) -> JsValue {
    let mut obj = JsObject::new();
    attach_promise_shape(&mut obj, promise_proto(vm), state, value);
    JsValue::Object(Rc::new(RefCell::new(obj)))
}

/// The constructor to use for promises derived from `promise`, unless it is
/// the ordinary one (SpeciesConstructor).
fn species(vm: &mut Vm, promise: &JsValue) -> Option<JsValue> {
    let ctor = vm.get_property_invoking_getter(promise, "constructor");
    if ctor.is_undefined() || is_ordinary(vm, &ctor) {
        return None;
    }
    let species = vm.get_property_invoking_getter(&ctor, super::native_symbol::WELL_KNOWN_SPECIES);
    match species {
        // A subclass inherits `Promise[Symbol.species]`, which is itself.
        JsValue::Undefined | JsValue::Null => ctor.is_function().then_some(ctor),
        species => (!is_ordinary(vm, &species)).then_some(species),
    }
}

fn is_ordinary(vm: &Vm, ctor: &JsValue) -> bool {
    match (promise_proto(vm), ctor) {
        (Some(proto), JsValue::Function(ctor)) => {
            ctor.borrow().prototype.as_ref().is_some_and(|own| Rc::ptr_eq(own, &proto))
        }
        _ => false,
    }
}

/// NewPromiseCapability: the promise to return and what to settle, either
/// the same promise or the two functions a foreign constructor handed out.
fn capability(vm: &mut Vm, ctor: Option<JsValue>) -> Option<(JsValue, JsValue)> {
    let Some(ctor) = ctor else {
        let promise = make_pending_promise(vm);
        return Some((promise.clone(), promise));
    };
    let functions = JsValue::new_array(Vec::new());
    let executor = make_bound_native("", |_, args| {
        if let Some(JsValue::Array(functions)) = args.first() {
            let mut functions = functions.borrow_mut();
            for at in 0..2 {
                functions.set(at, args.get(at + 1).cloned().unwrap_or(JsValue::Undefined));
            }
        }
        JsValue::Undefined
    }, vec![functions.clone()]);
    let promise = vm.construct_value(&ctor, &[executor], &ctor);
    if vm.pending_exception.is_some() {
        return None;
    }
    if let Some(error) = vm.last_exception.take() {
        vm.throw_native(error);
        return None;
    }
    let promise = promise.unwrap_or(JsValue::Undefined);
    if is_internal_promise(&promise) {
        return Some((promise.clone(), promise));
    }
    let (resolve, reject) = (functions.get_property("0"), functions.get_property("1"));
    if !callable(&resolve) || !callable(&reject) {
        let error = vm.make_type_error("Promise resolve or reject function is not callable");
        vm.throw_native(error);
        return None;
    }
    Some((promise, functions))
}

/// `C` of a static method called as `C.resolve(...)`.
fn static_constructor(vm: &Vm) -> Option<JsValue> {
    let ctor = vm.current_this.clone();
    (ctor.is_function() && !is_ordinary(vm, &ctor)).then_some(ctor)
}

fn is_internal_promise(value: &JsValue) -> bool {
    matches!(
        value,
        JsValue::Object(obj) if obj.borrow().internal_tag.as_deref() == Some("__promise__")
    )
}

fn same_object(a: &JsValue, b: &JsValue) -> bool {
    match (a, b) {
        (JsValue::Object(a), JsValue::Object(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

fn make_bound_native(
    name: &str,
    native: fn(&mut Vm, &[JsValue]) -> JsValue,
    bound_args: Vec<JsValue>,
) -> JsValue {
    JsValue::Function(Rc::new(RefCell::new(JsFunction {
        name: Some(String::from(name).into()),
        params: Vec::new(),
        kind: FnKind::Native(native),
        object_proto: None,
        this_binding: None,
        bound_args,
        bound_target: None,
        upvalues: Captures::default(),
        with_scopes: Vec::new(),
        prototype: None,
        own_props: crate::table::Table::new(),
        arity: None,
        super_class: None,
    })))
}

fn chain_internal_promise(vm: &mut Vm, source: &JsValue, target: &JsValue) {
    if let JsValue::Object(source_obj) = source {
        let state = source_obj.borrow().get("__state").to_js_string();
        if state == "fulfilled" || state == "rejected" {
            let value = source_obj.borrow().get("__value");
            settle_promise(vm, target, &state, &value);
            return;
        }

        let source_ref = source_obj.borrow();
        if let JsValue::Array(arr) = source_ref.get("__then_cbs") {
            let mut entry = JsObject::new();
            entry.set(String::from("cb"), JsValue::Undefined);
            entry.set(String::from("promise"), target.clone());
            arr.borrow_mut()
                .push(JsValue::Object(Rc::new(RefCell::new(entry))));
        }
        if let JsValue::Array(arr) = source_ref.get("__catch_cbs") {
            let mut entry = JsObject::new();
            entry.set(String::from("cb"), JsValue::Undefined);
            entry.set(String::from("promise"), target.clone());
            arr.borrow_mut()
                .push(JsValue::Object(Rc::new(RefCell::new(entry))));
        }
    }
}

/// Each executor or thenable job gets a fresh pair sharing a single slot.
/// Taking the slot locks in the first result even if adoption is still pending.
fn resolving_functions(target: &JsValue) -> (JsValue, JsValue) {
    let slot = JsValue::new_array(vec![target.clone()]);
    (
        make_bound_native("__promise_resolve__", promise_resolve_native, vec![slot.clone()]),
        make_bound_native("__promise_reject__", promise_reject_native, vec![slot]),
    )
}

fn take_target(args: &[JsValue]) -> Option<JsValue> {
    let JsValue::Array(slot) = args.first()? else {
        return None;
    };
    match slot.borrow_mut().pop() {
        JsValue::Undefined => None,
        target => Some(target),
    }
}

fn run_thenable_job(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let [target, receiver, then_fn] = args {
        let (resolve, reject) = resolving_functions(target);
        vm.call_value(then_fn, &[resolve, reject.clone()], receiver.clone());
        if let Some(exc) = vm.last_exception.take() {
            vm.call_value(&reject, &[exc], JsValue::Undefined);
        }
    }
    JsValue::Undefined
}

fn adopt_thenable(vm: &mut Vm, target: &JsValue, thenable: &JsValue) -> bool {
    if is_internal_promise(thenable) {
        chain_internal_promise(vm, thenable, target);
        return true;
    }

    if !thenable.is_object() && !thenable.is_array() && !thenable.is_function() {
        return false;
    }
    // Read the property once now. Only the call to that method is deferred.
    let then_fn = vm.get_property_invoking_getter(thenable, "then");
    if let Some(exc) = vm.pending_exception.take() {
        settle_promise(vm, target, "rejected", &exc);
        return true;
    }
    if !then_fn.is_function() {
        return false;
    }
    vm.enqueue_microtask(
        native_fn("__promise_thenable_job__", run_thenable_job),
        vec![target.clone(), thenable.clone(), then_fn],
    );
    true
}

pub(crate) fn settle_chained_result(vm: &mut Vm, target: &JsValue, result: JsValue) {
    if target.is_array() {
        settle_promise(vm, target, "fulfilled", &result);
        return;
    }
    if same_object(target, &result) {
        let err = vm.make_type_error("A promise cannot resolve to itself");
        settle_promise(vm, target, "rejected", &err);
        return;
    }
    if adopt_thenable(vm, target, &result) {
        return;
    }
    settle_promise(vm, target, "fulfilled", &result);
}

fn promise_resolve_native(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(promise) = take_target(args) else {
        return JsValue::Undefined;
    };
    let value = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    if same_object(&promise, &value) {
        let err = vm.make_type_error("A promise cannot resolve to itself");
        settle_promise(vm, &promise, "rejected", &err);
    } else if !adopt_thenable(vm, &promise, &value) {
        settle_promise(vm, &promise, "fulfilled", &value);
    }
    JsValue::Undefined
}

fn promise_reject_native(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(promise) = take_target(args) else {
        return JsValue::Undefined;
    };
    let value = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    settle_promise(vm, &promise, "rejected", &value);
    JsValue::Undefined
}

fn settle_promise(vm: &mut Vm, promise: &JsValue, state: &str, value: &JsValue) {
    if let JsValue::Array(functions) = promise {
        let function = functions.borrow().get(usize::from(state == "rejected"));
        vm.call_value(&function, &[value.clone()], JsValue::Undefined);
        return;
    }
    if let JsValue::Object(obj) = promise {
        {
            let mut o = obj.borrow_mut();
            // Only settle if still pending
            let current_state = o.get("__state").to_js_string();
            if current_state != "pending" {
                return;
            }
            o.set(
                String::from("__state"),
                JsValue::String(String::from(state).into()),
            );
            o.set(String::from("__value"), value.clone());
        }

        #[cfg(feature = "host")]
        if state == "rejected" && crate::debug_flag!("LIBJS_DEBUG_PROMISE") {
            std::eprintln!("[libjs-debug] promise rejected: {} {}", vm.describe_exception(value),
                value.get_property("stack").to_js_string());
        }
        // Run appropriate callbacks as microtasks
        let cb_key = if state == "fulfilled" {
            "__then_cbs"
        } else {
            "__catch_cbs"
        };
        let cbs = {
            let mut o = obj.borrow_mut();
            let callbacks = o.get(cb_key);
            // Settled promises no longer need to retain either branch.
            o.set(String::from("__then_cbs"), JsValue::Undefined);
            o.set(String::from("__catch_cbs"), JsValue::Undefined);
            callbacks
        };
        if let JsValue::Array(arr) = cbs {
            let entries = arr.borrow().to_dense_vec();
            for entry in &entries {
                // New format: each entry is { cb, promise } object
                if let JsValue::Object(entry_obj) = entry {
                    let eo = entry_obj.borrow();
                    let cb = eo.get("cb");
                    let chained = eo.get("promise");
                    drop(eo);
                    // Missing handlers still perform identity or thrower
                    // reactions in their own jobs, never inline.
                    if !matches!(chained, JsValue::Undefined) {
                        enqueue_promise_reaction(vm, cb, value.clone(), chained, state == "fulfilled");
                    }
                } else if entry.is_function() {
                    // Legacy format: bare callback function
                    call_callback(vm, entry, &[value.clone()]);
                }
            }
        }
    }
}

// ═══════════════════════════════════════════════════════════
// Promise.prototype methods
// ═══════════════════════════════════════════════════════════

pub fn promise_then(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let on_fulfilled = args.first().cloned().unwrap_or(JsValue::Undefined);
    let on_rejected = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let promise = vm.current_this.clone();
    if !is_internal_promise(&promise) {
        let error = vm.make_type_error("Method Promise.prototype.then called on incompatible receiver");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let ctor = species(vm, &promise);
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    let Some((derived, target)) = capability(vm, ctor) else { return JsValue::Undefined };
    react(vm, &promise, on_fulfilled, on_rejected, target);
    derived
}

/// Settle `target` with the result of the matching callback.
fn react(vm: &mut Vm, promise: &JsValue, on_fulfilled: JsValue, on_rejected: JsValue, target: JsValue) {
    let JsValue::Object(obj) = promise else { return };
    let (state, value) = {
        let o = obj.borrow();
        (o.get("__state").to_js_string(), o.get("__value"))
    };
    match state.as_str() {
        "fulfilled" => enqueue_promise_reaction(vm, on_fulfilled, value, target, true),
        "rejected" => enqueue_promise_reaction(vm, on_rejected, value, target, false),
        _ => {
            let o = obj.borrow();
            for (key, callback) in [("__then_cbs", on_fulfilled), ("__catch_cbs", on_rejected)] {
                if let JsValue::Array(callbacks) = o.get(key) {
                    let mut entry = JsObject::new();
                    entry.set(String::from("cb"), callback);
                    entry.set(String::from("promise"), target.clone());
                    callbacks.borrow_mut().push(JsValue::Object(Rc::new(RefCell::new(entry))));
                }
            }
        }
    }
}

/// Complete a promise allocated by a host API, scheduling reactions on this VM.
pub fn settle_host_promise(vm: &mut Vm, promise: &JsValue, result: Result<JsValue, JsValue>) {
    match result {
        Ok(value) => settle_promise(vm, promise, "fulfilled", &value),
        Err(reason) => settle_promise(vm, promise, "rejected", &reason),
    }
}

/// Create a pending promise with all required methods.
pub fn make_pending_promise(vm: &Vm) -> JsValue {
    let mut obj = JsObject::new();
    attach_promise_shape(&mut obj, promise_proto(vm), "pending", JsValue::Undefined);
    JsValue::Object(Rc::new(RefCell::new(obj)))
}

/// Enqueue a promise reaction as a microtask.
fn enqueue_promise_reaction(
    vm: &mut Vm,
    callback: JsValue,
    value: JsValue,
    new_promise: JsValue,
    is_fulfill: bool,
) {
    // Create a native wrapper that calls the callback and settles the chained promise
    let wrapper_fn = JsFunction {
        name: Some(String::from("__promise_reaction__").into()),
        params: Vec::new(),
        kind: FnKind::Native(promise_reaction_runner),
        object_proto: None,
        this_binding: None,
        bound_args: Vec::new(),
        bound_target: None,
        upvalues: Captures::default(),
        with_scopes: Vec::new(),
        prototype: None,
        own_props: crate::table::Table::new(),
        arity: None,
        super_class: None,
    };
    let wrapper = JsValue::Function(Rc::new(RefCell::new(wrapper_fn)));
    // Pass callback, value, new_promise, is_fulfill as args to the microtask
    let is_fulfill_val = JsValue::Bool(is_fulfill);
    vm.enqueue_microtask(wrapper, vec![callback, value, new_promise, is_fulfill_val]);
}

/// Microtask runner for promise reactions.
fn promise_reaction_runner(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let value = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let new_promise = args.get(2).cloned().unwrap_or(JsValue::Undefined);
    let is_fulfill = args
        .get(3)
        .map(|v| matches!(v, JsValue::Bool(true)))
        .unwrap_or(true);

    if callback.is_function() {
        #[cfg(feature = "host")]
        if crate::debug_flag!("LIBJS_DEBUG_PROMISE") {
            std::eprintln!("[libjs-debug] promise reaction: {}", callback.get_property("name").to_js_string());
        }
        let result = call_callback(vm, &callback, &[value]);
        if let Some(exc) = vm.last_exception.take() {
            settle_promise(vm, &new_promise, "rejected", &exc);
        } else {
            settle_chained_result(vm, &new_promise, result);
        }
    } else {
        let state = if is_fulfill { "fulfilled" } else { "rejected" };
        settle_promise(vm, &new_promise, state, &value);
    }
    JsValue::Undefined
}

fn finally_restore(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let [rejected, value, ..] = args else { return JsValue::Undefined };
    if matches!(rejected, JsValue::Bool(true)) {
        make_rejected_promise(vm, value.clone())
    } else {
        value.clone()
    }
}

fn finally_cleanup(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let [callback, rejected, value, ..] = args else { return JsValue::Undefined };
    let result = call_callback(vm, callback, &[]);
    if vm.last_exception.is_some() {
        return JsValue::Undefined;
    }
    // A successful cleanup restores the original value or reason. Leave the
    // rejection handler absent so a failed cleanup replaces either outcome.
    let cleanup = promise_resolve(vm, &[result]);
    let restore = make_bound_native(
        "__finally_restore__",
        finally_restore,
        vec![rejected.clone(), value.clone()],
    );
    let saved = core::mem::replace(&mut vm.current_this, cleanup);
    let next = promise_then(vm, &[restore]);
    vm.current_this = saved;
    next
}

pub fn promise_catch(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let on_rejected = args.first().cloned().unwrap_or(JsValue::Undefined);
    call_then(vm, &[JsValue::Undefined, on_rejected])
}

pub fn promise_finally(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let on_finally = args.first().cloned().unwrap_or(JsValue::Undefined);
    if !on_finally.is_function() {
        return call_then(vm, &[on_finally.clone(), on_finally]);
    }
    let cleanup = |rejected| make_bound_native(
        "__promise_finally__",
        finally_cleanup,
        vec![on_finally.clone(), JsValue::Bool(rejected)],
    );
    call_then(vm, &[cleanup(false), cleanup(true)])
}

/// `this.then(...)`, which a subclass or the page may have replaced.
fn call_then(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let promise = vm.current_this.clone();
    let then = vm.get_property_invoking_getter(&promise, "then");
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    let result = vm.call_value(&then, args, promise);
    if let Some(error) = vm.last_exception.take() {
        vm.throw_native(error);
    }
    result
}

// ═══════════════════════════════════════════════════════════
// Promise static methods
// ═══════════════════════════════════════════════════════════

/// A promise that is fulfilled with `value`, or `value` if it is a promise.
pub fn make_resolved_promise(vm: &Vm, value: JsValue) -> JsValue {
    if is_internal_promise(&value) {
        return value;
    }
    make_promise(vm, "fulfilled", value)
}

pub fn make_rejected_promise(vm: &Vm, reason: JsValue) -> JsValue {
    make_promise(vm, "rejected", reason)
}

pub fn promise_resolve(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = args.first().cloned().unwrap_or(JsValue::Undefined);
    if is_internal_promise(&value) {
        return value;
    }
    if value.is_object() || value.is_array() || value.is_function() {
        let adopted = make_pending_promise(vm);
        if adopt_thenable(vm, &adopted, &value) {
            return adopted;
        }
    }
    make_promise(vm, "fulfilled", value)
}

/// `C.resolve(value)`.
pub(super) fn static_resolve(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(ctor) = static_constructor(vm) else { return promise_resolve(vm, args) };
    let value = args.first().cloned().unwrap_or(JsValue::Undefined);
    if is_internal_promise(&value) && vm.get_property_invoking_getter(&value, "constructor").strict_eq(&ctor) {
        return value;
    }
    let Some((promise, target)) = capability(vm, Some(ctor)) else { return JsValue::Undefined };
    settle_chained_result(vm, &target, value);
    promise
}

/// `C.reject(reason)`.
pub(super) fn static_reject(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(ctor) = static_constructor(vm) else { return promise_reject(vm, args) };
    let value = args.first().cloned().unwrap_or(JsValue::Undefined);
    let Some((promise, target)) = capability(vm, Some(ctor)) else { return JsValue::Undefined };
    settle_promise(vm, &target, "rejected", &value);
    promise
}

pub fn promise_reject(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = args.first().cloned().unwrap_or(JsValue::Undefined);
    make_promise(vm, "rejected", value)
}

fn state_number(state: &JsValue, key: &str) -> usize {
    state.get_property(key).to_number().max(0.0) as usize
}

fn set_state_number(state: &JsValue, key: &str, value: usize) {
    state.set_property(String::from(key), JsValue::Number(value as f64));
}

fn state_bool(state: &JsValue, key: &str) -> bool {
    matches!(state.get_property(key), JsValue::Bool(true))
}

fn reject_all(vm: &mut Vm, target: &JsValue, errors: JsValue) {
    let err = vm.make_error("All promises were rejected");
    err.set_property("name".into(), JsValue::String("AggregateError".into()));
    err.set_property("errors".into(), errors);
    settle_promise(vm, target, "rejected", &err);
}

/// Each input contributes at most one reaction. A value that was already
/// settled when the combinator was called still takes a microtask turn.
fn combinator_reaction(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let [state, JsValue::Number(index), JsValue::Bool(fulfilled), value, ..] = args else {
        return JsValue::Undefined;
    };
    if state_bool(state, "settled") {
        return JsValue::Undefined;
    }
    let target = state.get_property("target");
    let any = state_bool(state, "any");
    let entry = if state_bool(state, "allSettled") {
        let entry = JsValue::new_object();
        let (status, field) = if *fulfilled { ("fulfilled", "value") } else { ("rejected", "reason") };
        entry.set_property("status".into(), JsValue::String(status.into()));
        entry.set_property(field.into(), value.clone());
        entry
    } else if state_bool(state, "race") || (any && *fulfilled) || (!any && !*fulfilled) {
        // Race forwards either outcome, any the first fulfillment, all the first rejection.
        state.set_property("settled".into(), JsValue::Bool(true));
        settle_promise(vm, &target, if *fulfilled { "fulfilled" } else { "rejected" }, value);
        return JsValue::Undefined;
    } else {
        value.clone()
    };
    let values = state.get_property("values");
    if let JsValue::Array(results) = &values {
        results.borrow_mut().set(*index as usize, entry);
    }
    let remaining = state_number(state, "remaining").saturating_sub(1);
    set_state_number(state, "remaining", remaining);
    if remaining == 0 {
        state.set_property("settled".into(), JsValue::Bool(true));
        if any {
            reject_all(vm, &target, values);
        } else {
            settle_promise(vm, &target, "fulfilled", &values);
        }
    }
    JsValue::Undefined
}

fn attach_then(vm: &mut Vm, promise_like: &JsValue, on_fulfilled: JsValue, on_rejected: JsValue) {
    let then_fn = vm.get_property_with_proto(promise_like, "then");
    if then_fn.is_function() {
        vm.call_value(&then_fn, &[on_fulfilled, on_rejected], promise_like.clone());
        let _ = vm.last_exception.take();
        let _ = vm.pending_exception.take();
    }
}

fn collect_iterable_values(vm: &mut Vm, iterable: &JsValue) -> Result<Vec<JsValue>, JsValue> {
    if let JsValue::Array(arr) = iterable {
        return Ok(arr.borrow().to_dense_vec());
    }

    let iter = vm.create_iterator(iterable);
    if let Some(exc) = vm.pending_exception.take() {
        return Err(exc);
    }
    if let Some(exc) = vm.last_exception.take() {
        return Err(exc);
    }

    let mut values = Vec::new();
    for _ in 0..100_000 {
        let (value, has_more) = vm.iter_next_for(&iter);
        if let Some(exc) = vm.pending_exception.take() {
            return Err(exc);
        }
        if let Some(exc) = vm.last_exception.take() {
            return Err(exc);
        }
        if !has_more {
            return Ok(values);
        }
        values.push(value);
    }

    Err(vm.make_range_error("Promise iterable produced too many values"))
}

fn combine(vm: &mut Vm, args: &[JsValue], kind: &str) -> JsValue {
    let ctor = static_constructor(vm);
    let iterable = args.first().cloned().unwrap_or(JsValue::Undefined);
    let inputs = match collect_iterable_values(vm, &iterable) {
        Ok(inputs) => inputs,
        Err(exc) => return make_rejected_promise(vm, exc),
    };

    let Some((promise, target)) = capability(vm, ctor) else { return JsValue::Undefined };
    let values = JsValue::new_array(Vec::new());
    if inputs.is_empty() {
        match kind {
            "any" => reject_all(vm, &target, values),
            "race" => {}
            _ => settle_promise(vm, &target, "fulfilled", &values),
        }
        return promise;
    }
    let state = JsValue::new_object();
    state.set_property(kind.into(), JsValue::Bool(true));
    state.set_property("target".into(), target.clone());
    state.set_property("values".into(), values);
    set_state_number(&state, "remaining", inputs.len());
    for (i, input) in inputs.into_iter().enumerate() {
        let normalized = promise_resolve(vm, &[input]);
        let reaction = |fulfilled| make_bound_native(
            "__promise_combinator__",
            combinator_reaction,
            vec![state.clone(), JsValue::Number(i as f64), JsValue::Bool(fulfilled)],
        );
        attach_then(vm, &normalized, reaction(true), reaction(false));
    }
    promise
}

pub fn promise_all(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    combine(vm, args, "all")
}

pub fn promise_all_settled(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    combine(vm, args, "allSettled")
}

pub fn promise_race(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    combine(vm, args, "race")
}

pub fn promise_any(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    combine(vm, args, "any")
}

// ═══════════════════════════════════════════════════════════
// Helper
// ═══════════════════════════════════════════════════════════

fn call_callback(vm: &mut Vm, callback: &JsValue, args: &[JsValue]) -> JsValue {
    if callback.is_function() {
        vm.call_value(callback, args, JsValue::Undefined)
    } else {
        JsValue::Undefined
    }
}

fn callable(value: &JsValue) -> bool {
    value.is_function()
        || super::native_proxy::proxy_target(value).is_some_and(|target| target.is_function())
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use alloc::string::String;

    fn run(source: &str) -> String {
        let mut engine = crate::JsEngine::new();
        engine.eval(source);
        engine.eval("out").to_js_string()
    }

    #[test]
    fn derived_promises_use_the_species_constructor() {
        assert_eq!(run("var out=[]; class P extends Promise{}; const p=P.resolve(1), q=Promise.resolve(2);\
            out.push(p instanceof P, p.then(()=>{}) instanceof P, P.all([p]) instanceof P, p.finally(()=>{}) instanceof P,\
                P.reject(1).catch(()=>{}) instanceof P, P.resolve(p)===p, q.then(()=>{}) instanceof P, q.constructor===Promise);\
            p.then(v=>out.push('r'+v)); P.all([1,p]).then(v=>out.push('a'+v));\
            const F=function(run){run(v=>out.push('F'+v),e=>out.push('E'+e))}; q.constructor={[Symbol.species]:F};\
            out.push(q.then(v=>v+1) instanceof F); q.then(()=>{throw 7});\
            try{new Promise(1)}catch(e){out.push(e.name)}"),
            "true,true,true,true,true,true,false,true,true,TypeError,r1,F3,E7,a1,1");
    }

    #[test]
    fn a_replaced_then_is_called_by_catch_and_finally() {
        assert_eq!(run("var out=[]; const then=Promise.prototype.then;\
            Promise.prototype.then=function(...a){out.push('t'+a.length);return then.apply(this,a)};\
            Promise.resolve(1).finally(()=>out.push('f')).catch(()=>{}); Promise.prototype.then=then;\
            out.push(Object.keys(Promise.resolve(1)).includes('then'))"), "t2,t2,false,f");
    }

    #[test]
    fn natives_have_their_standard_shape() {
        assert_eq!(run("var out=[]; const b=new ArrayBuffer(4), u=new Uint8Array(b), R=RegExp.prototype;\
            out.push(b instanceof ArrayBuffer, u.buffer instanceof ArrayBuffer, b.slice(1).byteLength, ArrayBuffer.isView(u), ArrayBuffer.isView(b),\
                String(b), b.constructor===ArrayBuffer, R[Symbol.split].call(/,/,'a,b',1), R[Symbol.search].call(/b/,'ab'),\
                [...'a1b2'.matchAll(/\\d/g)].join(''), 'a1'.matchAll(/\\d/g).next().value[0], Function.prototype(1), Function.prototype()===undefined);\
            try{'a'.matchAll(/a/)}catch(e){out.push(e.name)}"),
            "true,true,3,true,false,[object ArrayBuffer],true,a,1,12,1,,true,TypeError");
    }
}
