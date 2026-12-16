// SPDX-License-Identifier: MIT
//! Speculative execution of short bytecode sequences. Instructions remain
//! intact for jumps, tracing and the ordinary interpreter fallback.
use super::{LocalSlot, Vm};
use crate::bytecode::{Constant, Op};
use crate::value::{JsObject, JsValue};
use alloc::{rc::Rc, string::String};
use core::cell::RefCell;

impl Vm {
    /// Resolve common reads directly from a local without moving a receiver
    /// onto the operand stack. These guards never invoke user code. A miss
    /// leaves the original instructions, stack and source positions intact.
    #[inline]
    pub(super) fn read_local_member(
        &self,
        frame_idx: usize,
        receiver: &JsValue,
    ) -> Option<(JsValue, usize)> {
        let frame = &self.frames[frame_idx];
        match receiver {
            JsValue::Object(obj) => {
                let Op::GetPropNamed(index) = frame.chunk.code.get(frame.ip)? else {
                    return None;
                };
                let Constant::String(key) = frame.chunk.constants.get(*index as usize)? else {
                    return None;
                };
                if !self.can_fuse(1) || Self::is_private_name(key) {
                    return None;
                }
                let obj = obj.borrow();
                if obj.internal_tag.is_some() {
                    return None;
                }
                let Some(property) = obj.properties.get(key) else {
                    return super::inherited_data(&obj, key).map(|value| (value, 1));
                };
                if property.is_accessor() {
                    return None;
                }
                // A second direct property may be read without cloning
                // the intermediate object. Stop at any observable boundary.
                if let JsValue::Object(child) = &property.value {
                    if let Some(Op::GetPropNamed(index)) = frame.chunk.code.get(frame.ip + 1) {
                        if let Some(Constant::String(name)) =
                            frame.chunk.constants.get(*index as usize)
                        {
                            let child = child.borrow();
                            if self.can_fuse(2)
                                && !Self::is_private_name(name)
                                && child.internal_tag.is_none()
                            {
                                if let Some(data) = child.properties.get(name) {
                                    if !data.is_accessor() {
                                        return Some((data.value.clone(), 2));
                                    }
                                }
                            }
                        }
                    }
                }
                Some((property.value.clone(), 1))
            }
            JsValue::Array(array) => {
                let (index, count) = match frame.chunk.code.get(frame.ip)? {
                    Op::GetPropNamed(name)
                        if matches!(
                            frame.chunk.constants.get(*name as usize), Some(Constant::String(k)) if k == "length"
                        ) =>
                    {
                        (None, 1)
                    }
                    Op::LoadLocal(key)
                        if matches!(frame.chunk.code.get(frame.ip + 1), Some(Op::GetProp)) =>
                    {
                        let LocalSlot::Direct(value) = frame.locals.get(*key as usize)? else {
                            return None;
                        };
                        (Some(Self::numeric_array_index(value)?), 2)
                    }
                    _ => return None,
                };
                if !self.can_fuse(count) {
                    return None;
                }
                let array = array.borrow();
                if !self.plain_array(&array) {
                    return None;
                }
                let value =
                    index.map_or_else(|| JsValue::Number(array.len() as f64), |i| array.get(i));
                Some((value, count))
            }
            _ => None,
        }
    }

    /// A discarded assignment can move its RHS directly into an ordinary
    /// data descriptor. Only create a property when there is no inherited
    /// descriptor to intercept or reject it. Preserve JS object key order
    /// and shape changes through the normal JsObject::set insertion path.
    #[inline]
    pub(super) fn store_discarded(
        &self,
        receiver: &Rc<RefCell<JsObject>>,
        key: &str,
        value: &mut JsValue,
    ) -> bool {
        let mut obj = receiver.borrow_mut();
        if obj.set_hook.is_some() || obj.internal_tag.is_some() {
            return false;
        }
        if let Some(prop) = obj.properties.get_mut(key) {
            if !prop.writable || prop.is_accessor() {
                return false;
            }
            prop.value = core::mem::replace(value, JsValue::Undefined);
            return true;
        }
        if obj.properties.contains_key("__non_extensible__") {
            return false;
        }
        if let Some(proto) = obj.prototype.as_ref() {
            if !Rc::ptr_eq(proto, &self.object_proto) {
                return false;
            }
            let base = proto.borrow();
            if base.prototype.is_some() || base.properties.contains_key(key) {
                return false;
            }
        }
        obj.set(
            String::from(key),
            core::mem::replace(value, JsValue::Undefined),
        );
        true
    }

    /// Predictable numeric loop/branch tests do not need temporary values.
    /// Both operands must be primitive numbers or a plain array length.
    /// Never bypass a getter, conversion, TDZ access or pending budget poll.
    #[inline]
    pub(super) fn branch_on_number(&mut self, frame_idx: usize, left: f64) -> bool {
        let frame = &self.frames[frame_idx];
        let tail = &frame.chunk.code[frame.ip..];
        let (right, skip) = match tail.first() {
            Some(Op::LoadConst(index)) => {
                let Some(Constant::Number(n)) = frame.chunk.constants.get(*index as usize) else {
                    return false;
                };
                (*n, 1)
            }
            Some(Op::LoadLocal(slot)) => match frame.locals.get(*slot as usize) {
                Some(LocalSlot::Direct(JsValue::Number(n))) => (*n, 1),
                Some(LocalSlot::Direct(JsValue::Array(array))) => {
                    let Some(Op::GetPropNamed(index)) = tail.get(1) else {
                        return false;
                    };
                    let key = frame.chunk.constants.get(*index as usize);
                    if !matches!(key, Some(Constant::String(k)) if k == "length") {
                        return false;
                    }
                    let a = array.borrow();
                    if !self.plain_array(&a) {
                        return false;
                    }
                    (a.len() as f64, 2)
                }
                _ => return false,
            },
            _ => return false,
        };
        let result = match tail.get(skip) {
            Some(Op::Lt) => left < right,
            Some(Op::Le) => left <= right,
            Some(Op::Gt) => left > right,
            Some(Op::Ge) => left >= right,
            Some(Op::StrictEq) => left == right,
            Some(Op::StrictNe) => left != right,
            _ => return false,
        };
        let offset = match tail.get(skip + 1) {
            Some(Op::JumpIfTrue(delta)) => {
                if result {
                    *delta
                } else {
                    0
                }
            }
            Some(Op::JumpIfFalse(delta)) => {
                if result {
                    0
                } else {
                    *delta
                }
            }
            _ => return false,
        };
        let count = skip + 2;
        if !self.can_fuse(count) {
            return false;
        }
        let next = (frame.ip + count) as i32 + offset;
        self.frames[frame_idx].ip = next as usize;
        self.steps += count as u64;
        true
    }
}
