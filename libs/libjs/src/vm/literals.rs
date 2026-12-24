//! Objects and arrays written down in a script, made in one step from the
//! values on the operand stack.

use alloc::{rc::Rc, vec::Vec};
use core::cell::RefCell;

use super::{RealmAllocations, Vm};
use crate::text::JsStr;
use crate::value::{JsArray, JsObject, JsValue};

impl Vm {
    /// `{ a: 1, b: 2 }`. These are new properties of a new object (ECMAScript
    /// 13.2.5.5): nothing is looked up, and no setter of a prototype runs.
    /// The names differ from each other.
    pub(crate) fn literal_object(
        prototype: &Rc<RefCell<JsObject>>,
        realm: &mut Option<RealmAllocations>,
        names: &[JsStr],
        values: impl Iterator<Item = JsValue>,
    ) -> JsValue {
        let object = Self::plain_object(prototype, realm);
        if let JsValue::Object(object) = &object {
            let mut object = object.borrow_mut();
            object.properties.reserve(names.len());
            for (name, value) in names.iter().zip(values) {
                object.add_key(name.clone(), value);
            }
        }
        object
    }

    /// `[a, b]`, with `Empty` for gaps.
    pub(crate) fn literal_array(realm: &mut Option<RealmAllocations>, values: Vec<JsValue>) -> JsValue {
        let array = Rc::new(RefCell::new(JsArray::from_vec(values)));
        if let Some(realm) = realm {
            realm.arrays.remember(&array);
        }
        JsValue::Array(array)
    }
}
