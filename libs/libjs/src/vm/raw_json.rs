//! `JSON.rawJSON`, `JSON.isRawJSON` and the source text that a reviver of
//! `JSON.parse` gets (https://tc39.es/proposal-json-parse-with-source/).

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::native_json::{parse_one, parse_string, skip_ws};
use super::Vm;
use crate::value::*;

const TAG: &str = "__raw_json__";

pub fn raw_json(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let undefined = [JsValue::Undefined];
    let args = if args.is_empty() { &undefined[..] } else { args };
    let Some(args) = &super::native_string::strings(vm, args, &[0]) else { return JsValue::Undefined };
    let text = args[0].to_js_text();
    let bytes = text.as_bytes();
    let blank = |byte: Option<&u8>| byte.is_none_or(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'));
    // Only a single value that is no object, without anything around it.
    let fits = !blank(bytes.first()) && !blank(bytes.last()) && !matches!(bytes[0], b'{' | b'[');
    if !fits || parse_one(vm, &text).is_none() {
        let error = vm.make_syntax_error("Invalid value for JSON.rawJSON");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let mut raw = JsObject::new();
    raw.set("rawJSON".into(), JsValue::String(text));
    raw.properties.insert("__null_proto__".into(), Property::hidden(JsValue::Bool(true)));
    raw.internal_tag = Some(TAG.into());
    let raw = JsValue::Object(Rc::new(RefCell::new(raw)));
    super::native_object::freeze_value(Some(&raw));
    raw
}

pub fn is_raw_json(_: &mut Vm, args: &[JsValue]) -> JsValue {
    JsValue::Bool(args.first().is_some_and(|value| text_of(value).is_some()))
}

/// The text to write for an object that `rawJSON` made.
pub(super) fn text_of(value: &JsValue) -> Option<JsStr> {
    let JsValue::Object(object) = value else { return None };
    let object = object.borrow();
    if object.internal_tag.as_deref() != Some(TAG) {
        return None;
    }
    match &object.properties.get("rawJSON")?.value {
        JsValue::String(text) => Some(text.clone()),
        _ => None,
    }
}

/// Where the values of a parsed text were written.
pub(super) enum Source<'a> {
    Plain(&'a str),
    Array(Vec<Source<'a>>),
    Object(Vec<(String, Source<'a>)>),
}

impl<'a> Source<'a> {
    /// `text` is known to be valid.
    pub(super) fn read(text: &'a str, pos: &mut usize) -> Option<Self> {
        let bytes = text.as_bytes();
        skip_ws(bytes, pos);
        let start = *pos;
        let open = *bytes.get(start)?;
        if open == b'"' {
            parse_string(text, pos)?;
            return Some(Self::Plain(&text[start..*pos]));
        }
        if !matches!(open, b'[' | b'{') {
            let end = |b: &u8| matches!(b, b',' | b']' | b'}' | b' ' | b'\t' | b'\n' | b'\r');
            *pos = bytes[start..].iter().position(end).map_or(bytes.len(), |length| start + length);
            return Some(Self::Plain(&text[start..*pos]));
        }
        let (mut list, mut named) = (Vec::new(), Vec::new());
        loop {
            // Behind the bracket or the comma.
            *pos += 1;
            skip_ws(bytes, pos);
            if matches!(bytes.get(*pos)?, b']' | b'}') {
                break;
            }
            if open == b'[' {
                list.push(Self::read(text, pos)?);
            } else {
                let name = parse_string(text, pos)?.into_owned();
                skip_ws(bytes, pos);
                *pos += 1;
                named.push((name, Self::read(text, pos)?));
            }
            skip_ws(bytes, pos);
            if bytes.get(*pos)? != &b',' {
                break;
            }
        }
        *pos += 1;
        Some(if open == b'[' { Self::Array(list) } else { Self::Object(named) })
    }

    pub(super) fn at(&self, index: usize) -> Option<&Self> {
        match self {
            Self::Array(list) => list.get(index),
            _ => None,
        }
    }

    /// The last one of several with the same name counts.
    pub(super) fn named(&self, name: &str) -> Option<&Self> {
        match self {
            Self::Object(named) => named.iter().rev().find(|(own, _)| own == name).map(|(_, source)| source),
            _ => None,
        }
    }

    /// The text of `value`, unless the reviver has replaced it meanwhile.
    pub(super) fn of(&self, vm: &mut Vm, value: &JsValue) -> Option<&'a str> {
        let Self::Plain(text) = self else { return None };
        parse_one(vm, text).filter(|then| then.strict_eq(value)).map(|_| *text)
    }
}
