// SPDX-License-Identifier: MIT
//! Native templates for small, pure numeric functions. Match the actual
//! instructions at call entry. Neither script names nor cached type feedback
//! are trusted, and no executable memory is allocated by the VM.
use super::Vm;
use crate::bytecode::{Chunk, Constant, Op};
use crate::value::JsValue;

impl Vm {
    /// Called only from ordinary calls after checking stack depth and binding
    /// any leading arguments. Read operands without converting JS values.
    /// On any mismatch return before mutating the stack or charging steps.
    #[inline]
    pub(super) fn numeric_leaf(&self, chunk: &Chunk, args: &[JsValue]) -> Option<(f64, u64)> {
        if chunk.code.len() > 13
            || chunk.call_entry != 3
            || chunk.is_async
            || chunk.is_generator
            || chunk.is_class_constructor
            || self.pending_exception.is_some()
        {
            return None;
        }
        #[cfg(feature = "dispatch-profile")]
        if self.profile.is_some() {
            return None;
        }

        let load = |op: &Op| match *op {
            Op::LoadLocal(i) if i < chunk.parameter_slots => match args.get(i as usize) {
                Some(JsValue::Number(x)) => Some(*x),
                _ => None,
            },
            Op::LoadConst(i) => match chunk.constants.get(i as usize) {
                Some(Constant::Number(x)) => Some(*x),
                _ => None,
            },
            _ => None,
        };

        // Require an explicit Return and the compiler's implicit epilogue.
        // Keep the bytecode evaluation order, including rounding at each
        // arithmetic operation (no multiply-add contraction or reassociation).
        use Op::*;
        let [body @ .., Return, LoadUndefined, Return] = chunk.code.get(chunk.call_entry..)? else {
            return None;
        };
        let count = body.len() + 1;
        if !self.can_fuse(count) {
            return None;
        }
        let value = match body {
            [a, b, Add] => load(a)? + load(b)?,
            [a, b, Sub] => load(a)? - load(b)?,
            [a, b, Mul] => load(a)? * load(b)?,
            [a, b, Div] => load(a)? / load(b)?,
            [a, b, Mul, c, Add] => load(a)? * load(b)? + load(c)?,
            [a, b, c, Mul, Add] => load(a)? + load(b)? * load(c)?,
            [a, b, c, Sub, d, Mul, Add] => load(a)? + (load(b)? - load(c)?) * load(d)?,
            _ => return None,
        };
        Some((value, count as u64))
    }
}
