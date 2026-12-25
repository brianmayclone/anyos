//! Names that the tests and `tc39_runner` use, on top of the real engine
//! (`libs/libjs` with its `host` feature).

pub use libjs::{Chunk, JsEngine, JsValue, Vm};

/// Extends `JsValue` with index-based array access for the tests.
pub trait JsValueExt {
    /// Access an array element by its index.
    fn get_index(&self, i: usize) -> JsValue;
}

impl JsValueExt for JsValue {
    fn get_index(&self, i: usize) -> JsValue {
        self.get_property(&i.to_string())
    }
}
