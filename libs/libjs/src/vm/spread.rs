//! Takes all values out of an iterable: `[...a]`, `f(...a)`, `Array.from(a)`.
//! https://tc39.es/ecma262/#sec-runtime-semantics-arrayaccumulation

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::Vm;
use crate::value::*;

impl Vm {
    /// The exception a script or native left behind.
    fn thrown(&mut self) -> Result<(), JsValue> {
        match self.pending_exception.take().or_else(|| self.last_exception.take()) {
            Some(exception) => Err(exception),
            None => Ok(()),
        }
    }

    fn each_value(&mut self, source: &JsValue, mut take: impl FnMut(JsValue)) -> Result<(), JsValue> {
        let iterator = self.create_iterator(source);
        self.thrown()?;
        loop {
            let (value, more) = self.iter_next_for(&iterator);
            self.thrown()?;
            if !more || matches!(value, JsValue::Empty) {
                return Ok(());
            }
            take(value);
        }
    }

    /// All values of an iterable, or the exception on the way.
    pub(super) fn values_of(&mut self, source: &JsValue) -> Result<Vec<JsValue>, JsValue> {
        if let JsValue::Array(array) = source {
            return Ok(array.borrow().to_dense_vec());
        }
        let mut values = Vec::new();
        self.each_value(source, |value| values.push(value))?;
        Ok(values)
    }

    pub(super) fn spread_into(&mut self, target: &Rc<RefCell<JsArray>>, source: &JsValue) -> Result<(), JsValue> {
        if let JsValue::Array(array) = source {
            target.borrow_mut().extend_from(&array.borrow());
            return Ok(());
        }
        self.each_value(source, |value| target.borrow_mut().push(value))
    }
}
