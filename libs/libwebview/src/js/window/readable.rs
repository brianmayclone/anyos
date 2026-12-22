//! Default ReadableStream reader. Queued bytes and outstanding reads are
//! distinct FIFOs. A close drains existing data, an error discards it.
use super::{
    make_array, native_fn, promise_reject_value, promise_resolve_value, stream_resolved_undefined,
    JsValue, String, Vm,
};
use alloc::vec;
use libjs::vm::native_promise::{make_pending_promise, settle_host_promise};

mod text_pipe;

const DISTURBED: &str = "\0disturbed";
const CTRL: &str = "\0controller";
const STREAM: &str = "\0stream";
const QUEUE: &str = "\0queue";
const READS: &str = "\0reads";
const END: &str = "\0ended";
const FAILED: &str = "\0failed";
const REASON: &str = "\0error";
const CLOSED: &str = "\0closedPromise";
const SOURCE: &str = "\0source";
const BRANCHES: &str = "\0branches";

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

fn size(ctrl: &JsValue) -> usize {
    if let JsValue::Array(a) = ctrl.get_property(QUEUE) {
        a.borrow().elements.len()
    } else {
        0
    }
}

fn result(value: JsValue, done: bool) -> JsValue {
    let item = JsValue::new_object();
    item.set_property(String::from("done"), JsValue::Bool(done));
    item.set_property(String::from("value"), value);
    item
}

fn update(vm: &mut Vm, ctrl: &JsValue) {
    let n = size(ctrl);
    let ended = ctrl.get_property(END).to_boolean();
    let failed = ctrl.get_property(FAILED).to_boolean();
    let desired = if failed {
        JsValue::Null
    } else if ended && n == 0 {
        JsValue::Number(0.)
    } else {
        JsValue::Number(1.0 - n as f64)
    };
    ctrl.set_property(String::from("desiredSize"), desired);
    if ended && n == 0 {
        let reason = ctrl.get_property(REASON);
        while let Some(p) = pop(ctrl, READS) {
            let r = if failed {
                Err(reason.clone())
            } else {
                Ok(result(JsValue::Undefined, true))
            };
            settle_host_promise(vm, &p, r);
        }
        let closed = ctrl.get_property(CLOSED);
        settle_host_promise(
            vm,
            &closed,
            if failed {
                Err(reason)
            } else {
                Ok(JsValue::Undefined)
            },
        );
    }
}

fn branches(ctrl: &JsValue) -> Option<alloc::vec::Vec<JsValue>> {
    if let JsValue::Array(a) = ctrl.get_property(BRANCHES) {
        Some(a.borrow().to_dense_vec())
    } else {
        None
    }
}

fn finish(vm: &mut Vm, ctrl: &JsValue, failure: Option<JsValue>) {
    if ctrl.get_property(END).to_boolean() {
        return;
    }
    ctrl.set_hidden_property(String::from(END), JsValue::Bool(true));
    ctrl.delete_property(SOURCE);
    if let Some(reason) = &failure {
        ctrl.set_hidden_property(String::from(FAILED), JsValue::Bool(true));
        ctrl.set_hidden_property(String::from(REASON), reason.clone());
        ctrl.delete_property(QUEUE);
    }
    if let Some(forks) = branches(ctrl) {
        ctrl.delete_property(BRANCHES);
        for child in forks {
            finish(vm, &child, failure.clone());
        }
    }
    update(vm, ctrl);
}

fn deliver(vm: &mut Vm, ctrl: &JsValue, value: JsValue) {
    if ctrl.get_property(END).to_boolean() {
        return;
    }
    if let Some(forks) = branches(ctrl) {
        for child in forks {
            deliver(vm, &child, value.clone());
        }
    } else if let Some(read) = pop(ctrl, READS) {
        settle_host_promise(vm, &read, Ok(result(value, false)));
    } else {
        push(ctrl, QUEUE, value);
    }
    update(vm, ctrl);
}

fn read(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let ctrl = vm.current_this.get_property(STREAM).get_property(CTRL);
    if ctrl.is_undefined() {
        return promise_reject_value(vm, vm.make_type_error("Reader has no stream"));
    }
    ctrl.set_hidden_property(DISTURBED.into(), JsValue::Bool(true));
    if let Some(value) = pop(&ctrl, QUEUE) {
        update(vm, &ctrl);
        text_pipe::pull(vm, &ctrl);
        return promise_resolve_value(vm, result(value, false));
    }
    if ctrl.get_property(FAILED).to_boolean() {
        return promise_reject_value(vm, ctrl.get_property(REASON));
    }
    if ctrl.get_property(END).to_boolean() {
        return promise_resolve_value(vm, result(JsValue::Undefined, true));
    }
    let pending = make_pending_promise(vm);
    push(&ctrl, READS, pending.clone());
    if text_pipe::pull(vm, &ctrl) {
        return pending;
    }
    let source = ctrl.get_property(SOURCE);
    let pull = source.get_property("pull");
    if pull.is_function() {
        vm.call_value(&pull, &[ctrl], source);
    }
    pending
}

fn cancel(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let reader = vm.current_this.clone();
    let stream = reader.get_property(STREAM);
    let stream = if stream.is_undefined() {
        reader
    } else {
        stream
    };
    let ctrl = stream.get_property(CTRL);
    ctrl.set_hidden_property(DISTURBED.into(), JsValue::Bool(true));
    text_pipe::cancel(vm, &ctrl, args);
    let source = ctrl.get_property(SOURCE);
    let callback = source.get_property("cancel");
    ctrl.delete_property(QUEUE);
    finish(vm, &ctrl, None);
    update(vm, &ctrl);
    if callback.is_function() {
        let value = vm.call_value(&callback, args, source);
        return promise_resolve_value(vm, value);
    }
    promise_resolve_value(vm, JsValue::Undefined)
}

fn lock(vm: &mut Vm) -> Option<JsValue> {
    let stream = vm.current_this.clone();
    if stream.get_property("locked").to_boolean() {
        vm.throw_native(vm.make_type_error("ReadableStream already locked"));
        return None;
    }
    stream.set_property(String::from("locked"), JsValue::Bool(true));
    Some(stream)
}

fn get_reader(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let Some(stream) = lock(vm) else {
        return JsValue::Undefined;
    };
    let ctrl = stream.get_property(CTRL);
    let reader = JsValue::new_object();
    reader.set_hidden_property(String::from(STREAM), stream);
    let closed = make_pending_promise(vm);
    ctrl.set_hidden_property(String::from(CLOSED), closed.clone());
    reader.set_property(String::from("closed"), closed);
    update(vm, &ctrl);
    reader.set_property(String::from("read"), native_fn("read", read));
    reader.set_property(String::from("cancel"), native_fn("cancel", cancel));
    reader.set_property(
        String::from("releaseLock"),
        native_fn("releaseLock", |vm, _| {
            let reader = vm.current_this.clone();
            let stream = reader.get_property(STREAM);
            let ctrl = stream.get_property(CTRL);
            while let Some(p) = pop(&ctrl, READS) {
                settle_host_promise(vm, &p, Err(vm.make_type_error("Reader released")));
            }
            settle_host_promise(
                vm,
                &ctrl.get_property(CLOSED),
                Err(vm.make_type_error("Reader released")),
            );
            ctrl.delete_property(CLOSED);
            reader.delete_property(STREAM);
            stream.set_property(String::from("locked"), JsValue::Bool(false));
            JsValue::Undefined
        }),
    );
    reader
}

fn tee(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let Some(stream) = lock(vm) else {
        return JsValue::Undefined;
    };
    let ctrl = stream.get_property(CTRL);
    ctrl.set_hidden_property(DISTURBED.into(), JsValue::Bool(true));
    let a = make_readable_stream_object();
    let b = make_readable_stream_object();
    let children = [a.get_property(CTRL), b.get_property(CTRL)];
    while let Some(item) = pop(&ctrl, QUEUE) {
        for child in &children {
            deliver(vm, child, item.clone());
        }
    }
    if ctrl.get_property(END).to_boolean() {
        let reason = ctrl
            .get_property(FAILED)
            .to_boolean()
            .then(|| ctrl.get_property(REASON));
        for child in children {
            finish(vm, &child, reason.clone());
        }
    } else {
        ctrl.set_hidden_property(String::from(BRANCHES), JsValue::new_array(children.into()));
    }
    update(vm, &ctrl);
    make_array(vec![a, b])
}

pub(super) fn make_readable_stream_object() -> JsValue {
    let ctrl = JsValue::new_object();
    ctrl.set_hidden_property(String::from(QUEUE), JsValue::new_array(vec![]));
    ctrl.set_hidden_property(String::from(READS), JsValue::new_array(vec![]));
    ctrl.set_property(String::from("desiredSize"), JsValue::Number(1.0));
    ctrl.set_property(
        String::from("enqueue"),
        native_fn("enqueue", |vm, args| {
            let ctrl = vm.current_this.clone();
            if ctrl.get_property(END).to_boolean() {
                vm.throw_native(vm.make_type_error("Stream closed"));
            } else {
                deliver(
                    vm,
                    &ctrl,
                    args.first().cloned().unwrap_or(JsValue::Undefined),
                );
            }
            JsValue::Undefined
        }),
    );
    ctrl.set_property(
        String::from("close"),
        native_fn("close", |vm, _| {
            finish(vm, &vm.current_this.clone(), None);
            JsValue::Undefined
        }),
    );
    ctrl.set_property(
        String::from("error"),
        native_fn("error", |vm, args| {
            finish(
                vm,
                &vm.current_this.clone(),
                Some(args.first().cloned().unwrap_or(JsValue::Undefined)),
            );
            JsValue::Undefined
        }),
    );
    let stream = JsValue::new_object();
    stream.set_hidden_property(String::from(CTRL), ctrl);
    stream.set_property(String::from("locked"), JsValue::Bool(false));
    stream.set_property(
        String::from("getReader"),
        native_fn("getReader", get_reader),
    );
    stream.set_property(String::from("cancel"), native_fn("cancel", cancel));
    stream.set_property(String::from("tee"), native_fn("tee", tee));
    stream.set_property(
        String::from("pipeTo"),
        native_fn("pipeTo", stream_resolved_undefined),
    );
    stream.set_property(
        String::from("pipeThrough"),
        native_fn("pipeThrough", |vm, args| {
            if let Some(transform) = args.first().filter(|v| !v.get_property("\0decoder").is_undefined()) {
                return text_pipe::connect(vm, transform);
            }
            let readable = args
                .first()
                .cloned()
                .unwrap_or(JsValue::Undefined)
                .get_property("readable");
            if readable.is_undefined() {
                vm.current_this.clone()
            } else {
                readable
            }
        }),
    );
    stream
}

pub(super) fn win_readable_stream(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let stream = make_readable_stream_object();
    let source = args.first().cloned().unwrap_or(JsValue::Undefined);
    let ctrl = stream.get_property(CTRL);
    if source.get_property("pull").is_function() || source.get_property("cancel").is_function() {
        ctrl.set_hidden_property(String::from(SOURCE), source.clone());
    }
    let start = source.get_property("start");
    if start.is_function() {
        vm.call_value(&start, &[ctrl], source);
    }
    stream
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
    let stream = make_readable_stream_object();
    if let (JsValue::Object(o), JsValue::Function(ctor)) = (&stream, vm.get_global("ReadableStream")) {
        o.borrow_mut().prototype = ctor.borrow().prototype.clone();
    }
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
    stream.set_property("locked".into(), JsValue::Bool(true));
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
