//! UTF-8 Encoding API. Preserve the byte extent of views and buffer only an
//! incomplete scalar between decode calls. No pointers survive a VM callback.
use super::{native_fn, JsValue, String, Vec, Vm};
use libjs::vm::native_typed_array::{
    create_typed_array, get_buffer, get_typed_array_info, TypedArrayKind,
};

fn error(vm: &mut Vm, text: &str) -> JsValue {
    vm.throw_native(vm.make_type_error(text));
    JsValue::Undefined
}

fn input_string(vm: &mut Vm, args: &[JsValue]) -> String {
    args.first()
        .filter(|v| !v.is_undefined())
        .and_then(|v| vm.string_of(v))
        .unwrap_or_default()
}

fn encode(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let text = input_string(vm, args);
    let view = create_typed_array(
        vm,
        TypedArrayKind::Uint8,
        &[JsValue::Number(text.len() as f64)],
    );
    if let Some((data, _, _, _)) = get_typed_array_info(&view) {
        data.borrow_mut().copy_from_slice(text.as_bytes());
    }
    view
}

fn encode_into(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((data, off, size, TypedArrayKind::Uint8)) = args.get(1).and_then(get_typed_array_info)
    else {
        return error(vm, "encodeInto requires a Uint8Array");
    };
    let text = input_string(vm, args);
    let mut end = text.len().min(size);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    data.borrow_mut()[off..off + end].copy_from_slice(&text.as_bytes()[..end]);
    let result = JsValue::new_object();
    result.set_property(
        String::from("read"),
        JsValue::Number(text[..end].encode_utf16().count() as f64),
    );
    result.set_property(String::from("written"), JsValue::Number(end as f64));
    result
}

pub(super) fn win_text_encoder(_: &mut Vm, _: &[JsValue]) -> JsValue {
    let enc = JsValue::new_object();
    enc.set_property(
        String::from("encoding"),
        JsValue::String(String::from("utf-8").into()),
    );
    enc.set_property(String::from("encode"), native_fn("encode", encode));
    enc.set_property(
        String::from("encodeInto"),
        native_fn("encodeInto", encode_into),
    );
    enc
}

fn decode(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let dec = vm.current_this.clone();
    let stream = args
        .get(1)
        .is_some_and(|v| v.get_property("stream").to_boolean());
    match decode_chunk(&dec, args.first(), stream) {
        Ok(text) => JsValue::String(text.into()),
        Err(message) => error(vm, message),
    }
}

pub(super) fn decode_chunk(
    dec: &JsValue,
    input: Option<&JsValue>,
    stream: bool,
) -> Result<String, &'static str> {
    let mut bytes = Vec::new();
    if let JsValue::Array(a) = dec.get_property("\0tail") {
        bytes.extend(
            a.borrow()
                .elements
                .values()
                .take(3)
                .map(|v| v.to_number() as u8),
        );
    }
    if let Some(input) = input.filter(|v| !v.is_undefined()) {
        if let Some((data, offset, len, _)) = get_typed_array_info(input) {
            bytes.extend_from_slice(&data.borrow()[offset..offset + len]);
        } else if let Some(data) = get_buffer(input) {
            bytes.extend_from_slice(&data.borrow());
        } else if let JsValue::Array(a) = input {
            bytes.extend(a.borrow().elements.values().map(|v| v.to_number() as u8));
        } else {
            return Err("decode requires a BufferSource");
        }
    }
    dec.delete_property("\0tail");
    let fatal = dec.get_property("fatal").to_boolean();
    let mut text = String::new();
    let mut remaining = bytes.as_slice();
    while !remaining.is_empty() {
        match core::str::from_utf8(remaining) {
            Ok(valid) => {
                text.push_str(valid);
                break;
            }
            Err(err) => {
                let (head, rest) = remaining.split_at(err.valid_up_to());
                text.push_str(core::str::from_utf8(head).unwrap());
                if stream && err.error_len().is_none() {
                    let tail = rest.iter().map(|b| JsValue::Number(*b as f64)).collect();
                    dec.set_hidden_property(String::from("\0tail"), JsValue::new_array(tail));
                    break;
                }
                if fatal {
                    dec.delete_property("\0started");
                    return Err("Invalid UTF-8");
                }
                text.push('\u{fffd}');
                remaining = &rest[err.error_len().unwrap_or(rest.len())..];
            }
        }
    }
    let started = dec.get_property("\0started").to_boolean();
    dec.set_hidden_property(
        String::from("\0started"),
        JsValue::Bool(stream && (started || !text.is_empty())),
    );
    if !started && !dec.get_property("ignoreBOM").to_boolean() && text.starts_with('\u{feff}') {
        text.remove(0);
    }
    Ok(text)
}

pub(super) fn win_text_decoder(_: &mut Vm, args: &[JsValue]) -> JsValue {
    let dec = JsValue::new_object();
    dec.set_property(
        String::from("encoding"),
        JsValue::String(String::from("utf-8").into()),
    );
    for name in ["fatal", "ignoreBOM"] {
        let enabled = args
            .get(1)
            .is_some_and(|v| v.get_property(name).to_boolean());
        dec.set_property(String::from(name), JsValue::Bool(enabled));
    }
    dec.set_property(String::from("decode"), native_fn("decode", decode));
    dec
}
