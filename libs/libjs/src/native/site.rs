//! What one place in the code remembers about the property it reads.

use crate::table::Entry;
use crate::text::JsStr;
use crate::value::{JsObject, JsValue, Property};
use crate::vm::fast::member;
use crate::vm::lookup::Protos;
use crate::vm::native_proxy::PROXY_TAG;
use crate::vm::Vm;
use alloc::rc::Rc;
use core::cell::{Cell, RefCell};

/// A named property or global variable in the code.
#[repr(C)]
pub(super) struct Site {
    /// Where the last receiver itself had the property: the number of the
    /// entry, its distance from the first one, and the name stored there.
    /// Objects made in the same way have it at the same place.
    slot: Cell<usize>,
    distance: Cell<usize>,
    /// Keeps the address of the name from being used for another one.
    seen: RefCell<JsStr>,
    seen_at: Cell<usize>,
    pub(super) key: JsStr,
    hash: u32,
    /// Neither an index nor a name with a meaning of its own.
    ordinary: bool,
    /// A global variable of this name is a property of the window.
    pub(super) of_window: bool,
    /// Where the last prototype had it, and the name stored there. This is
    /// only where a search begins.
    above: Cell<usize>,
    above_name: RefCell<JsStr>,
}

pub(super) const SITE_SLOT: i32 = core::mem::offset_of!(Site, slot) as i32;
pub(super) const SITE_DISTANCE: i32 = core::mem::offset_of!(Site, distance) as i32;
pub(super) const SITE_SEEN: i32 = core::mem::offset_of!(Site, seen_at) as i32;

enum Answer {
    Value(JsValue),
    /// This function has to run for the value.
    Getter(JsValue),
    /// The general lookup has to decide.
    Open,
}

impl Site {
    pub(super) fn new(key: JsStr) -> Self {
        let first = key.as_bytes().first().copied();
        Self {
            slot: Cell::new(usize::MAX),
            distance: Cell::new(0),
            seen: RefCell::new(key.clone()),
            seen_at: Cell::new(0),
            hash: key.key_hash(),
            ordinary: first.is_some_and(|first| !first.is_ascii_digit() && first != b'#')
                && !matches!(key.as_str(), "length" | "__proto__" | "_DumpException" | "name" | "prototype"),
            of_window: !matches!(key.as_str(), "window" | "self" | "globalThis") && !key.starts_with("__"),
            above: Cell::new(usize::MAX),
            above_name: RefCell::new(key.clone()),
            key,
        }
    }

    /// A property that is plain data, see `member`. Otherwise `getter` may
    /// receive the function that has to run for it.
    #[inline]
    pub(super) fn read(&self, protos: &Protos, receiver: &JsValue, getter: &mut Option<JsValue>) -> Option<JsValue> {
        if self.ordinary {
            let answer = match receiver {
                JsValue::Object(object) => self.of_object(&object.borrow()),
                JsValue::Array(array) => {
                    let array = array.borrow();
                    if array.properties.is_empty() {
                        self.above(array.prototype.as_ref().unwrap_or(protos.array), true)
                    } else {
                        Answer::Open
                    }
                }
                JsValue::Function(function) => {
                    let function = function.borrow();
                    let own = &function.own_props;
                    if own.is_empty() {
                        match function.object_proto {
                            None => self.above(protos.function, false),
                            Some(_) => Answer::Open,
                        }
                    } else if own.getter(&self.key).is_some() {
                        Answer::Open
                    } else {
                        match own.get_hashed(&self.key, self.hash) {
                            Some(value) => Answer::Value(value.clone()),
                            None if function.object_proto.is_none() => self.above(protos.function, false),
                            None => Answer::Open,
                        }
                    }
                }
                // Symbols are texts as well.
                JsValue::String(text) if !text.starts_with("__") => self.above(protos.string, false),
                _ => Answer::Open,
            };
            match answer {
                Answer::Value(value) => return Some(value),
                Answer::Getter(function) => {
                    *getter = Some(function);
                    return None;
                }
                Answer::Open => {}
            }
        }
        member(protos, receiver, &self.key)
    }

    fn of_object(&self, object: &JsObject) -> Answer {
        if object.primitive_value.is_some() || object.internal_tag.as_deref() == Some(PROXY_TAG) {
            return Answer::Open;
        }
        if let Some(slot) = object.properties.position_near(&self.key, self.hash, self.slot.get()) {
            let Some((name, property)) = object.properties.at(slot) else { return Answer::Open };
            if property.is_accessor() {
                return property.getter().map_or(Answer::Open, |getter| Answer::Getter(getter.clone()));
            }
            self.learn(slot, name);
            return Answer::Value(property.value.clone());
        }
        match &object.prototype {
            // The end of the chain says nothing if it continues elsewhere.
            Some(parent) => self.above(parent, object.internal_tag.is_none() && !object.properties.has(&crate::table::PROTO)),
            None => Answer::Open,
        }
    }

    /// Search the prototypes. `plain` tells that the end of the chain proves
    /// that there is no such property.
    fn above(&self, first: &Rc<RefCell<JsObject>>, mut plain: bool) -> Answer {
        let mut current = first.clone();
        for _ in 0..16 {
            let next = {
                let object = current.borrow();
                if object.internal_tag.as_deref() == Some(PROXY_TAG) {
                    return Answer::Open;
                }
                let found = object.properties.position_near(&self.above_name.borrow(), self.hash, self.above.get());
                if let Some(slot) = found {
                    let Some((name, property)) = object.properties.at(slot) else { return Answer::Open };
                    if self.above.replace(slot) != slot || !self.above_name.borrow().ptr_eq(name) {
                        self.above_name.replace(name.clone());
                    }
                    if property.is_accessor() {
                        return property.getter().map_or(Answer::Open, |getter| Answer::Getter(getter.clone()));
                    }
                    if matches!(property.value, JsValue::Undefined) {
                        return Answer::Open;
                    }
                    return Answer::Value(property.value.clone());
                }
                plain &= object.internal_tag.is_none() && object.primitive_value.is_none();
                match &object.prototype {
                    Some(parent) => parent.clone(),
                    None if plain && !object.properties.has(&crate::table::PROTO) => return Answer::Value(JsValue::Undefined),
                    None => return Answer::Open,
                }
            };
            current = next;
        }
        Answer::Open
    }

    /// See `Vm::window_data`. `above` is where the engine keeps the window.
    #[inline]
    pub(super) fn global(&self, outer: &Rc<RefCell<JsObject>>) -> Option<JsValue> {
        if !self.of_window {
            return Vm::window_data(outer, &self.key);
        }
        let globals = outer.borrow();
        let known = globals.properties.at(self.above.get()).filter(|(name, _)| name.as_str() == "window");
        let window = match known {
            Some((_, property)) => property,
            None => {
                let Some(at) = globals.properties.position("window") else {
                    drop(globals);
                    return Vm::window_data(outer, &self.key);
                };
                self.above.set(at);
                globals.properties.at(at)?.1
            }
        };
        let JsValue::Object(window) = &window.value else { return None };
        let window = window.borrow();
        let slot = window.properties.position_near(&self.seen.borrow(), self.hash, self.slot.get())?;
        let (name, property) = window.properties.at(slot)?;
        if property.is_accessor() {
            return None;
        }
        self.learn(slot, name);
        Some(property.value.clone())
    }

    /// The object that `global` has just read from.
    pub(super) fn window(&self, outer: &Rc<RefCell<JsObject>>) -> Option<JsValue> {
        let globals = outer.borrow();
        let (name, window) = self.of_window.then(|| globals.properties.at(self.above.get()))??;
        (name.as_str() == "window" && !window.is_accessor()).then(|| window.value.clone())
    }

    /// See `fusion::store`.
    #[inline]
    pub(super) fn store(&self, receiver: &Rc<RefCell<JsObject>>, value: &mut JsValue) -> bool {
        crate::vm::fusion::store_near(receiver, &self.key, self.hash, value, &self.slot)
    }

    /// Remember where the receiver had the property.
    fn learn(&self, slot: usize, name: &JsStr) {
        self.slot.set(slot);
        self.distance.set(slot * size_of::<Entry<Property>>());
        // SAFETY: `Layout::probe` made sure that a name is one address.
        let address = unsafe { core::ptr::read(name as *const JsStr as *const usize) };
        if self.seen_at.replace(address) != address {
            self.seen.replace(name.clone());
        }
    }
}
