// SPDX-License-Identifier: MIT
//! One walk along the prototype chain for a named property.
//!
//! The complete `[[Get]]` asks for proxies, getters and values one after the
//! other. Nearly every access ends at an ordinary descriptor, which a single
//! walk finds and hashes the name only once. Everything exotic is left to
//! the complete path.

use super::*;
use crate::table::hash;

pub(super) enum Found {
    Value(JsValue),
    /// To be called with the original receiver.
    Getter(JsValue),
    /// Use the complete lookup.
    Unknown,
}

/// Prototypes of values that are not ordinary objects.
pub(crate) struct Protos<'a> {
    pub array: &'a Rc<RefCell<JsObject>>,
    pub object: &'a Rc<RefCell<JsObject>>,
    pub string: &'a Rc<RefCell<JsObject>>,
    pub function: &'a Rc<RefCell<JsObject>>,
    pub array_shapes: (u32, u32),
}

impl Protos<'_> {
    /// Arrays with custom properties may have indexed descriptors, a
    /// custom prototype or integrity constraints. All of these, and any
    /// changes to the standard prototype chain, use the generic path.
    #[inline]
    pub fn plain_array(&self, array: &JsArray) -> bool {
        if !array.properties.is_empty() || array.prototype.is_some() {
            return false;
        }
        let proto = self.array.borrow();
        let base = self.object.borrow();
        proto.has_shape(self.array_shapes.0)
            && base.has_shape(self.array_shapes.1)
            && proto.prototype.as_ref().is_some_and(|p| Rc::ptr_eq(p, self.object))
            && base.prototype.is_none()
    }
}

/// Longer chains still work through the complete lookup.
const MAX_DEPTH: u32 = 32;

fn descriptor(property: &Property) -> Found {
    if !property.is_accessor() {
        return Found::Value(property.value.clone());
    }
    match property.getter() {
        Some(getter) => Found::Getter(getter.clone()),
        None => Found::Value(JsValue::Undefined),
    }
}

/// `plain` tells that no object so far had internal slots. Only then does the
/// end of the chain prove that the property does not exist.
fn walk(object: &RefCell<JsObject>, name: &str, hash: u32, plain: bool, depth: u32) -> Found {
    let object = object.borrow();
    if object.internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
        return Found::Unknown;
    }
    if let Some(property) = object.properties.get_hashed(name, hash) {
        return descriptor(property);
    }
    let plain = plain && object.internal_tag.is_none() && object.primitive_value.is_none();
    match &object.prototype {
        Some(parent) if depth > 1 => walk(parent, name, hash, plain, depth - 1),
        // An array or a function may continue the chain.
        None if plain => match object.properties.get("__proto__") {
            Some(next) if !matches!(next.value, JsValue::Undefined | JsValue::Null) => Found::Unknown,
            _ => Found::Value(JsValue::Undefined),
        },
        _ => Found::Unknown,
    }
}

/// The property of `receiver` or its prototypes. The receiver itself is
/// borrowed by the caller.
fn find_in(receiver: &JsObject, name: &str, hash: u32) -> Found {
    // Wrapped strings own a length. The debugging hook exists only on reads.
    if receiver.primitive_value.is_some()
        || receiver.internal_tag.as_deref() == Some(native_proxy::PROXY_TAG)
    {
        return Found::Unknown;
    }
    if let Some(property) = receiver.properties.get_hashed(name, hash) {
        return descriptor(property);
    }
    // A missing prototype may stand for an implicit Object.prototype.
    let Some(parent) = &receiver.prototype else { return Found::Unknown };
    let found = walk(parent, name, hash, receiver.internal_tag.is_none(), MAX_DEPTH);
    match found {
        Found::Value(JsValue::Undefined)
            if name == "_DumpException" || receiver.properties.contains_key("__proto__") =>
        {
            Found::Unknown
        }
        found => found,
    }
}

/// Class statics keep their accessors under a prefixed name.
pub(super) fn has_static_accessor(function: &JsFunction, name: &str) -> bool {
    const PREFIX: &[u8] = b"__get_";
    if function.own_props.is_empty() {
        return false;
    }
    let mut key = [0u8; 80];
    let end = PREFIX.len() + name.len();
    if end > key.len() {
        return true;
    }
    key[..PREFIX.len()].copy_from_slice(PREFIX);
    key[PREFIX.len()..end].copy_from_slice(name.as_bytes());
    core::str::from_utf8(&key[..end]).map_or(true, |key| function.own_props.contains_key(key))
}

/// The property of any value, see `Vm::find_named`.
pub(super) fn find(protos: &Protos, value: &JsValue, name: &str, hash: u32) -> Found {
    // Indices may belong to strings, arrays and typed arrays.
    if name == "length" && !matches!(value, JsValue::Object(_))
        || name == "__proto__"
        || name.as_bytes().first().is_none_or(u8::is_ascii_digit)
    {
        return Found::Unknown;
    }
    match value {
        JsValue::Object(object) => find_in(&object.borrow(), name, hash),
        JsValue::Array(array) => {
            let array = array.borrow();
            if !array.properties.is_empty() {
                if let Some(property) = array.properties.get_hashed(name, hash) {
                    return descriptor(property);
                }
                if array.properties.contains_key("__proto__") {
                    return Found::Unknown;
                }
            }
            walk(array.prototype.as_ref().unwrap_or(protos.array), name, hash, true, MAX_DEPTH)
        }
        JsValue::String(text) if !text.starts_with("__symbol_") => {
            walk(protos.string, name, hash, false, MAX_DEPTH)
        }
        JsValue::Function(function) => {
            let function = function.borrow();
            if has_static_accessor(&function, name) {
                return Found::Unknown;
            }
            if let Some(value) = function.own_props.get_hashed(name, hash) {
                return Found::Value(value.clone());
            }
            if matches!(name, "name" | "prototype") {
                return Found::Unknown;
            }
            match &function.object_proto {
                None => walk(protos.function, name, hash, false, MAX_DEPTH),
                Some(parent @ JsValue::Function(_)) => find(protos, parent, name, hash),
                Some(_) => Found::Unknown,
            }
        }
        _ => Found::Unknown,
    }
}

impl Vm {
    /// Look up a property that is not a private name.
    pub(super) fn find_named(&self, value: &JsValue, name: &str) -> Found {
        self.find_hashed(value, name, hash(name))
    }

    #[inline]
    pub(super) fn find_key(&self, value: &JsValue, name: &JsStr) -> Found {
        self.find_hashed(value, name, name.key_hash())
    }

    #[inline]
    fn find_hashed(&self, value: &JsValue, name: &str, hash: u32) -> Found {
        find(&self.protos(), value, name, hash)
    }

    #[inline]
    pub(super) fn protos(&self) -> Protos<'_> {
        Protos {
            array: &self.array_proto,
            object: &self.object_proto,
            string: &self.string_proto,
            function: &self.function_proto,
            array_shapes: self.initial_array_shapes,
        }
    }
}

/// Marks a prototype whose objects have further properties, see
/// `Vm::named_property`. Like any tag, it makes the end of the chain undecided.
pub const NAMED_TAG: &str = "NamedProperties";

impl Vm {
    /// What only the host knows about an object without this property.
    pub(super) fn find_named_property(&mut self, value: &JsValue, name: &str) -> Option<JsValue> {
        let find = self.named_property?;
        let mut next = match value {
            JsValue::Object(object) => object.borrow().prototype.clone(),
            JsValue::Array(list) => list.borrow().prototype.clone(),
            _ => return None,
        };
        for _ in 0..MAX_DEPTH {
            let parent = next?;
            let parent = parent.borrow();
            if parent.internal_tag.as_deref() == Some(NAMED_TAG) {
                drop(parent);
                return find(self, value, name);
            }
            next = parent.prototype.clone();
        }
        None
    }

    pub(super) fn get_or_named(&mut self, value: &JsValue, name: &str) -> JsValue {
        match self.get_property_with_proto(value, name) {
            JsValue::Undefined => self.find_named_property(value, name).unwrap_or(JsValue::Undefined),
            found => found,
        }
    }
}

/// An own property is already known to be missing. Return the inherited data
/// property, if an ordinary chain can decide it.
pub(super) fn inherited_data(receiver: &JsObject, name: &str, hash: u32) -> Option<JsValue> {
    if name.as_bytes().first().is_none_or(u8::is_ascii_digit) && receiver.internal_tag.is_some() {
        return None;
    }
    match find_in(receiver, name, hash) {
        Found::Value(value) => Some(value),
        _ => None,
    }
}
