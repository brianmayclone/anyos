//! Parts of objects and functions that few of them have.
//!
//! Scripts create objects and functions by the million. What only some of
//! them need lives in a block of its own, which the first change creates.
//! Reading and writing look the same as for the other fields.

use super::*;
use core::ops::{Deref, DerefMut};

#[derive(Clone)]
pub struct Extras<T>(Option<Box<T>>);

impl<T> Default for Extras<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> core::fmt::Debug for Extras<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(if self.0.is_some() { "Extras" } else { "None" })
    }
}

impl<T> From<T> for Extras<T> {
    fn from(parts: T) -> Self {
        Self(Some(Box::new(parts)))
    }
}

#[derive(Clone)]
pub struct ObjectExtras {
    /// Private entries for WeakMap and WeakSet. These are never JS properties.
    pub(crate) weak_entries: Option<Box<crate::vm::native_weakref::WeakEntries>>,
    /// Storage of Map, Set and their iterators.
    pub collection: Option<crate::collection::Slot>,
    /// Owned storage shared by an ArrayBuffer and its typed views.
    pub(crate) buffer_data: Option<Rc<RefCell<Vec<u8>>>>,
    /// Which part of it a typed array shows, and as what.
    pub(crate) view: Option<Box<crate::vm::native_typed_array::View>>,
    /// Optional hook called when a property is set. Args: (userdata, key, value).
    pub set_hook: Option<fn(*mut u8, &str, &JsValue)>,
    pub set_hook_data: *mut u8,
    /// Sees every write before the hook does. It gives the value to store, or
    /// nothing for a write without effect.
    pub filter: Option<fn(&mut JsObject, &str, &JsValue) -> Option<JsValue>>,
    /// Scripts store strings here, like in a CSSStyleDeclaration.
    pub stores_text: bool,
}

impl ObjectExtras {
    const NONE: &'static Self = &Self::new();

    const fn new() -> Self {
        Self {
            weak_entries: None,
            collection: None,
            buffer_data: None,
            view: None,
            set_hook: None,
            set_hook_data: core::ptr::null_mut(),
            filter: None,
            stores_text: false,
        }
    }
}

impl Deref for JsObject {
    type Target = ObjectExtras;

    #[inline]
    fn deref(&self) -> &ObjectExtras {
        self.extras.0.as_deref().unwrap_or(ObjectExtras::NONE)
    }
}

impl DerefMut for JsObject {
    fn deref_mut(&mut self) -> &mut ObjectExtras {
        self.extras.0.get_or_insert_with(|| Box::new(ObjectExtras::new()))
    }
}

#[derive(Clone)]
pub struct FunctionExtras {
    pub params: Vec<String>,
    /// Arguments pre-bound via `Function.prototype.bind()` — prepended to
    /// the actual call arguments (ES2023 §10.4.1.1 [[Call]]).
    pub bound_args: Vec<JsValue>,
    /// Original constructor for [[Construct]]. Nested binds flatten their argument prefix.
    pub bound_target: Option<Rc<RefCell<JsFunction>>>,
    /// Captured `with`-scope chain at function creation time.
    pub with_scopes: Vec<Rc<RefCell<JsObject>>>,
    /// For class constructors: the super class constructor (used by Op::SuperCall).
    pub super_class: Option<JsValue>,
}

impl FunctionExtras {
    const NONE: &'static Self = &Self::new();

    pub const fn new() -> Self {
        Self {
            params: Vec::new(),
            bound_args: Vec::new(),
            bound_target: None,
            with_scopes: Vec::new(),
            super_class: None,
        }
    }

    pub fn arguments(bound_args: Vec<JsValue>) -> Extras<Self> {
        if bound_args.is_empty() { Extras::default() } else { Self { bound_args, ..Self::new() }.into() }
    }

    pub(crate) fn scopes(with_scopes: &[Rc<RefCell<JsObject>>]) -> Extras<Self> {
        if with_scopes.is_empty() {
            Extras::default()
        } else {
            Self { with_scopes: with_scopes.to_vec(), ..Self::new() }.into()
        }
    }
}

impl JsFunction {
    /// Whether the function has a `prototype` of its own: all that `new`
    /// takes except bound ones, and generators (ECMA-262, 10.4.1.3, 15.5).
    pub(crate) fn has_prototype(&self) -> bool {
        self.own_props.contains_key("prototype") || self.bound_target.is_none() && match &self.kind {
            FnKind::Bytecode(chunk) => chunk.is_constructable() || chunk.is_generator,
            FnKind::Native(_) => matches!(self.own_props.get("__constructable__"), Some(JsValue::Bool(true))),
        }
    }

    /// Everything that only some functions have, to be released.
    pub fn take_extras(&mut self) -> Option<Box<FunctionExtras>> {
        self.extras.0.take()
    }
}

impl Deref for JsFunction {
    type Target = FunctionExtras;

    #[inline]
    fn deref(&self) -> &FunctionExtras {
        self.extras.0.as_deref().unwrap_or(FunctionExtras::NONE)
    }
}

impl DerefMut for JsFunction {
    fn deref_mut(&mut self) -> &mut FunctionExtras {
        self.extras.0.get_or_insert_with(|| Box::new(FunctionExtras::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn objects_stay_small() {
        assert!(size_of::<Property>() <= 32);
        assert!(size_of::<JsObject>() <= 112, "{}", size_of::<JsObject>());
        assert!(size_of::<JsFunction>() <= 144, "{}", size_of::<JsFunction>());
        let mut object = JsObject::new();
        assert!(object.view.is_none() && !object.stores_text && object.extras.0.is_none());
        object.stores_text = true;
        assert!(object.clone().stores_text);
    }
}
