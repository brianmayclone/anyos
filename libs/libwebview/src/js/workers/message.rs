//! What crosses between two engines. JavaScript objects never do.

use alloc::{rc::Rc, string::String, vec::Vec};
use core::cell::RefCell;

use libjs::vm::native_typed_array::{create_arraybuffer, get_buffer};
use libjs::{JsValue, Vm};

/// A value without identity. `webapi/worker.js` turns every message into
/// nested lists of these and builds the objects again on the other side.
pub(super) enum Plain {
    /// Undefined, null, a truth value, a number, or a text of its own.
    Scalar(JsValue),
    List(Vec<Plain>),
    Buffer(Vec<u8>),
}

impl Plain {
    pub(super) fn of(value: &JsValue) -> Option<Self> {
        Some(match value {
            JsValue::Array(list) => Self::List(list.borrow().values_vec().iter().map(Self::of).collect::<Option<_>>()?),
            JsValue::Object(_) => Self::Buffer(get_buffer(value)?.borrow().clone()),
            JsValue::Function(_) => return None,
            value => Self::Scalar(libjs::library::detached(value)),
        })
    }

    pub(super) fn into_value(self, vm: &mut Vm) -> JsValue {
        match self {
            Self::Scalar(value) => value,
            Self::List(list) => JsValue::new_array(list.into_iter().map(|item| item.into_value(vm)).collect()),
            Self::Buffer(bytes) => {
                let buffer = create_arraybuffer(vm, bytes.len());
                if let Some(target) = get_buffer(&buffer) {
                    *target.borrow_mut() = bytes;
                }
                buffer
            }
        }
    }
}

/// What a worker tells the page that made it.
pub(super) enum Report {
    Message(Plain),
    Error { text: String, file: String, line: f64 },
}

/// Lines from a worker to its owner.
#[derive(Default)]
pub(super) struct Outbox {
    pub(super) reports: Vec<Report>,
    /// `close()`: nothing further is delivered to this worker.
    pub(super) closed: bool,
}

pub(super) type SharedOutbox = Rc<RefCell<Outbox>>;
