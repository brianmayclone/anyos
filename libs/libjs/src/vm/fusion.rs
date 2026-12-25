// SPDX-License-Identifier: MIT
//! Speculative execution of short bytecode sequences. Instructions remain
//! intact for jumps, tracing and the ordinary interpreter fallback.
use super::{LocalSlot, Vm};
use crate::bytecode::{Constant, Op};
use crate::value::{JsObject, JsStr, JsValue};
use alloc::rc::Rc;
use core::cell::{Cell, RefCell};

/// Whether an inherited descriptor or exotic prototype may intercept a write.
fn may_intercept(proto: &RefCell<JsObject>, key: &JsStr, hash: u32, depth: u32) -> bool {
    let proto = proto.borrow();
    depth == 0
        || proto.internal_tag.is_some()
        || proto.set_hook.is_some()
        || proto.properties.get_hashed(key, hash).is_some()
        || proto.prototype.as_ref().is_some_and(|next| may_intercept(next, key, hash, depth - 1))
}

/// See `Vm::store_discarded`. Leaves the value in place if it returns false.
pub(crate) fn store(
    receiver: &Rc<RefCell<JsObject>>,
    key: &JsStr,
    value: &mut JsValue,
) -> bool {
    store_near(receiver, key, key.key_hash(), value, &Cell::new(usize::MAX))
}

/// `store` for a place in the code that remembers where the last receiver had
/// the property.
#[inline]
pub(crate) fn store_near(
    receiver: &Rc<RefCell<JsObject>>,
    key: &JsStr,
    hash: u32,
    value: &mut JsValue,
    slot: &Cell<usize>,
) -> bool {
    let mut obj = receiver.borrow_mut();
    if obj.set_hook.is_some() || obj.internal_tag.is_some() || obj.primitive_value.is_some() {
        return false;
    }
    if let Some(at) = obj.properties.position_near(key, hash, slot.get()) {
        slot.set(at);
        let prop = obj.properties.value_at_mut(at);
        if !prop.writable || prop.is_accessor() {
            return false;
        }
        prop.value = core::mem::replace(value, JsValue::Undefined);
        return true;
}
    if obj.properties.has(&crate::table::NON_EXTENSIBLE) {
        return false;
}
    if obj.prototype.as_ref().is_some_and(|proto| may_intercept(proto, key, hash, 16)) {
        return false;
    }
    obj.add_key(key.clone(), core::mem::replace(value, JsValue::Undefined));
    true
}

/// `store` for an assignment whose value is used further, as in `a.x = b.x = 0`.
pub(crate) fn store_kept(receiver: &Rc<RefCell<JsObject>>, key: &JsStr, value: &JsValue) -> bool {
    store(receiver, key, &mut value.clone())
}

/// `store` for a computed name. Names with a meaning of their own, among them
/// symbols and the prototype, are left to the complete assignment.
pub(crate) fn store_computed(receiver: &Rc<RefCell<JsObject>>, key: &JsStr, value: &mut JsValue) -> bool {
    let name = key.as_bytes();
    !name.is_empty()
        && name[0] != b'#'
        && !name.starts_with(b"__")
        && !(receiver.borrow().stores_text && !value.is_plain())
        && store(receiver, key, value)
}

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
                let Some(property) = obj.properties.get_key(key) else {
                    return super::lookup::inherited_data(&obj, key, key.key_hash()).map(|value| (value, 1));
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
                                if let Some(data) = child.properties.get_key(name) {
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
        key: &JsStr,
        value: &mut JsValue,
    ) -> bool {
        store(receiver, key, value)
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

impl Vm {
    /// Comparisons often feed a conditional directly or via && and ||.
    /// Keep a boolean on the stack only if the selected path needs it.
    #[inline]
    pub(super) fn finish_comparison(&mut self, frame_idx: usize, value: bool) {
        let frame = &self.frames[frame_idx];
        let tail = &frame.chunk.code[frame.ip..];
        let (when, offset, duplicated) = match tail {
            [Op::JumpIfFalse(n), ..] => (false, *n, false),
            [Op::JumpIfTrue(n), ..] => (true, *n, false),
            [Op::Dup, Op::JumpIfFalse(n), Op::Pop, ..] => (false, *n, true),
            [Op::Dup, Op::JumpIfTrue(n), Op::Pop, ..] => (true, *n, true),
            _ => {
                self.stack.push(JsValue::Bool(value));
                return;
            }
        };
        let taken = when == value;
        let count = match (duplicated, taken) {
            (false, _) => 1,
            (true, true) => 2,
            (true, false) => 3,
        };
        if !self.can_fuse(count) {
            self.stack.push(JsValue::Bool(value));
            return;
        }
        let next = frame.ip + count;
        self.steps += count as u64;
        if taken && duplicated {
            self.stack.push(JsValue::Bool(value));
        }
        self.frames[frame_idx].ip = if taken {
            (next as i32 + offset) as usize
        } else {
            next
        };
    }

    /// Null equality never coerces its other operand. Inspect local values
    /// in place, falling back for uninitialized bindings and captured cells.
    #[inline]
    pub(super) fn compare_null_local(&mut self, frame_idx: usize) -> bool {
        let frame = &self.frames[frame_idx];
        let [Op::LoadLocal(slot), comparison, ..] = &frame.chunk.code[frame.ip..] else {
            return false;
        };
        let Some(LocalSlot::Direct(value)) = frame.locals.get(*slot as usize) else {
            return false;
        };
        if matches!(value, JsValue::Empty) || !self.can_fuse(2) {
            return false;
        }
        let result = match comparison {
            Op::Eq => value.is_nullish(),
            Op::Ne => !value.is_nullish(),
            Op::StrictEq => matches!(value, JsValue::Null),
            Op::StrictNe => !matches!(value, JsValue::Null),
            _ => return false,
        };
        self.frames[frame_idx].ip += 2;
        self.steps += 2;
        self.finish_comparison(frame_idx, result);
        true
    }
}
