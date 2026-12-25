// SPDX-License-Identifier: MIT
//! Function values and the variables they share with the code around them.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::*;

impl Vm {
    /// The function of this constant for the running code of a frame.
    pub(crate) fn new_closure(&mut self, frame_idx: usize, idx: u16) -> JsValue {
        let chunk = match &self.frames[frame_idx].chunk.constants[idx as usize] {
            Constant::Function(c) => match &c.pending {
                Some(pending) => pending.compiled.get().unwrap_or(c).clone(),
                None => c.clone(),
            },
            _ => Rc::new(Chunk::new()),
        };
        // Capture upvalue cells as described by the chunk's upvalue_refs.
        let mut upvalue_cells = Vec::with_capacity(chunk.upvalues.len());
        for uv_ref in &chunk.upvalues {
            let cell = if uv_ref.is_local {
                // Capture the shared Rc<RefCell> cell of a captured local.
                match self.frames[frame_idx].locals.get(uv_ref.index as usize) {
                    Some(LocalSlot::Cell(c)) => c.clone(),
                    Some(LocalSlot::Direct(_)) => {
                        // Fallback: promote Direct → Cell on the fly
                        // (should not happen if compiler marks correctly,
                        //  but be safe for edge cases)
                        let val =
                            self.frames[frame_idx].locals[uv_ref.index as usize].get();
                        let c = Rc::new(CapturedCell::new(val));
                        self.frames[frame_idx].locals[uv_ref.index as usize] =
                            LocalSlot::Cell(c.clone());
                        c
                    }
                    None => Rc::new(CapturedCell::new(JsValue::Undefined)),
                }
            } else {
                // Re-capture from this frame's own upvalue cells (upvalue-of-upvalue).
                self.frames[frame_idx]
                    .upvalue_cells
                    .get(uv_ref.index as usize)
                    .cloned()
                    .unwrap_or_else(|| Rc::new(CapturedCell::new(JsValue::Undefined)))
            };
            upvalue_cells.push(cell);
        }
        // Arrow functions lexically capture `this` from the enclosing
        // scope (ES6 §14.2.16).  Regular functions leave this_binding
        // as None so that the caller determines `this` at call time.
        let is_arrow = chunk.is_arrow;
        let this_binding = if is_arrow {
            Some(self.frame_this(frame_idx))
        } else {
            None
        };
        let mut slot = Rc::<RefCell<JsFunction>>::new_uninit();
        let function = RefCell::new(JsFunction {
            name: chunk.name.clone(),
            kind: FnKind::Bytecode(chunk.clone()),
            object_proto: if chunk.is_async || chunk.is_generator {
                Some(self.function_class(chunk.is_async, chunk.is_generator))
            } else {
                None
            },
            this_binding,
            upvalues: if upvalue_cells.is_empty() {
                self.no_captures.clone()
            } else {
                Rc::new(upvalue_cells)
            },
            prototype: None,
            own_props: Default::default(),
            arity: Some(chunk.param_count as u32),
            extras: crate::value::FunctionExtras::scopes(&self.frames[frame_idx].with_scopes),
        });
        Rc::get_mut(&mut slot).unwrap().write(function);
        // SAFETY: Written just before.
        let func_rc = unsafe { slot.assume_init() };
        // Materialise the prototype only when used (construction,
        // reflection or reading .prototype). Otherwise an unused
        // constructor back-link retains every callback's captures.
        if let Some(realm) = &mut self.realm_allocations {
            realm.functions.remember(&func_rc);
        }
        JsValue::Function(func_rc)
    }
}
