//! Array buffers over the memory of WebAssembly.
//!
//! The bytes belong to the memory. When it grows they move, and the buffer
//! that showed them is detached with all its views.

use alloc::rc::{Rc, Weak};
use alloc::vec::Vec;
use core::cell::RefCell;

use super::native_typed_array::{detach_view, ARRAYBUFFER_TAG, DETACHED};
use super::Vm;
use crate::value::{JsObject, JsValue};

const MARK: &str = "\0linear memory";

type Bytes = Rc<RefCell<Vec<u8>>>;

/// The views of such buffers, to detach them later.
#[derive(Default)]
pub(crate) struct Views {
    /// Without any such buffer nothing is noted.
    used: bool,
    list: Vec<Weak<RefCell<JsObject>>>,
    /// When to forget the views that are gone.
    limit: usize,
}

/// An `ArrayBuffer` that shows the bytes of a memory.
pub fn buffer(vm: &mut Vm, bytes: &Bytes) -> JsValue {
    vm.linear_views.used = true;
    let mut object = JsObject::with_tag(ARRAYBUFFER_TAG);
    object.prototype = Some(vm.array_buffer_proto.clone());
    object.set_hidden("byteLength".into(), JsValue::Number(bytes.borrow().len() as f64));
    object.set_hidden(MARK.into(), JsValue::Bool(true));
    object.buffer_data = Some(bytes.clone());
    JsValue::Object(Rc::new(RefCell::new(object)))
}

/// Whether the bytes belong to a memory, so scripts cannot move them.
pub(super) fn is_memory(buffer: &JsValue) -> bool {
    buffer.get_property(MARK).to_boolean()
}

pub(super) fn note(vm: &mut Vm, buffer: &JsValue, view: &JsValue) {
    if !vm.linear_views.used || !is_memory(buffer) {
        return;
    }
    let JsValue::Object(view) = view else { return };
    let views = &mut vm.linear_views;
    if views.list.len() >= views.limit {
        views.list.retain(|view| view.strong_count() > 0);
        views.limit = (views.list.len() * 2).max(256);
    }
    views.list.push(Rc::downgrade(view));
}

/// Leaves a buffer of a memory and its views without bytes.
pub fn detach(vm: &mut Vm, buffer: &JsValue) {
    let JsValue::Object(object) = buffer else { return };
    let Some(old) = object.borrow_mut().buffer_data.replace(Rc::default()) else { return };
    buffer.set_hidden_property("byteLength".into(), JsValue::Number(0.0));
    buffer.set_hidden_property(DETACHED.into(), JsValue::Bool(true));
    vm.linear_views.list.retain(|view| {
        let Some(view) = view.upgrade() else { return false };
        let shows = view.borrow().buffer_data.as_ref().is_some_and(|bytes| Rc::ptr_eq(bytes, &old));
        if shows {
            detach_view(&mut view.borrow_mut());
        }
        !shows
    });
}
