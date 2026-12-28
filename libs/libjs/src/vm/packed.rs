//! Values as bytes, for storage that outlives the program.
//!
//! What the structured clone algorithm copies can be written down here, with
//! shared and cyclic references. Objects of the page's host, like a `Blob`,
//! are written by the host. Anything else makes the whole value impossible to
//! pack, so nothing is ever stored in part.
//!
//! Each value starts with a byte for its kind. Lengths have a variable size,
//! numbers and bytes are little endian.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::native_typed_array::{self as typed, TypedArrayKind};
use super::{native_date, native_error, native_regexp, Vm};
use crate::collection::{Shared, Slot};
use crate::value::*;

const UNDEFINED: u8 = 0;
const NULL: u8 = 1;
const FALSE: u8 = 2;
const TRUE: u8 = 3;
const NUMBER: u8 = 4;
const STRING: u8 = 5;
const BIGINT: u8 = 6;
/// An object that came before.
const AGAIN: u8 = 7;
const OBJECT: u8 = 8;
const ARRAY: u8 = 9;
const BUFFER: u8 = 10;
const TYPED_ARRAY: u8 = 11;
const DATA_VIEW: u8 = 12;
const MAP: u8 = 13;
const SET: u8 = 14;
const DATE: u8 = 15;
const REGEXP: u8 = 16;
const WRAPPER: u8 = 17;
const ERROR: u8 = 18;
const HOST: u8 = 19;
/// A small whole number.
const INTEGER: u8 = 20;

/// Deeper values are refused, as reading them needs as much of the stack.
const DEEPEST: usize = 500;

/// How the host writes and reads objects of its own.
#[derive(Clone, Copy)]
pub struct Host {
    pub pack: fn(&JsValue) -> Option<Vec<u8>>,
    pub unpack: fn(&mut Vm, &[u8]) -> Option<JsValue>,
}

/// The bytes of a value, if all of it can be written.
pub fn pack(vm: &Vm, value: &JsValue, host: Host) -> Option<Vec<u8>> {
    let mut writer = Writer { vm, out: Vec::new(), seen: BTreeMap::new(), depth: 0, host };
    writer.value(value)?;
    Some(writer.out)
}

/// The value of such bytes. Damaged ones give nothing.
pub fn unpack(vm: &mut Vm, bytes: &[u8], host: Host) -> Option<JsValue> {
    let mut reader = Reader { rest: bytes, seen: Vec::new(), depth: 0, host };
    let value = reader.value(vm)?;
    reader.rest.is_empty().then_some(value)
}

struct Writer<'a> {
    vm: &'a Vm,
    out: Vec<u8>,
    /// The numbers of objects and buffers by their address.
    seen: BTreeMap<usize, usize>,
    depth: usize,
    host: Host,
}

impl Writer<'_> {
    fn length(&mut self, mut length: usize) {
        while length >= 0x80 {
            self.out.push(length as u8 | 0x80);
            length >>= 7;
        }
        self.out.push(length as u8);
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.length(bytes.len());
        self.out.extend_from_slice(bytes);
    }

    /// True for an object that was written before.
    fn known(&mut self, address: usize) -> bool {
        if let Some(&number) = self.seen.get(&address) {
            self.out.push(AGAIN);
            self.length(number);
            return true;
        }
        self.seen.insert(address, self.seen.len());
        false
    }

    fn value(&mut self, value: &JsValue) -> Option<()> {
        self.depth += 1;
        if self.depth > DEEPEST || super::is_symbol_value(value) {
            return None;
        }
        match value {
            JsValue::Undefined | JsValue::Empty => self.out.push(UNDEFINED),
            JsValue::Null => self.out.push(NULL),
            JsValue::Bool(value) => self.out.push(if *value { TRUE } else { FALSE }),
            JsValue::Number(number) => self.number(*number),
            JsValue::String(text) => {
                self.out.push(STRING);
                self.bytes(text.as_bytes());
            }
            JsValue::BigInt(number) => {
                self.out.extend([BIGINT, number.negative as u8]);
                self.length(number.digits.len());
                number.digits.iter().for_each(|digit| self.out.extend(digit.to_le_bytes()));
            }
            JsValue::Array(array) => self.array(array)?,
            JsValue::Object(object) => self.object(value, object)?,
            JsValue::Function(_) => return None,
        }
        self.depth -= 1;
        Some(())
    }

    fn number(&mut self, number: f64) {
        let whole = number as i32;
        if (0..=0x3FFF).contains(&whole) && (whole as f64).to_bits() == number.to_bits() {
            self.out.push(INTEGER);
            self.length(whole as usize);
        } else {
            self.out.push(NUMBER);
            self.out.extend(number.to_le_bytes());
        }
    }

    fn array(&mut self, array: &Rc<RefCell<JsArray>>) -> Option<()> {
        if self.known(Rc::as_ptr(array) as *const u8 as usize) {
            return Some(());
        }
        let array = array.borrow();
        self.out.push(ARRAY);
        self.length(array.length);
        self.length(array.elements.len());
        let mut next = 0;
        for (&index, value) in array.elements.iter() {
            // The gap before the element, which is nearly always none.
            self.length(index - next);
            next = index + 1;
            self.value(value)?;
        }
        Some(())
    }

    fn buffer(&mut self, bytes: &Rc<RefCell<Vec<u8>>>) {
        if !self.known(Rc::as_ptr(bytes) as *const u8 as usize) {
            self.out.push(BUFFER);
            self.bytes(&bytes.borrow());
        }
    }

    fn object(&mut self, value: &JsValue, object: &Rc<RefCell<JsObject>>) -> Option<()> {
        if let Some(bytes) = typed::get_buffer(value) {
            self.buffer(&bytes);
            return Some(());
        }
        if self.known(Rc::as_ptr(object) as *const u8 as usize) {
            return Some(());
        }
        if let Some((bytes, offset, length, kind)) = typed::get_typed_array_info(value) {
            self.out.extend([TYPED_ARRAY, kind.to_u8()]);
            self.length(offset);
            self.length(length / kind.bytes_per_element());
            self.buffer(&bytes);
            return Some(());
        }
        if let Some((bytes, offset, length)) = typed::data_view_info(value) {
            self.out.push(DATA_VIEW);
            self.length(offset);
            self.length(length);
            self.buffer(&bytes);
            return Some(());
        }
        if let Some(time) = native_date::time_of(value) {
            self.out.push(DATE);
            self.out.extend(time.to_le_bytes());
            return Some(());
        }
        if let Some((source, flags)) = native_regexp::parts(value) {
            self.out.push(REGEXP);
            self.bytes(source.as_bytes());
            self.bytes(flags.as_bytes());
            return Some(());
        }
        if let Some(bytes) = (self.host.pack)(value) {
            self.out.push(HOST);
            self.bytes(&bytes);
            return Some(());
        }
        let object = object.borrow();
        if let Some(slot @ (Slot::Map(entries) | Slot::Set(entries))) = &object.collection {
            let map = matches!(slot, Slot::Map(_));
            let entries: Vec<_> = entries.borrow().entries().cloned().collect();
            self.out.push(if map { MAP } else { SET });
            self.length(entries.len());
            for (key, value) in &entries {
                self.value(key)?;
                if map {
                    self.value(value)?;
                }
            }
            return Some(());
        }
        if let Some(primitive) = &object.primitive_value {
            self.out.push(WRAPPER);
            return self.value(primitive);
        }
        if object.internal_tag.is_some() || object.collection.is_some() || object.buffer_data.is_some() {
            return None;
        }
        if let Some(class) = native_error::class_of(self.vm, &object) {
            self.out.push(ERROR);
            self.bytes(class.as_bytes());
            for name in ["message", "stack"] {
                self.bytes(object.get(name).to_js_string().as_bytes());
            }
            return Some(());
        }
        // Interfaces of the host keep their content elsewhere.
        let mut class = object.prototype.clone();
        while let Some(proto) = class {
            if proto.borrow().properties.contains_key(super::native_symbol::WELL_KNOWN_TO_STRING_TAG) {
                return None;
            }
            class = proto.borrow().prototype.clone();
        }
        self.out.push(OBJECT);
        self.length(object.properties.iter().filter(|(_, property)| property.enumerable).count());
        let mut names: Vec<_> = object.properties.iter().collect();
        names.sort_by_key(|(_, property)| property.order);
        for (name, property) in names {
            // Hidden parts belong to objects this module does not know.
            let mark = matches!(&*name.as_str(), "__null_proto__" | "__non_extensible__") && !property.enumerable;
            if mark {
                continue;
            }
            if name.starts_with("__") && !property.enumerable || property.accessors.is_some() {
                return None;
            }
            if property.enumerable {
                self.bytes(name.as_bytes());
                self.value(&property.value)?;
            }
        }
        Some(())
    }
}

struct Reader<'a> {
    rest: &'a [u8],
    /// Objects and buffers by their number.
    seen: Vec<JsValue>,
    depth: usize,
    host: Host,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.rest.split_at_checked(count)?;
        self.rest = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|bytes| bytes[0])
    }

    fn length(&mut self) -> Option<usize> {
        let mut length = 0u64;
        for shift in (0..56).step_by(7) {
            let byte = self.byte()?;
            length |= u64::from(byte & 0x7F) << shift;
            if byte < 0x80 {
                return usize::try_from(length).ok();
            }
        }
        None
    }

    /// How many values follow. Each of them takes at least a byte.
    fn count(&mut self) -> Option<usize> {
        self.length().filter(|&count| count <= self.rest.len())
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let length = self.length()?;
        self.take(length)
    }

    fn text(&mut self) -> Option<String> {
        core::str::from_utf8(self.bytes()?).ok().map(String::from)
    }

    fn float(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    /// Keeps the place of an object whose content follows.
    fn reserve(&mut self) -> usize {
        self.seen.push(JsValue::Undefined);
        self.seen.len() - 1
    }

    fn value(&mut self, vm: &mut Vm) -> Option<JsValue> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return None;
        }
        let value = match self.byte()? {
            UNDEFINED => JsValue::Undefined,
            NULL => JsValue::Null,
            FALSE => JsValue::Bool(false),
            TRUE => JsValue::Bool(true),
            INTEGER => JsValue::Number(self.length()? as f64),
            NUMBER => JsValue::Number(self.float()?),
            STRING => JsValue::String(self.text()?.into()),
            BIGINT => {
                let negative = self.byte()? != 0;
                let count = self.count()?;
                let digits = self.take(count.checked_mul(4)?)?.chunks_exact(4);
                let digits = digits.map(|digit| u32::from_le_bytes([digit[0], digit[1], digit[2], digit[3]])).collect();
                JsValue::BigInt(Box::new(JsBigInt { negative, digits }))
            }
            AGAIN => {
                let number = self.length()?;
                self.seen.get(number)?.clone()
            }
            kind => self.object(vm, kind)?,
        };
        self.depth -= 1;
        Some(value)
    }

    fn object(&mut self, vm: &mut Vm, kind: u8) -> Option<JsValue> {
        let place = self.reserve();
        // Containers are known before their content, which may refer to them.
        let made = match kind {
            OBJECT => {
                let mut empty = JsObject::new();
                empty.prototype = Some(vm.object_proto.clone());
                let object = Rc::new(RefCell::new(empty));
                self.seen[place] = JsValue::Object(object.clone());
                for _ in 0..self.count()? {
                    let name = self.text()?;
                    let value = self.value(vm)?;
                    object.borrow_mut().define_descriptor(name, Property::data(value));
                }
                return Some(JsValue::Object(object));
            }
            ARRAY => {
                let array = Rc::new(RefCell::new(JsArray::new()));
                self.seen[place] = JsValue::Array(array.clone());
                let length = self.length().filter(|&length| length <= u32::MAX as usize)?;
                let mut index = 0usize;
                for _ in 0..self.count()? {
                    index = index.checked_add(self.length()?).filter(|&index| index < length)?;
                    let value = self.value(vm)?;
                    array.borrow_mut().elements.insert(index, value);
                    index += 1;
                }
                array.borrow_mut().length = length;
                return Some(JsValue::Array(array));
            }
            MAP | SET => {
                let entries = Shared::default();
                let (class, slot) = match kind {
                    MAP => ("Map", Slot::Map(entries.clone())),
                    _ => ("Set", Slot::Set(entries.clone())),
                };
                let mut object = JsObject::with_tag(class);
                object.prototype = super::native_date::prototype_of(vm, class);
                object.collection = Some(slot);
                let object = JsValue::Object(Rc::new(RefCell::new(object)));
                self.seen[place] = object.clone();
                for _ in 0..self.count()? {
                    let key = self.value(vm)?;
                    let value = if kind == MAP { self.value(vm)? } else { key.clone() };
                    entries.borrow_mut().set(key, value);
                }
                return Some(object);
            }
            BUFFER => {
                let bytes = self.bytes()?;
                let buffer = typed::create_arraybuffer(vm, bytes.len());
                typed::get_buffer(&buffer)?.borrow_mut().copy_from_slice(bytes);
                buffer
            }
            TYPED_ARRAY | DATA_VIEW => {
                let element = if kind == TYPED_ARRAY { Some(TypedArrayKind::from_u8(self.byte()?)) } else { None };
                let part = [self.length()? as f64, self.length()? as f64];
                let args = [self.value(vm)?, JsValue::Number(part[0]), JsValue::Number(part[1])];
                typed::get_buffer(&args[0])?;
                match element {
                    Some(element) => typed::create_typed_array(vm, element, &args),
                    None => {
                        let fresh = JsValue::Object(Rc::new(RefCell::new(JsObject::new())));
                        let this = core::mem::replace(&mut vm.current_this, fresh);
                        let made = typed::ctor_dataview(vm, &args);
                        let own = core::mem::replace(&mut vm.current_this, this);
                        if made.is_undefined() { own } else { made }
                    }
                }
            }
            DATE => native_date::at_time(vm, self.float()?),
            REGEXP => {
                let source = self.text()?;
                native_regexp::create_regexp_object(vm, &source, &self.text()?)
            }
            WRAPPER => {
                let primitive = self.value(vm)?;
                super::native_globals::ctor_object(vm, &[primitive])
            }
            ERROR => {
                let class = self.text()?;
                let error = native_error::make(vm, &class, &self.text()?);
                error.set_hidden_property("stack".into(), JsValue::String(self.text()?.into()));
                error
            }
            HOST => (self.host.unpack)(vm, self.bytes()?)?,
            _ => return None,
        };
        if vm.pending_exception.take().is_some() || !made.is_object() {
            return None;
        }
        self.seen[place] = made.clone();
        Some(made)
    }
}
