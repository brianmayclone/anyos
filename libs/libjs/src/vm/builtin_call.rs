//! Calls of built-in methods out of machine code.

use super::{call::CallArgs, native_string, Vm};
use crate::value::{FnKind, JsValue};

impl Vm {
    /// Call an ordinary built-in method whose receiver, function and
    /// arguments end the operand stack. False if nothing was done, because
    /// something else is to be called.
    pub(crate) fn call_simple_builtin(&mut self, callee_index: usize) -> bool {
        let native = {
            let JsValue::Function(callee) = &self.stack[callee_index] else { return false };
            let function = callee.borrow();
            let FnKind::Native(native) = function.kind else { return false };
            if !function.bound_args.is_empty() || function.this_binding.is_some() || !function.params.is_empty()
                || self.frames.len() >= Self::MAX_CALL_DEPTH
            {
                return false;
            }
            native
        };
        // Parsers read their input with one call for each character.
        let read_unit: fn(&mut Vm, &[JsValue]) -> JsValue = native_string::string_char_code_at;
        if core::ptr::fn_addr_eq(native, read_unit) {
            let receiver = callee_index - 1;
            if let Some(unit) = native_string::code_unit(&self.stack[receiver], self.stack.get(callee_index + 1)) {
                self.stack.truncate(callee_index);
                self.stack[receiver] = unit;
                self.last_exception = None;
                self.control_flow_restored = false;
                return true;
            }
        }
        let frame = self.frames.last().map(|frame| frame.chunk.clone());
        let args = CallArgs::take(&mut self.stack, callee_index + 1);
        let callee = self.stack.pop();
        let receiver = self.stack.pop().unwrap_or(JsValue::Undefined);
        self.last_exception = None;
        self.invoke_native(native, args.as_slice(), receiver);
        self.control_flow_restored = false;
        // The function may have replaced itself, and an exception may have
        // removed the frame whose code called this.
        drop(callee);
        self.left_code = frame;
        true
    }
}
