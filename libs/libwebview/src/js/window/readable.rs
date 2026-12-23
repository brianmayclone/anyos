//! ReadableStream with its default reader (WHATWG Streams 4). Queued chunks
//! and outstanding reads are distinct FIFOs. A close drains existing data, an
//! error discards it. Pipes, `tee` and iteration are in `webapi/streams.js`.
use super::{
    make_native_constructor, native_fn, promise_reject_value, promise_resolve_value, JsObject,
    JsValue, String, Vm,
};
use alloc::vec;
use libjs::value::Property;
use libjs::vm::accessor_fn;
use libjs::vm::native_promise::{make_pending_promise, promise_then, settle_host_promise};

const DISTURBED: &str = "\0disturbed";
const LOCKED: &str = "\0locked";
const CTRL: &str = "\0controller";
const STREAM: &str = "\0stream";
const QUEUE: &str = "\0queue";
const READS: &str = "\0reads";
const END: &str = "\0ended";
const FAILED: &str = "\0failed";
const REASON: &str = "\0error";
const CLOSED: &str = "\0closedPromise";
const SOURCE: &str = "\0source";
const PULL: &str = "\0pull";
const CANCEL: &str = "\0cancel";
const STARTED: &str = "\0started";
const PULLING: &str = "\0pulling";
const AGAIN: &str = "\0pullAgain";
const LIMIT: &str = "\0highWaterMark";
const MEASURE: &str = "\0size";
const SIZES: &str = "\0sizes";

/// The window's own interfaces. Pages may replace the public names.
const OWN: &str = "__streams";

type Native = fn(&mut Vm, &[JsValue]) -> JsValue;

fn hide(target: &JsValue, key: &str, value: JsValue) {
    target.set_hidden_property(String::from(key), value);
}

fn flag(target: &JsValue, key: &str) -> bool {
    target.get_property(key).to_boolean()
}

fn push(ctrl: &JsValue, key: &str, value: JsValue) {
    if let JsValue::Array(a) = ctrl.get_property(key) {
        a.borrow_mut().push(value);
    }
}

fn pop(ctrl: &JsValue, key: &str) -> Option<JsValue> {
    if let JsValue::Array(a) = ctrl.get_property(key) {
        let mut a = a.borrow_mut();
        let value = a.elements.pop_first()?.1;
        if a.elements.is_empty() {
            a.length = 0;
        }
        Some(value)
    } else {
        None
    }
}

fn count(ctrl: &JsValue, key: &str) -> usize {
    if let JsValue::Array(a) = ctrl.get_property(key) {
        a.borrow().elements.len()
    } else {
        0
    }
}

/// How much the queue still takes, or None after an error.
fn desired(ctrl: &JsValue) -> Option<f64> {
    if flag(ctrl, FAILED) {
        return None;
    }
    if flag(ctrl, END) && count(ctrl, QUEUE) == 0 {
        return Some(0.0);
    }
    let used = if let JsValue::Array(sizes) = ctrl.get_property(SIZES) {
        sizes.borrow().elements.values().map(|v| v.to_number()).sum()
    } else {
        count(ctrl, QUEUE) as f64
    };
    let limit = ctrl.get_property(LIMIT);
    Some(if limit.is_undefined() { 1.0 } else { limit.to_number() } - used)
}

fn result(value: JsValue, done: bool) -> JsValue {
    let item = JsValue::new_object();
    item.set_property(String::from("done"), JsValue::Bool(done));
    item.set_property(String::from("value"), value);
    item
}

fn invoke(vm: &mut Vm, function: &JsValue, args: &[JsValue], this: JsValue) -> Result<JsValue, JsValue> {
    let earlier = vm.last_exception.take();
    let value = vm.call_value(function, args, this);
    match vm.last_exception.take().or_else(|| vm.pending_exception.take()) {
        Some(error) => Err(error),
        None => {
            vm.last_exception = earlier;
            Ok(value)
        }
    }
}

/// Run one of two steps with the controller once a page's result settles.
fn react(vm: &mut Vm, ctrl: &JsValue, value: JsValue, done: Native, failed: Native) {
    let promise = promise_resolve_value(vm, value);
    let steps = [done, failed].map(|step| {
        let step = native_fn("", step);
        if let JsValue::Function(f) = &step {
            f.borrow_mut().bound_args.push(ctrl.clone());
        }
        step
    });
    let receiver = core::mem::replace(&mut vm.current_this, promise);
    promise_then(vm, &steps);
    vm.current_this = receiver;
}

fn fail(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(ctrl) = args.first() {
        finish(vm, ctrl, Some(args.get(1).cloned().unwrap_or(JsValue::Undefined)));
    }
    JsValue::Undefined
}

fn wants_data(ctrl: &JsValue) -> bool {
    !flag(ctrl, END) && (count(ctrl, READS) > 0 || desired(ctrl).is_some_and(|n| n > 0.0))
}

fn pull(vm: &mut Vm, ctrl: &JsValue) {
    let callback = ctrl.get_property(PULL);
    if !callback.is_function() || !flag(ctrl, STARTED) || !wants_data(ctrl) {
        return;
    }
    if flag(ctrl, PULLING) {
        return hide(ctrl, AGAIN, JsValue::Bool(true));
    }
    hide(ctrl, PULLING, JsValue::Bool(true));
    match invoke(vm, &callback, core::slice::from_ref(ctrl), ctrl.get_property(SOURCE)) {
        Ok(value) => react(vm, ctrl, value, |vm, args| {
            hide(&args[0], PULLING, JsValue::Bool(false));
            if flag(&args[0], AGAIN) {
                hide(&args[0], AGAIN, JsValue::Bool(false));
                pull(vm, &args[0]);
            }
            JsValue::Undefined
        }, fail),
        Err(error) => finish(vm, ctrl, Some(error)),
    }
}

fn update(vm: &mut Vm, ctrl: &JsValue) {
    if !flag(ctrl, END) || count(ctrl, QUEUE) > 0 {
        return;
    }
    let reason = flag(ctrl, FAILED).then(|| ctrl.get_property(REASON));
    while let Some(read) = pop(ctrl, READS) {
        let outcome = match &reason {
            Some(reason) => Err(reason.clone()),
            None => Ok(result(JsValue::Undefined, true)),
        };
        settle_host_promise(vm, &read, outcome);
    }
    let closed = ctrl.get_property(CLOSED);
    if !closed.is_undefined() {
        settle_host_promise(vm, &closed, reason.map_or(Ok(JsValue::Undefined), Err));
    }
}

fn finish(vm: &mut Vm, ctrl: &JsValue, failure: Option<JsValue>) {
    // An error still replaces data that waits after a close.
    if flag(ctrl, FAILED) || (flag(ctrl, END) && (failure.is_none() || count(ctrl, QUEUE) == 0)) {
        return;
    }
    hide(ctrl, END, JsValue::Bool(true));
    for key in [SOURCE, PULL, CANCEL, MEASURE] {
        ctrl.delete_property(key);
    }
    if let Some(reason) = failure {
        hide(ctrl, FAILED, JsValue::Bool(true));
        hide(ctrl, REASON, reason);
        ctrl.delete_property(QUEUE);
        ctrl.delete_property(SIZES);
    }
    update(vm, ctrl);
}

fn deliver(vm: &mut Vm, ctrl: &JsValue, value: JsValue) {
    if flag(ctrl, END) {
        return;
    }
    if let Some(read) = pop(ctrl, READS) {
        settle_host_promise(vm, &read, Ok(result(value, false)));
    } else {
        let measure = ctrl.get_property(MEASURE);
        if measure.is_function() {
            let size = invoke(vm, &measure, core::slice::from_ref(&value), JsValue::Undefined)
                .map(|size| size.to_number())
                .and_then(|size| if size >= 0.0 && size.is_finite() { Ok(size) } else {
                    Err(vm.make_range_error("The size of a chunk must be a finite, non-negative number"))
                });
            match size {
                Ok(size) => push(ctrl, SIZES, JsValue::Number(size)),
                Err(error) => {
                    finish(vm, ctrl, Some(error.clone()));
                    vm.throw_native(error);
                    return;
                }
            }
        }
        push(ctrl, QUEUE, value);
    }
    pull(vm, ctrl);
}

fn read(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let ctrl = vm.current_this.get_property(STREAM).get_property(CTRL);
    if ctrl.is_undefined() {
        return promise_reject_value(vm, vm.make_type_error("Reader has no stream"));
    }
    hide(&ctrl, DISTURBED, JsValue::Bool(true));
    if let Some(value) = pop(&ctrl, QUEUE) {
        pop(&ctrl, SIZES);
        update(vm, &ctrl);
        pull(vm, &ctrl);
        let item = result(value, false);
        return promise_resolve_value(vm, item);
    }
    if flag(&ctrl, FAILED) {
        return promise_reject_value(vm, ctrl.get_property(REASON));
    }
    if flag(&ctrl, END) {
        return promise_resolve_value(vm, result(JsValue::Undefined, true));
    }
    let pending = make_pending_promise(vm);
    push(&ctrl, READS, pending.clone());
    pull(vm, &ctrl);
    pending
}

fn cancel(vm: &mut Vm, ctrl: &JsValue, args: &[JsValue]) -> JsValue {
    hide(ctrl, DISTURBED, JsValue::Bool(true));
    if flag(ctrl, FAILED) {
        return promise_reject_value(vm, ctrl.get_property(REASON));
    }
    let source = ctrl.get_property(SOURCE);
    let callback = ctrl.get_property(CANCEL);
    ctrl.delete_property(QUEUE);
    finish(vm, ctrl, None);
    update(vm, ctrl);
    if !callback.is_function() {
        return promise_resolve_value(vm, JsValue::Undefined);
    }
    let reason = args.first().cloned().unwrap_or(JsValue::Undefined);
    match invoke(vm, &callback, &[reason], source) {
        Ok(value) => {
            let promise = promise_resolve_value(vm, value);
            let receiver = core::mem::replace(&mut vm.current_this, promise);
            let settled = promise_then(vm, &[native_fn("", |_, _| JsValue::Undefined)]);
            vm.current_this = receiver;
            settled
        }
        Err(error) => promise_reject_value(vm, error),
    }
}

fn cancel_stream(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let stream = vm.current_this.clone();
    let ctrl = stream.get_property(CTRL);
    if ctrl.is_undefined() || locked(&stream) {
        return promise_reject_value(vm, vm.make_type_error("Cannot cancel a locked stream"));
    }
    cancel(vm, &ctrl, args)
}

fn cancel_reader(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let ctrl = vm.current_this.get_property(STREAM).get_property(CTRL);
    if ctrl.is_undefined() {
        return promise_reject_value(vm, vm.make_type_error("Reader has no stream"));
    }
    cancel(vm, &ctrl, args)
}

/// `new ReadableStreamDefaultReader(stream)`.
fn reader_ctor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let stream = args.first().cloned().unwrap_or(JsValue::Undefined);
    let ctrl = stream.get_property(CTRL);
    if !vm.is_in_constructor_call() || ctrl.is_undefined() || locked(&stream) {
        vm.throw_native(vm.make_type_error("ReadableStream is locked or not a stream"));
        return JsValue::Undefined;
    }
    let reader = vm.current_this.clone();
    attach(vm, &stream, &ctrl, &reader);
    JsValue::Undefined
}

fn attach(vm: &mut Vm, stream: &JsValue, ctrl: &JsValue, reader: &JsValue) {
    hide(stream, LOCKED, JsValue::Bool(true));
    hide(reader, STREAM, stream.clone());
    let closed = make_pending_promise(vm);
    hide(ctrl, CLOSED, closed.clone());
    hide(reader, CLOSED, closed);
    update(vm, ctrl);
}

fn get_reader(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let stream = vm.current_this.clone();
    let ctrl = stream.get_property(CTRL);
    let options = args.first().cloned().unwrap_or(JsValue::Undefined);
    let mode = vm.get_property_invoking_getter(&options, "mode");
    let problem = if ctrl.is_undefined() {
        "Not a ReadableStream"
    } else if !mode.is_undefined() {
        "This stream has no byte reader"
    } else if locked(&stream) {
        "ReadableStream already locked"
    } else {
        ""
    };
    if !problem.is_empty() {
        vm.throw_native(vm.make_type_error(problem));
        return JsValue::Undefined;
    }
    let reader = instance(vm, "Reader");
    attach(vm, &stream, &ctrl, &reader);
    reader
}

fn release_lock(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let reader = vm.current_this.clone();
    let stream = reader.get_property(STREAM);
    let ctrl = stream.get_property(CTRL);
    if ctrl.is_undefined() {
        return JsValue::Undefined;
    }
    let error = vm.make_type_error("Reader released");
    while let Some(read) = pop(&ctrl, READS) {
        settle_host_promise(vm, &read, Err(error.clone()));
    }
    if flag(&ctrl, END) && count(&ctrl, QUEUE) == 0 {
        let rejected = promise_reject_value(vm, error);
        hide(&reader, CLOSED, rejected);
    } else {
        settle_host_promise(vm, &ctrl.get_property(CLOSED), Err(error));
    }
    ctrl.delete_property(CLOSED);
    reader.delete_property(STREAM);
    hide(&stream, LOCKED, JsValue::Bool(false));
    JsValue::Undefined
}

/// An object of one of the window's own stream interfaces.
fn instance(vm: &mut Vm, name: &str) -> JsValue {
    let object = JsValue::new_object();
    let ctor = vm.get_global("window").get_property(OWN).get_property(name);
    if let (JsValue::Object(object), JsValue::Function(ctor)) = (&object, &ctor) {
        object.borrow_mut().prototype = ctor.borrow().prototype.clone();
    }
    object
}

fn prepare(vm: &mut Vm, stream: &JsValue) -> JsValue {
    let ctrl = instance(vm, "Controller");
    hide(&ctrl, QUEUE, JsValue::new_array(vec![]));
    hide(&ctrl, READS, JsValue::new_array(vec![]));
    hide(stream, CTRL, ctrl.clone());
    ctrl
}

/// `new ReadableStream(source, strategy)`.
fn stream_ctor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !vm.is_in_constructor_call() {
        vm.throw_native(vm.make_type_error("ReadableStream requires new"));
        return JsValue::Undefined;
    }
    let stream = vm.current_this.clone();
    let source = args.first().cloned().unwrap_or(JsValue::Undefined);
    let strategy = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    if source.is_null() {
        vm.throw_native(vm.make_type_error("The source of a ReadableStream is not an object"));
        return JsValue::Undefined;
    }
    let mut members = [JsValue::Undefined, JsValue::Undefined, JsValue::Undefined, JsValue::Undefined];
    for (member, (from, name)) in members.iter_mut().zip([
        (&source, "start"), (&source, "pull"), (&source, "cancel"), (&strategy, "size"),
    ]) {
        if !from.is_nullish() {
            *member = vm.get_property_invoking_getter(from, name);
        }
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if !member.is_undefined() && !member.is_function() {
            vm.throw_native(vm.make_type_error(&alloc::format!("'{name}' is not a function")));
            return JsValue::Undefined;
        }
    }
    let [start, pull_with, cancel_with, measure] = members;
    let limit = if strategy.is_nullish() { JsValue::Undefined } else {
        vm.get_property_invoking_getter(&strategy, "highWaterMark")
    };
    let bytes = !source.is_undefined() && source.get_property("type").to_js_string() == "bytes";
    let limit = if limit.is_undefined() { f64::from(u8::from(!bytes)) } else { limit.to_number() };
    if !(limit >= 0.0) {
        vm.throw_native(vm.make_range_error("Invalid highWaterMark"));
        return JsValue::Undefined;
    }
    let ctrl = prepare(vm, &stream);
    vm.track_realm_object(&ctrl);
    hide(&ctrl, SOURCE, source.clone());
    hide(&ctrl, PULL, pull_with);
    hide(&ctrl, CANCEL, cancel_with);
    hide(&ctrl, LIMIT, JsValue::Number(limit));
    if measure.is_function() {
        hide(&ctrl, MEASURE, measure);
        hide(&ctrl, SIZES, JsValue::new_array(vec![]));
    }
    let mut begun = JsValue::Undefined;
    if start.is_function() {
        match invoke(vm, &start, core::slice::from_ref(&ctrl), source) {
            Ok(value) => begun = value,
            Err(error) => {
                vm.throw_native(error);
                return JsValue::Undefined;
            }
        }
    }
    react(vm, &ctrl, begun, |vm, args| {
        hide(&args[0], STARTED, JsValue::Bool(true));
        pull(vm, &args[0]);
        JsValue::Undefined
    }, fail);
    vm.current_this = stream;
    JsValue::Undefined
}

fn getter(proto: &mut JsObject, name: &str, get: Native) {
    proto.properties.insert(name.into(), Property::accessor(Some(accessor_fn(name, false, get)), None));
}

/// Define the interfaces of this file on a new window.
pub(super) fn install(vm: &Vm, window: &mut JsObject) {
    let stream = make_native_constructor(vm, "ReadableStream", stream_ctor, None);
    let reader = make_native_constructor(vm, "ReadableStreamDefaultReader", reader_ctor, None);
    let ctrl = make_native_constructor(vm, "ReadableStreamDefaultController", super::illegal_constructor, None);
    let proto = |ctor: &JsValue| match ctor {
        JsValue::Function(f) => f.borrow().prototype.clone(),
        _ => None,
    };
    if let Some(proto) = proto(&stream) {
        let mut proto = proto.borrow_mut();
        getter(&mut proto, "locked", |vm, _| JsValue::Bool(locked(&vm.current_this)));
        proto.set("getReader".into(), native_fn("getReader", get_reader));
        proto.set("cancel".into(), native_fn("cancel", cancel_stream));
    }
    if let Some(proto) = proto(&reader) {
        let mut proto = proto.borrow_mut();
        getter(&mut proto, "closed", |vm, _| vm.current_this.get_property(CLOSED));
        proto.set("read".into(), native_fn("read", read));
        proto.set("cancel".into(), native_fn("cancel", cancel_reader));
        proto.set("releaseLock".into(), native_fn("releaseLock", release_lock));
    }
    if let Some(proto) = proto(&ctrl) {
        let mut proto = proto.borrow_mut();
        getter(&mut proto, "desiredSize", |vm, _| desired(&vm.current_this).map_or(JsValue::Null, JsValue::Number));
        proto.set("enqueue".into(), native_fn("enqueue", |vm, args| {
            let ctrl = vm.current_this.clone();
            if flag(&ctrl, END) {
                vm.throw_native(vm.make_type_error("Cannot enqueue: the stream is closed"));
            } else {
                deliver(vm, &ctrl, args.first().cloned().unwrap_or(JsValue::Undefined));
            }
            JsValue::Undefined
        }));
        proto.set("close".into(), native_fn("close", |vm, _| {
            let ctrl = vm.current_this.clone();
            if flag(&ctrl, END) {
                vm.throw_native(vm.make_type_error("Cannot close: the stream is closed"));
            } else {
                finish(vm, &ctrl, None);
            }
            JsValue::Undefined
        }));
        proto.set("error".into(), native_fn("error", |vm, args| {
            let ctrl = vm.current_this.clone();
            finish(vm, &ctrl, Some(args.first().cloned().unwrap_or(JsValue::Undefined)));
            JsValue::Undefined
        }));
    }
    // What the script part needs to know about a controller.
    let own = JsValue::new_object();
    own.set_property("wants".into(), native_fn("wants", |_, args| {
        JsValue::Bool(args.first().is_some_and(wants_data))
    }));
    own.set_property("open".into(), native_fn("open", |_, args| {
        JsValue::Bool(args.first().is_some_and(|ctrl| !flag(ctrl, END)))
    }));
    own.set_property("failure".into(), native_fn("failure", |_, args| match args.first() {
        Some(ctrl) if flag(ctrl, FAILED) => JsValue::new_array(vec![ctrl.get_property(REASON)]),
        _ => JsValue::Undefined,
    }));
    for (name, own_name, ctor) in [
        ("ReadableStream", "Stream", stream),
        ("ReadableStreamDefaultReader", "Reader", reader),
        ("ReadableStreamDefaultController", "Controller", ctrl),
    ] {
        own.set_property(own_name.into(), ctor.clone());
        window.set(name.into(), ctor);
    }
    window.set_hidden(OWN.into(), own);
}

pub(in crate::js) fn is_stream(value: &JsValue) -> bool {
    matches!(value, JsValue::Object(_)) && !value.get_property(CTRL).is_undefined()
}

pub(in crate::js) fn locked(stream: &JsValue) -> bool {
    flag(stream, LOCKED)
}

// The transport has already buffered this finite response. Share its backing
// ArrayBuffer with the queued view instead of allocating another media copy.
pub(in crate::js) fn response_stream(vm: &mut Vm, buffer: &JsValue) -> JsValue {
    let stream = open_response(vm);
    append_response(vm, &stream, buffer);
    close_response(vm, &stream, None);
    stream
}

pub(in crate::js) fn open_response(vm: &mut Vm) -> JsValue {
    let stream = instance(vm, "Stream");
    prepare(vm, &stream);
    stream
}

pub(in crate::js) fn append_response(vm: &mut Vm, stream: &JsValue, buffer: &JsValue) {
    let ctrl = stream.get_property(CTRL);
    if buffer.get_property("byteLength").to_number() > 0. {
        let view = libjs::vm::native_typed_array::ctor_uint8array(vm, core::slice::from_ref(buffer));
        deliver(vm, &ctrl, view);
    }
}

pub(in crate::js) fn close_response(vm: &mut Vm, stream: &JsValue, error: Option<JsValue>) {
    finish(vm, &stream.get_property(CTRL), error);
}

pub(in crate::js) fn response_closed(stream: &JsValue) -> bool {
    stream.get_property(CTRL).get_property(END).to_boolean()
}

pub(in crate::js) fn response_error(stream: &JsValue) -> Option<JsValue> {
    let ctrl = stream.get_property(CTRL);
    ctrl.get_property(FAILED).to_boolean().then(|| ctrl.get_property(REASON))
}

pub(in crate::js) fn disturbed(stream: &JsValue) -> bool {
    stream.get_property(CTRL).get_property(DISTURBED).to_boolean()
}

pub(in crate::js) fn consume(stream: &JsValue) {
    hide(stream, LOCKED, JsValue::Bool(true));
    let ctrl = stream.get_property(CTRL);
    ctrl.set_hidden_property(DISTURBED.into(), JsValue::Bool(true));
    ctrl.delete_property(QUEUE);
}

pub(in crate::js) fn copy_response(vm: &mut Vm, source: &JsValue, target: &JsValue) {
    if let JsValue::Array(a) = source.get_property(CTRL).get_property(QUEUE) {
        for view in a.borrow().elements.values() {
            if let Some(data) = super::super::http::buffer_bytes(view) {
                let buffer = super::super::fetch::snapshot_buffer(vm, &data);
                append_response(vm, target, &buffer);
            }
        }
    }
}
