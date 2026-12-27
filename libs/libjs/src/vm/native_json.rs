//! JSON.parse and JSON.stringify.

use alloc::borrow::Cow;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::raw_json::Source;
use super::Vm;
use crate::value::*;

// ═══════════════════════════════════════════════════════════
// JSON.stringify
// ═══════════════════════════════════════════════════════════

pub fn json_stringify(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let val = args.first().cloned().unwrap_or(JsValue::Undefined);
    let replacer = args.get(1).cloned().unwrap_or(JsValue::Undefined);

    // §25.5.2 step 4: process the replacer argument up front so abrupt
    // completions from accessor reads on a Proxy/array replacer surface here
    // before any value serialization runs.
    let mut replacer_fn: Option<JsValue> = None;
    let mut property_list: Option<alloc::vec::Vec<JsStr>> = None;
    if matches!(
        replacer,
        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
    ) {
        if replacer.is_function() {
            replacer_fn = Some(replacer.clone());
        } else {
            // Treat as an array-like list of property keys.
            let len_val = vm.get_property_invoking_getter(&replacer, "length");
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            let len_n = super::native_array::to_number_vm(vm, &len_val);
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            let len = if len_n.is_nan() || len_n < 0.0 {
                0
            } else if !len_n.is_finite() {
                usize::MAX
            } else {
                len_n as usize
            };
            let mut list: alloc::vec::Vec<JsStr> = alloc::vec::Vec::new();
            for i in 0..len {
                let key = alloc::format!("{}", i);
                let v = vm.get_property_invoking_getter(&replacer, &key);
                if vm.pending_exception.is_some() {
                    return JsValue::Undefined;
                }
                let item = match v {
                    JsValue::String(s) => Some(s),
                    JsValue::Number(n) => Some(alloc::format!("{}", n).into()),
                    JsValue::Object(_) | JsValue::Array(_) => {
                        // ToString via to_primitive (string hint).
                        let p = vm.to_primitive_for_op(v.clone(), "string");
                        if vm.pending_exception.is_some() {
                            return JsValue::Undefined;
                        }
                        Some(p.to_js_string().into())
                    }
                    _ => None,
                };
                if let Some(s) = item {
                    if !list.contains(&s) {
                        list.push(s);
                    }
                }
            }
            property_list = Some(list);
        }
    }

    // Objects around a number or text count as what they hold.
    let space = args.get(2).map(|space| match space {
        JsValue::Object(object) => object.borrow().primitive_value.as_deref().cloned().unwrap_or(JsValue::Undefined),
        space => space.clone(),
    });
    let indent = space
        .as_ref()
        .map(|v| match v {
            JsValue::Number(n) => {
                let n = *n as usize;
                let mut s = String::new();
                for _ in 0..n.min(10) {
                    s.push(' ');
                }
                s
            }
            JsValue::String(s) => {
                let mut out = String::new();
                for (i, c) in s.chars().enumerate() {
                    if i >= 10 {
                        break;
                    }
                    out.push(c);
                }
                out
            }
            _ => String::new(),
        })
        .unwrap_or_default();

    // §25.5.2 step 11–12: wrap the value in a holder and call SerializeJSONProperty.
    let wrapper = JsValue::Object(JsObject::allocate(Some(vm.object_proto.clone())));
    wrapper.set_property(String::new(), val);
    let mut state = StringifyState {
        ancestors: Vec::new(),
        replacer_fn,
        property_list,
        indent,
    };
    let mut out = String::new();
    match serialize_json_property(vm, &mut state, &mut out, Key::Name(&String::new().into(), 0), &wrapper, 0) {
        Some(true) => JsValue::String(out.into()),
        _ => JsValue::Undefined,
    }
}

/// Where a value sits in its holder.
#[derive(Clone, Copy)]
enum Key<'a> {
    /// A property, which probably is the entry with this number.
    Name(&'a JsStr, usize),
    Index(usize),
}

impl Key<'_> {
    fn text(self) -> JsStr {
        match self {
            Key::Name(name, _) => name.clone(),
            Key::Index(index) => alloc::format!("{index}").into(),
        }
    }

    /// An ordinary value of the holder itself. Nobody can watch it being read.
    fn read(self, holder: &JsValue) -> Option<JsValue> {
        match (self, holder) {
            (Key::Name(name, guess), JsValue::Object(object)) => {
                let object = object.borrow();
                if object.internal_tag.is_some() {
                    return None;
                }
                let at = object.properties.position_near(name, name.key_hash(), guess)?;
                object.properties.at(at).map(|(_, property)| property).filter(|property| !property.is_accessor()).map(|property| property.value.clone())
            }
            (Key::Index(index), JsValue::Array(array)) => {
                array.borrow().elements.get(&index).filter(|value| !matches!(value, JsValue::Empty)).cloned()
            }
            _ => None,
        }
    }
}

/// Whether reading `toJSON` can give anything else than undefined.
fn may_have_to_json(vm: &Vm, value: &JsValue) -> bool {
    let name = &crate::table::TO_JSON;
    let mut above = match value {
        JsValue::Object(object) => {
            let object = object.borrow();
            if object.internal_tag.is_some() || object.properties.has(name) {
                return true;
            }
            object.prototype.clone()
        }
        JsValue::Array(array) => {
            let array = array.borrow();
            if array.properties.has(name) {
                return true;
            }
            Some(array.prototype.clone().unwrap_or_else(|| vm.array_proto.clone()))
        }
        _ => return true,
    };
    while let Some(object) = above {
        let object = object.borrow();
        if object.internal_tag.is_some() || object.properties.has(name) {
            return true;
        }
        above = object.prototype.clone();
    }
    false
}

struct StringifyState {
    ancestors: Vec<JsValue>,
    replacer_fn: Option<JsValue>,
    property_list: Option<alloc::vec::Vec<JsStr>>,
    indent: String,
}

/// §25.5.2.1 SerializeJSONProperty(state, key, holder), appended to `out`.
/// Returns:
/// - `Some(true)` — value serialized
/// - `Some(false)` — value should be omitted (e.g. function, undefined)
/// - `None` — exception is pending; abort
fn serialize_json_property(
    vm: &mut Vm,
    state: &mut StringifyState,
    out: &mut String,
    key: Key<'_>,
    holder: &JsValue,
    depth: usize,
) -> Option<bool> {
    if depth > MAX_JSON_DEPTH {
        return Some(false);
    }
    // Step 1: Get(holder, key) — must invoke accessors.
    let mut value = match key.read(holder) {
        Some(value) => value,
        None => vm.get_property_invoking_getter(holder, &key.text()),
    };
    if vm.pending_exception.is_some() {
        return None;
    }
    // Step 2: objects and BigInts may have `toJSON` (with accessor support).
    if matches!(value, JsValue::Object(_) | JsValue::Array(_) | JsValue::BigInt(_)) && may_have_to_json(vm, &value) {
        let to_json = vm.get_property_invoking_getter(&value, "toJSON");
        if vm.pending_exception.is_some() {
            return None;
        }
        if to_json.is_function() {
            let result = vm.call_value(
                &to_json,
                &[JsValue::String(key.text())],
                value.clone(),
            );
            if let Some(exc) = vm.last_exception.take() {
                vm.pending_exception = Some(exc);
                return None;
            }
            if vm.pending_exception.is_some() {
                return None;
            }
            value = result;
        }
    }
    // Step 3: if a replacer function exists, call it.
    if let Some(replacer) = state.replacer_fn.clone() {
        let result = vm.call_value(
            &replacer,
            &[JsValue::String(key.text()), value.clone()],
            holder.clone(),
        );
        if let Some(exc) = vm.last_exception.take() {
            vm.pending_exception = Some(exc);
            return None;
        }
        if vm.pending_exception.is_some() {
            return None;
        }
        value = result;
    }
    // Step 4: unwrap boxed primitives (Number/String/Boolean wrappers).
    if let JsValue::Object(obj) = &value {
        let prim = obj.borrow().primitive_value.as_deref().cloned();
        if let Some(prim) = prim {
            match prim {
                JsValue::Number(_) | JsValue::String(_) | JsValue::Bool(_) | JsValue::BigInt(_) => {
                    value = prim;
                }
                _ => {}
            }
        }
    }
    if super::is_symbol_value(&value) {
        return Some(false);
    }
    // Step 5–10: serialize.
    match value {
        JsValue::Null => out.push_str("null"),
        JsValue::Bool(true) => out.push_str("true"),
        JsValue::Bool(false) => out.push_str("false"),
        JsValue::String(s) => stringify_string(&s, out),
        JsValue::Number(n) if n.is_nan() || n.is_infinite() => out.push_str("null"),
        JsValue::Number(n) => push_number(out, n),
        JsValue::Array(_) | JsValue::Object(_) => {
            if let Some(text) = super::raw_json::text_of(&value) {
                out.push_str(&text);
                return Some(true);
            }
            // Per spec: dispatch via IsArray so Proxy([]) is handled as an
            // array (the trap may throw on the length read).
            let is_arr = match super::native_array::is_array_value(vm, &value) {
                Some(b) => b,
                None => return None,
            };
            // Check the effective value after toJSON and the replacer. A
            // sibling may reference the same object without forming a cycle.
            if state.ancestors.iter().any(|parent| parent.strict_eq(&value)) {
                let error = vm.make_type_error("Converting circular structure to JSON");
                vm.throw_native(error);
                return None;
            }
            state.ancestors.push(value.clone());
            let result = if is_arr {
                serialize_json_array(vm, state, out, &value, depth + 1)
            } else {
                serialize_json_object(vm, state, out, &value, depth + 1)
            };
            state.ancestors.pop();
            result?;
        }
        JsValue::BigInt(_) => {
            let error = vm.make_type_error("Do not know how to serialize a BigInt");
            vm.throw_native(error);
            return None;
        }
        // Functions, Undefined → omit (caller decides).
        _ => return Some(false),
    }
    Some(true)
}

fn serialize_json_array(
    vm: &mut Vm,
    state: &mut StringifyState,
    out: &mut String,
    value: &JsValue,
    depth: usize,
) -> Option<()> {
    let len_val = vm.get_property_invoking_getter(value, "length");
    if vm.pending_exception.is_some() {
        return None;
    }
    let len_n = super::native_array::to_number_vm(vm, &len_val);
    if vm.pending_exception.is_some() {
        return None;
    }
    let len = if len_n.is_nan() || len_n < 0.0 {
        0
    } else if !len_n.is_finite() {
        usize::MAX
    } else {
        len_n as usize
    };
    if len == 0 {
        out.push_str("[]");
        return Some(());
    }
    let has_indent = !state.indent.is_empty();
    let indent = state.indent.clone();
    out.push('[');
    for i in 0..len {
        if i > 0 {
            out.push(',');
        }
        if has_indent {
            out.push('\n');
            push_indent(out, &indent, depth);
        }
        if !serialize_json_property(vm, state, out, Key::Index(i), value, depth)? {
            out.push_str("null");
        }
    }
    if has_indent {
        out.push('\n');
        push_indent(out, &indent, depth - 1);
    }
    out.push(']');
    Some(())
}

fn serialize_json_object(
    vm: &mut Vm,
    state: &mut StringifyState,
    out: &mut String,
    value: &JsValue,
    depth: usize,
) -> Option<()> {
    let keys: Vec<JsStr> = if let Some(list) = &state.property_list {
        list.clone()
    } else if let JsValue::Object(o) = value {
        o.borrow().keys()
    } else {
        Vec::new()
    };
    let has_indent = !state.indent.is_empty();
    let indent = state.indent.clone();
    out.push('{');
    let mut first = true;
    for (at, key) in keys.iter().enumerate() {
        // The value may turn out to be one that is left out.
        let start = out.len();
        if !first {
            out.push(',');
        }
        if has_indent {
            out.push('\n');
            push_indent(out, &indent, depth);
        }
        stringify_string(key, out);
        out.push(':');
        if has_indent {
            out.push(' ');
        }
        if serialize_json_property(vm, state, out, Key::Name(key, at), value, depth)? {
            first = false;
        } else {
            out.truncate(start);
        }
    }
    if has_indent && !first {
        out.push('\n');
        push_indent(out, &indent, depth - 1);
    }
    out.push('}');
    Some(())
}

/// Maximum nesting depth for JSON.stringify to prevent stack overflow.
const MAX_JSON_DEPTH: usize = 128;

fn stringify_string(s: &str, out: &mut String) {
    out.reserve(s.len() + 2);
    out.push('"');
    let mut rest = s;
    // Lone surrogates are stored as characters of the last plane.
    while let Some(at) = rest.bytes().position(|b| b < 0x20 || matches!(b, b'"' | b'\\') || b >= 0xF4) {
        out.push_str(&rest[..at]);
        let Some(c) = rest[at..].chars().next() else { break };
        rest = &rest[at + c.len_utf8()..];
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0C' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || crate::units::lone(c).is_some() => {
                out.push_str(&alloc::format!("\\u{:04x}", crate::units::point(c)));
            }
            c => out.push(c),
        }
    }
    out.push_str(rest);
    out.push('"');
}

fn push_indent(out: &mut String, indent: &str, depth: usize) {
    for _ in 0..depth {
        out.push_str(indent);
    }
}

// ═══════════════════════════════════════════════════════════
// JSON.parse
// ═══════════════════════════════════════════════════════════

pub fn json_parse(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::strings(vm, args, &[0]) else { return JsValue::Undefined };
    let s = args.first().map(JsValue::to_js_text).unwrap_or_default();
    let bytes = s.as_bytes();
    let mut pos = 0;
    let result = parse_value(vm, &mut Names::default(), &s, &mut pos);
    let val = match result {
        Some(val) => {
            // After parsing, only whitespace should remain
            skip_ws(bytes, &mut pos);
            if pos < bytes.len() {
                let err = vm.make_syntax_error("Unexpected token in JSON");
                vm.throw_native(err);
                return JsValue::Undefined;
            }
            val
        }
        None => {
            let err = vm.make_syntax_error("Unexpected end of JSON input");
            vm.throw_native(err);
            return JsValue::Undefined;
        }
    };

    // §25.5.1.1 step 7: if reviver is callable, wrap the result in a holder
    // object and walk it via InternalizeJSONProperty.
    let reviver = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    if reviver.is_function() {
        let root = JsValue::Object(JsObject::allocate(Some(vm.object_proto.clone())));
        root.set_property(String::new(), val);
        let source = Source::read(&s, &mut 0);
        return internalize_json_property(vm, &root, "", &reviver, source.as_ref()).unwrap_or(JsValue::Undefined);
    }
    val
}

/// §25.5.1.1.1 InternalizeJSONProperty(holder, name, reviver). Returns
/// `None` if an exception is pending so the caller can short-circuit.
fn internalize_json_property(
    vm: &mut Vm,
    holder: &JsValue,
    name: &str,
    reviver: &JsValue,
    source: Option<&Source>,
) -> Option<JsValue> {
    let val = vm.get_property_invoking_getter(holder, name);
    if vm.pending_exception.is_some() {
        return None;
    }
    if matches!(val, JsValue::Object(_) | JsValue::Array(_)) {
        // §25.5.1.1.1 step 2.a: IsArray(val). Proxies must dispatch to their
        // target so a Proxy([]) is treated as an array.
        let is_arr = super::native_array::is_array_value(vm, &val)?;
        if is_arr {
            let len_val = vm.get_property_invoking_getter(&val, "length");
            if vm.pending_exception.is_some() {
                return None;
            }
            let len_n = super::native_array::to_number_vm(vm, &len_val);
            if vm.pending_exception.is_some() {
                return None;
            }
            let len = if len_n.is_nan() || len_n < 0.0 {
                0
            } else if !len_n.is_finite() {
                usize::MAX
            } else {
                len_n as usize
            };
            for i in 0..len {
                let key = alloc::format!("{}", i);
                let new_element = internalize_json_property(vm, &val, &key, reviver, source.and_then(|s| s.at(i)))?;
                if matches!(new_element, JsValue::Undefined) {
                    if !vm.delete_property_or_throw(&val, &key) {
                        return None;
                    }
                    if vm.pending_exception.is_some() {
                        return None;
                    }
                } else {
                    if !vm.create_data_property_or_throw(&val, &key, new_element) {
                        return None;
                    }
                    if vm.pending_exception.is_some() {
                        return None;
                    }
                }
            }
        } else {
            let keys = vm.own_property_keys(&val);
            if vm.pending_exception.is_some() {
                return None;
            }
            for key in keys {
                let new_element = internalize_json_property(vm, &val, &key, reviver, source.and_then(|s| s.named(&key)))?;
                if matches!(new_element, JsValue::Undefined) {
                    if !vm.delete_property_or_throw(&val, &key) {
                        return None;
                    }
                    if vm.pending_exception.is_some() {
                        return None;
                    }
                } else {
                    if !vm.create_data_property_or_throw(&val, &key, new_element) {
                        return None;
                    }
                    if vm.pending_exception.is_some() {
                        return None;
                    }
                }
            }
        }
    }
    let context = JsValue::Object(JsObject::allocate(Some(vm.object_proto.clone())));
    if let Some(text) = source.and_then(|source| source.of(vm, &val)) {
        context.set_property("source".into(), JsValue::String(text.into()));
    }
    let result = vm.call_value(
        reviver,
        &[JsValue::String(String::from(name).into()), val, context],
        holder.clone(),
    );
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
        return None;
    }
    if vm.pending_exception.is_some() {
        return None;
    }
    Some(result)
}

/// The value of a text that contains nothing else.
pub(super) fn parse_one(vm: &mut Vm, text: &str) -> Option<JsValue> {
    let mut pos = 0;
    parse_value(vm, &mut Names::default(), text, &mut pos).filter(|_| pos == text.len())
}

pub(super) fn skip_ws(bytes: &[u8], pos: &mut usize) {
    while *pos < bytes.len() && matches!(bytes[*pos], b' ' | b'\t' | b'\n' | b'\r') {
        *pos += 1;
    }
}

/// Names of properties met so far, written without escapes. The entries of a
/// list have the same few names in the same order.
#[derive(Default)]
struct Names {
    names: Vec<JsStr>,
    /// Which name came after each of them the last time.
    after: [u8; Names::MOST],
    last: usize,
    /// How many properties the object before had.
    count: usize,
}

impl Names {
    const MOST: usize = 16;

    /// The name at `pos`, if it is the one that followed before.
    fn expected(&mut self, bytes: &[u8], pos: &mut usize) -> Option<JsStr> {
        let at = self.after[self.last] as usize;
        let name = self.names.get(at)?;
        let end = *pos + 1 + name.len();
        if bytes.get(*pos) != Some(&b'"') || bytes.get(end) != Some(&b'"') || bytes[*pos + 1..end] != *name.as_bytes() {
            return None;
        }
        *pos = end + 1;
        self.last = at;
        Some(name.clone())
    }

    fn read(&mut self, vm: &mut Vm, text: &str, pos: &mut usize) -> Option<JsStr> {
        if let Some(name) = self.expected(text.as_bytes(), pos) {
            return Some(name);
        }
        let key = parse_string(text, pos)?;
        let plain = matches!(key, Cow::Borrowed(_));
        let known = self.names.iter().position(|name| name.as_str() == key);
        let (at, name) = match known {
            Some(at) => (at, self.names[at].clone()),
            None => {
                let mut name: JsStr = key.into_owned().into();
                vm.names.share(&mut name);
                if !plain || self.names.len() == Self::MOST {
                    return Some(name);
                }
                self.names.push(name.clone());
                (self.names.len() - 1, name)
            }
        };
        self.after[self.last] = at as u8;
        self.last = at;
        Some(name)
    }
}

fn parse_value(vm: &mut Vm, names: &mut Names, text: &str, pos: &mut usize) -> Option<JsValue> {
    let bytes = text.as_bytes();
    skip_ws(bytes, pos);
    match bytes.get(*pos)? {
        b'"' => parse_string(text, pos).map(|s| JsValue::String(s.into_owned().into())),
        b'{' => parse_object(vm, names, text, pos),
        b'[' => parse_array(vm, names, text, pos),
        b't' => parse_literal(bytes, pos, b"true", JsValue::Bool(true)),
        b'f' => parse_literal(bytes, pos, b"false", JsValue::Bool(false)),
        b'n' => parse_literal(bytes, pos, b"null", JsValue::Null),
        _ => parse_number(text, pos),
    }
}

fn parse_literal(bytes: &[u8], pos: &mut usize, expected: &[u8], val: JsValue) -> Option<JsValue> {
    if *pos + expected.len() <= bytes.len() && &bytes[*pos..*pos + expected.len()] == expected {
        *pos += expected.len();
        Some(val)
    } else {
        None
    }
}

/// The text of a string, borrowed if it has no escapes.
pub(super) fn parse_string<'a>(text: &'a str, pos: &mut usize) -> Option<Cow<'a, str>> {
    let bytes = text.as_bytes();
    if bytes.get(*pos) != Some(&b'"') {
        return None;
    }
    *pos += 1;
    let mut made = String::new();
    loop {
        let start = *pos;
        *pos += bytes[start..].iter().position(|&b| b < 0x20 || matches!(b, b'"' | b'\\'))?;
        let run = &text[start..*pos];
        let mark = bytes[*pos];
        *pos += 1;
        match mark {
            b'"' if made.is_empty() => return Some(Cow::Borrowed(run)),
            b'"' => {
                // Halves of a pair may meet here.
                crate::units::append(&mut made, run);
                return Some(Cow::Owned(made));
            }
            b'\\' => crate::units::append(&mut made, run),
            _ => return None,
        }
        let escape = *bytes.get(*pos)?;
        *pos += 1;
        match escape {
            b'"' | b'\\' | b'/' => made.push(escape as char),
            b'n' => made.push('\n'),
            b'r' => made.push('\r'),
            b't' => made.push('\t'),
            b'b' => made.push('\x08'),
            b'f' => made.push('\x0C'),
            b'u' => {
                let digits = bytes.get(*pos..*pos + 4)?;
                let mut code = 0;
                for &digit in digits {
                    code = code * 16 + (digit as char).to_digit(16)?;
                }
                *pos += 4;
                crate::units::push(&mut made, crate::units::unit_char(code as u16));
            }
            _ => return None,
        }
    }
}

fn parse_number(text: &str, pos: &mut usize) -> Option<JsValue> {
    let bytes = text.as_bytes();
    let start = *pos;
    let digits = |pos: &mut usize| {
        let from = *pos;
        while bytes.get(*pos).is_some_and(u8::is_ascii_digit) {
            *pos += 1;
        }
        *pos - from
    };
    if bytes.get(*pos) == Some(&b'-') {
        *pos += 1;
    }
    let zero = bytes.get(*pos) == Some(&b'0');
    let whole = digits(pos);
    if whole == 0 || zero && whole > 1 {
        return None;
    }
    // A number holds every whole number of this length exactly.
    let mut plain = whole <= 15;
    if bytes.get(*pos) == Some(&b'.') {
        *pos += 1;
        plain = false;
        if digits(pos) == 0 {
            return None;
        }
    }
    if matches!(bytes.get(*pos), Some(b'e' | b'E')) {
        *pos += 1;
        plain = false;
        if matches!(bytes.get(*pos), Some(b'+' | b'-')) {
            *pos += 1;
        }
        if digits(pos) == 0 {
            return None;
        }
    }
    let number = &text[start..*pos];
    let value = if plain && !number.starts_with('-') {
        number.bytes().fold(0u64, |value, digit| value * 10 + (digit - b'0') as u64) as f64
    } else {
        parse_js_float(number)
    };
    Some(JsValue::Number(value))
}

fn parse_object(vm: &mut Vm, names: &mut Names, text: &str, pos: &mut usize) -> Option<JsValue> {
    let bytes = text.as_bytes();
    *pos += 1; // skip '{'
    skip_ws(bytes, pos);

    let object = JsObject::allocate(Some(vm.object_proto.clone()));
    if *pos < bytes.len() && bytes[*pos] == b'}' {
        *pos += 1;
        return Some(JsValue::Object(object));
    }
    // Nobody else knows the object yet.
    let mut obj = object.borrow_mut();
    obj.properties.expect(names.count.min(Names::MOST));

    loop {
        skip_ws(bytes, pos);
        let key = names.read(vm, text, pos)?;
        skip_ws(bytes, pos);
        if *pos >= bytes.len() || bytes[*pos] != b':' {
            return None;
        }
        *pos += 1;
        let value = parse_value(vm, names, text, pos)?;
        obj.set_key(key, value);

        skip_ws(bytes, pos);
        if *pos >= bytes.len() {
            return None;
        }
        if bytes[*pos] == b'}' {
            *pos += 1;
            names.count = obj.properties.len();
            drop(obj);
            return Some(JsValue::Object(object));
        }
        if bytes[*pos] == b',' {
            *pos += 1;
        } else {
            return None;
        }
    }
}

fn parse_array(vm: &mut Vm, names: &mut Names, text: &str, pos: &mut usize) -> Option<JsValue> {
    let bytes = text.as_bytes();
    *pos += 1; // skip '['
    skip_ws(bytes, pos);

    let mut elements = Vec::new();

    if *pos < bytes.len() && bytes[*pos] == b']' {
        *pos += 1;
        return Some(JsValue::Array(Rc::new(RefCell::new(JsArray::from_vec(
            elements,
        )))));
    }

    loop {
        let value = parse_value(vm, names, text, pos)?;
        elements.push(value);

        skip_ws(bytes, pos);
        if *pos >= bytes.len() {
            return None;
        }
        if bytes[*pos] == b']' {
            *pos += 1;
            return Some(JsValue::Array(Rc::new(RefCell::new(JsArray::from_vec(
                elements,
            )))));
        }
        if bytes[*pos] == b',' {
            *pos += 1;
        } else {
            return None;
        }
    }
}

#[test]
fn stringify_rejects_cycles_only_on_the_active_path() {
    let mut engine = crate::JsEngine::new();
    let value = engine.eval(r#"
        const obj = {n: 1};
        const arr = [obj, obj];
        const repeated = JSON.stringify(arr);
        obj.loop = obj;
        arr.push(arr);
        function caught(value) {
            try { JSON.stringify(value); } catch (e) { return e.name; }
            return 'missing';
        }
        const objectError = caught(obj);
        const replaced = JSON.stringify(obj, (k, v) => k === 'loop' ? undefined : v);
        delete obj.loop;
        [objectError, caught(arr), repeated, replaced].join('|')
    "#);
    assert_eq!(value.to_js_string(), r#"TypeError|TypeError|[{"n":1},{"n":1}]|{"n":1}"#);
}

#[test]
fn json_text_follows_the_standard() {
    let mut engine = crate::JsEngine::new();
    let value = engine.eval(r##"
        const bad = ['', '01', '1.', '.5', '-', '1e', '+1', '"\n"', '"\t"', '"\\x"', '"\\u12g4"', '"a', '[1,]', '{"a":1,}', '{a:1}', '1 2', 'tru']
            .filter(text => { try { JSON.parse(text); return true; } catch (e) { return e.name != 'SyntaxError'; } });
        const texts = ['0', '-0', '10', '-12.5e+2', '4294967296', '123456789012', '"a\\"b\\\\\\/\\u00e4ü\\ud83d\\ude00"', ' [ 1 , "x" , {"b":[],"a":{}} ] '];
        const good = texts.map(text => JSON.stringify(JSON.parse(text)));
        const same = '\u0001"\\\n\r\t\b\f/ ä😀 \ud800x \udc00';
        const text = JSON.stringify(same);
        const seen = [];
        class Point { constructor() { this.x = 1; } get y() { return 2; } toJSON(key) { seen.push(key); return [key, this.x]; } }
        const holder = { list: [new Point, , undefined, () => 1], p: new Point, skip: undefined, get got() { return 'g'; }, date: new Date(0), box: new Number(3) };
        const lines = JSON.stringify({ a: [1, { b: [] }], c: {}, d: undefined, e: 'z' }, null, 1);
        const pair = JSON.parse('{"a":"\\ud83d\\ude00","a":"\\ud83d😀"}');
        [bad.length, good.join(' '), JSON.parse(text) === same, text, JSON.stringify(holder), seen.join(), lines, JSON.stringify(holder, ['p', 'x', 'box']),
            pair.a.length, Object.is(JSON.parse('-0'), -0), JSON.stringify(undefined)].join('\n')
    "##);
    assert_eq!(value.to_js_string(), concat!(
        "0\n0 0 10 -1250 4294967296 123456789012 \"a\\\"b\\\\/äü😀\" [1,\"x\",{\"b\":[],\"a\":{}}]\ntrue\n",
        "\"\\u0001\\\"\\\\\\n\\r\\t\\b\\f/ ä😀 \\ud800x \\udc00\"\n",
        "{\"list\":[[\"0\",1],null,null,null],\"p\":[\"p\",1],\"got\":\"g\",\"date\":\"1970-01-01T00:00:00.000Z\",\"box\":3}\n0,p\n",
        "{\n \"a\": [\n  1,\n  {\n   \"b\": []\n  }\n ],\n \"c\": {},\n \"e\": \"z\"\n}\n",
        "{\"p\":[\"p\",1],\"box\":3}\n3\ntrue\n",
    ));
}

#[test]
fn json_names_are_predicted_only_when_they_match() {
    let mut engine = crate::JsEngine::new();
    let value = engine.eval(r##"
        const texts = [
            '[{"a":1,"b":2},{"a":3,"b":4},{"b":5,"a":6},{"a":7,"a":8},{"ab":9},{"a":1,"c":{"a":2,"b":{}}},{},{"a":1,"b":2}]',
            '[{"a\\\\":1},{"a\\\\":2},{"a\\"b":3},{"a":4},{"a\\\\":5}]',
            '[{"x":1},{"x"}]', '[{"x":1},{"x', '[{"x":1},{"x"', '[{"x":1},{x:1}]',
            '[123456789012345,1234567890123456,12345678901234567890,-123456789012345,-1,100000000000000000000000]',
            '[' + '{"n1":1,"n2":1,"n3":1,"n4":1,"n5":1,"n6":1,"n7":1,"n8":1,"n9":1,"n10":1,"n11":1,"n12":1,"n13":1,"n14":1,"n15":1,"n16":1,"n17":1,"n18":1},'.repeat(2) + '{"n17":2}]',
        ];
        texts.map(text => { try { const value = JSON.stringify(JSON.parse(text)); return value === text || value; } catch (e) { return e.name; } }).join('\n')
    "##);
    assert_eq!(value.to_js_string(), concat!(
        r#"[{"a":1,"b":2},{"a":3,"b":4},{"b":5,"a":6},{"a":8},{"ab":9},{"a":1,"c":{"a":2,"b":{}}},{},{"a":1,"b":2}]"#,
        "\ntrue\nSyntaxError\nSyntaxError\nSyntaxError\nSyntaxError\n",
        "[123456789012345,1234567890123456,12345678901234567000,-123456789012345,-1,1e+23]\ntrue",
    ));
}
