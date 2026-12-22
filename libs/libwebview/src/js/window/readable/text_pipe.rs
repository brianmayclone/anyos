// SPDX-License-Identifier: MIT
//! Incremental UTF-8 transformation. Read one chunk at a time through the
//! default reader, including asynchronous chunks and already buffered bodies.
use super::*;

const READER: &str = "\0pipeReader";
const DECODER: &str = "\0decoder";
const SINK: &str = "\0pipeSink";
const BUSY: &str = "\0pipeBusy";

pub(super) fn connect(vm: &mut Vm, transform: &JsValue) -> JsValue {
    let sink = transform.get_property("writable");
    if sink.get_property("locked").to_boolean() {
        vm.throw_native(vm.make_type_error("Decoder already in use"));
        return JsValue::Undefined;
    }
    let reader = get_reader(vm, &[]);
    if reader.is_undefined() {
        return JsValue::Undefined;
    }
    sink.set_property("locked".into(), JsValue::Bool(true));
    let output = transform.get_property("readable");
    let ctrl = output.get_property(CTRL);
    vm.track_realm_object(&ctrl);
    ctrl.set_hidden_property(READER.into(), reader);
    ctrl.set_hidden_property(SINK.into(), sink);
    ctrl.set_hidden_property(DECODER.into(), transform.get_property(DECODER));
    pull(vm, &ctrl);
    output
}

fn reaction(ctrl: &JsValue, callback: fn(&mut Vm, &[JsValue]) -> JsValue) -> JsValue {
    let func = native_fn("decodeChunk", callback);
    if let JsValue::Function(f) = &func {
        f.borrow_mut().bound_args.push(ctrl.clone());
    }
    func
}

pub(super) fn pull(vm: &mut Vm, ctrl: &JsValue) -> bool {
    let reader = ctrl.get_property(READER);
    if reader.is_undefined() {
        return false;
    }
    if size(ctrl) == 0 && !ctrl.get_property(BUSY).to_boolean() {
        ctrl.set_hidden_property(BUSY.into(), JsValue::Bool(true));
        let next = vm.call_value(&reader.get_property("read"), &[], reader);
        vm.call_value(
            &next.get_property("then"),
            &[reaction(ctrl, chunk), reaction(ctrl, failed)],
            next,
        );
    }
    true
}

fn release(vm: &mut Vm, ctrl: &JsValue) {
    let reader = ctrl.get_property(READER);
    ctrl.get_property(SINK)
        .set_property("locked".into(), JsValue::Bool(false));
    for name in [READER, SINK, DECODER, BUSY] {
        ctrl.delete_property(name);
    }
    vm.call_value(&reader.get_property("releaseLock"), &[], reader);
}

pub(super) fn cancel(vm: &mut Vm, ctrl: &JsValue, args: &[JsValue]) {
    let reader = ctrl.get_property(READER);
    if !reader.is_undefined() {
        vm.call_value(&reader.get_property("cancel"), args, reader);
        release(vm, ctrl);
    }
}

fn failed(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let [ctrl, reason] = args {
        if !ctrl.get_property(READER).is_undefined() {
            release(vm, ctrl);
            finish(vm, ctrl, Some(reason.clone()));
        }
    }
    JsValue::Undefined
}

fn chunk(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let [ctrl, item] = args else {
        return JsValue::Undefined;
    };
    let decoder = ctrl.get_property(DECODER);
    if decoder.is_undefined() {
        return JsValue::Undefined;
    }
    ctrl.delete_property(BUSY);
    let done = item.get_property("done").to_boolean();
    let input = item.get_property("value");
    match super::super::codec::decode_chunk(&decoder, Some(&input), !done) {
        Ok(text) if !text.is_empty() => deliver(vm, ctrl, JsValue::String(text.into())),
        Ok(_) => {}
        Err(message) => {
            let reason = vm.make_type_error(message);
            cancel(vm, ctrl, core::slice::from_ref(&reason));
            finish(vm, ctrl, Some(reason));
            return JsValue::Undefined;
        }
    }
    if done {
        // Forward the close first. Reactions to pending reads observe the
        // pipe's locks until the shutdown job releases the source reader.
        finish(vm, ctrl, None);
        vm.enqueue_microtask(
            native_fn("releasePipe", |vm, args| {
                if let Some(ctrl) = args
                    .first()
                    .filter(|v| !v.get_property(READER).is_undefined())
                {
                    release(vm, ctrl);
                }
                JsValue::Undefined
            }),
            vec![ctrl.clone()],
        );
    } else {
        pull(vm, ctrl);
    }
    JsValue::Undefined
}
