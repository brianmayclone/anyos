// SPDX-License-Identifier: MIT
//! Compact loop for the plain cases of the most frequent instructions.
//!
//! `Vm::run` implements every instruction completely, but reaches code,
//! locals and operands through the frame list each time. This loop holds on
//! to one frame and handles only what cannot throw, call back into script or
//! suspend. Anything else is left untouched at its instruction, where the
//! complete loop continues.

use super::lookup::{find, Found, Protos};
use super::*;

/// A property that is plain data. Getters, proxies, private names and
/// special receivers need the complete lookup.
#[inline]
pub(crate) fn member(protos: &Protos, receiver: &JsValue, key: &JsStr) -> Option<JsValue> {
    if key.as_bytes().first() == Some(&b'#') {
        return None;
    }
    if let JsValue::Array(array) = receiver {
        if key.as_str() == "length" {
            let array = array.borrow();
            return protos.plain_array(&array).then(|| JsValue::Number(array.len() as f64));
        }
    }
    match find(protos, receiver, key, key.key_hash()) {
        Found::Value(value) => Some(value),
        _ => None,
    }
}

/// Element of an ordinary array or named data of an ordinary object.
#[inline]
pub(crate) fn computed_member(protos: &Protos, receiver: &JsValue, key: &JsValue) -> Option<JsValue> {
    match (receiver, key) {
        (JsValue::Array(array), JsValue::Number(_)) => {
            let index = Vm::numeric_array_index(key)?;
            let array = array.borrow();
            protos.plain_array(&array).then(|| array.get(index))
        }
        (JsValue::Object(object), JsValue::Number(_)) => {
            let object = object.borrow();
            object.view.as_ref()?;
            let index = Vm::numeric_array_index(key)?;
            Some(native_typed_array::typed_array_get_index(&object, index).unwrap_or(JsValue::Undefined))
        }
        (JsValue::Object(_), JsValue::String(name)) if !name.is_empty() => member(protos, receiver, name),
        _ => None,
    }
}

/// `==` for operands that are compared without conversion.
#[inline]
pub(crate) fn plain_equality(a: &JsValue, b: &JsValue) -> Option<bool> {
    match (a, b) {
        (JsValue::Empty, _) | (_, JsValue::Empty) => None,
        (JsValue::Null | JsValue::Undefined, _) | (_, JsValue::Null | JsValue::Undefined) => {
            Some(a.abstract_eq(b))
        }
        (JsValue::Number(_), JsValue::Number(_)) | (JsValue::Bool(_), JsValue::Bool(_))
        | (JsValue::String(_), JsValue::String(_))
        | (
            JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_),
            JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_),
        ) => Some(a.strict_eq(b)),
        _ => None,
    }
}

/// The next key of a `for`-`in` loop, whose rest is an array.
#[inline]
pub(crate) fn next_key(keys: &JsValue) -> Option<JsValue> {
    let JsValue::Array(keys) = keys else { return None };
    let keys = &mut *keys.borrow_mut();
    loop {
        let (_, key) = keys.elements.pop_first()?;
        if let Some(object) = &keys.prototype {
            let object = object.borrow();
            if object.properties.len() < keys.length && !object.has(&key.to_js_string()) {
                continue;
            }
        }
        return Some(key);
    }
}

/// The names a `for (name in object)` still has to visit. The list keeps the
/// object and how many properties it had: names deleted meanwhile are left out.
pub(super) fn key_list(names: Vec<JsValue>, object: &JsValue) -> JsValue {
    let mut list = crate::value::JsArray::from_vec(names);
    if let JsValue::Object(object) = object {
        if object.borrow().internal_tag.is_none() {
            list.length = object.borrow().properties.len();
            list.prototype = Some(object.clone());
        }
    }
    JsValue::Array(Rc::new(core::cell::RefCell::new(list)))
}

/// Drop the top value. Most are plain and need no destructor.
#[inline(always)]
fn discard(stack: &mut Vec<JsValue>) {
    match stack.last() {
        // SAFETY: The value is initialized and owns nothing.
        Some(value) if value.is_plain() => unsafe { stack.set_len(stack.len() - 1) },
        Some(_) => stack.truncate(stack.len() - 1),
        None => {}
    }
}

impl Vm {
    /// Execute until an instruction needs the complete loop. The caller has
    /// no exception pending. Never crosses the boundary at which the complete
    /// loop checks for cancellation and the step limit.
    pub(super) fn run_fast(&mut self) {
        #[cfg(feature = "host")]
        if self.debug_stack_ops {
            return;
        }
        #[cfg(feature = "dispatch-profile")]
        if self.profile.is_some() {
            return;
        }
        while self.frames.len() > self.run_target_depth && self.run_frame() {}
    }

    /// Whether the complete loop has to act before the next instruction,
    /// because of an exception or the end of a nested run.
    #[inline(always)]
    pub(crate) fn stopped(&self) -> bool {
        self.unwinding || self.pending_exception.is_some() || self.frames.len() <= self.run_target_depth
    }

    /// Call the getter that machine code found for the property which the
    /// current instruction reads. False if the complete loop has to go on.
    fn start_getter(&mut self, getter: JsValue) -> bool {
        let frame = self.frames.len() - 1;
        let Op::GetPropNamed(name) = self.frames[frame].chunk.code[self.frames[frame].ip] else { return false };
        if self.stopped() {
            return false;
        }
        let callee = self.stack.len();
        getter.push_to(&mut self.stack);
        self.frames[frame].ip += 1;
        self.steps += 1;
        if self.enter_stack_call(callee, true) {
            return true;
        }
        if let Constant::String(name) = &self.frames[frame].chunk.constants[name as usize] {
            let outer = core::mem::replace(&mut self.current_property_name, name.clone());
            let called = self.call_simple_builtin(callee);
            self.current_property_name = outer;
            if called {
                return !self.stopped();
            }
        }
        self.stack.pop();
        self.steps -= 1;
        self.frames[frame].ip -= 1;
        false
    }

    /// Run a small callback on the operand stack, without a frame. False if
    /// nothing was done. Afterwards the result lies on the stack, or a frame
    /// above `run_target_depth` has to go on.
    #[cfg(target_arch = "x86_64")]
    pub(super) fn run_leaf(&mut self, callee: &JsValue, args: &[JsValue], this: &JsValue) -> bool {
        let JsValue::Function(function) = callee else { return false };
        let chunk = match &function.borrow().kind {
            crate::value::FnKind::Bytecode(chunk) if chunk.native.leaf().is_some() => chunk.clone(),
            _ => return false,
        };
        let Some((native, entry)) = chunk.native.leaf() else { return false };
        #[cfg(feature = "host")]
        if self.debug_stack_ops {
            return false;
        }
        if self.pending_exception.is_some() || self.unwinding || self.steps + STEP_CHECK_INTERVAL / 4 >= self.next_check {
            return false;
        }
        let Some(next) = self.frames.last().map(|frame| frame.ip) else { return false };
        let base = self.stack.len();
        // Such a function can not ask for more than its parameters.
        let count = args.len().min(chunk.parameter_slots as usize);
        self.stack.reserve(2 + count + native.depth + chunk.local_count as usize + crate::native::SPACE);
        self.stack.push(this.clone());
        self.stack.push(callee.clone());
        self.stack.extend_from_slice(&args[..count]);
        let budget = (self.next_check - self.steps).min(STEP_CHECK_INTERVAL);
        let vm: *mut Self = self;
        let protos = Protos {
            array: &self.array_proto,
            object: &self.object_proto,
            string: &self.string_proto,
            function: &self.function_proto,
            array_shapes: self.initial_array_shapes,
        };
        // SAFETY: The context describes the end of the operand stack. The
        // function either stays above it or gets a frame of its own.
        unsafe {
            let start = self.stack.as_mut_ptr();
            let sp = start.add(self.stack.len());
            let mut context = crate::native::Context {
                sp,
                locals: core::ptr::null_mut(),
                left: budget,
                cells: core::ptr::null(),
                base: start.add(base),
                limit: start.add(self.stack.capacity() - native.depth),
                this: core::ptr::null(),
                protos: &protos,
                globals: &self.globals,
                window: crate::native::address(&self.window),
                old: [0; 2],
                type_names: &self.type_names,
                realm: &mut self.realm_allocations,
                vm,
                switched: crate::native::Switched::No,
                caller: crate::native::NO_CALLER,
            };
            if crate::native::enter_leaf(&mut context, count, 1, next, 0, 0).is_none() {
                (*vm).stack.truncate(base);
                return false;
            }
            let pc = native.run(entry, &mut context);
            let rest = context.left as u32 as i32;
            let vm = &mut *vm;
            vm.stack.set_len(context.sp.offset_from(vm.stack.as_ptr()) as usize);
            vm.steps = (vm.steps + budget).saturating_add_signed(-i64::from(rest));
            if context.switched == crate::native::Switched::Yes {
                vm.frames.last_mut().unwrap().ip = pc;
                if let Some(getter) = vm.getter.take() {
                    vm.start_getter(getter);
                }
            }
        }
        true
    }

    /// Run a callback until its frame, the one above `run_target_depth`, is
    /// gone. The complete loop only takes part if something unusual happens.
    pub(super) fn run_callback(&mut self) -> JsValue {
        if self.steps + 1 >= self.next_check || self.pending_exception.is_some() {
            return self.run();
        }
        self.steps += 1;
        self.run_fast();
        if core::mem::take(&mut self.unwinding) {
            return JsValue::Undefined;
        }
        if self.pending_exception.is_none() && self.frames.len() == self.run_target_depth + 1 {
            let frame = &self.frames[self.run_target_depth];
            if matches!(frame.chunk.code.get(frame.ip), Some(Op::Return)) && self.leave_frame_above(self.run_target_depth) {
                self.steps += 1;
                return self.stack.pop().unwrap_or(JsValue::Undefined);
            }
        }
        self.run()
    }

    /// Return the only operand of the frame to a caller in the same run.
    /// False if nothing was done because the complete loop has to.
    pub(crate) fn leave_frame(&mut self) -> bool {
        self.leave_frame_above(self.run_target_depth + 1)
    }

    fn leave_frame_above(&mut self, lowest: usize) -> bool {
        let depth = self.frames.len();
        if depth <= lowest
            || self.try_handlers.last().is_some_and(|handler| handler.frame_depth >= depth)
        {
            return false;
        }
        let frame = self.frames.last_mut().unwrap();
        let base = frame.stack_base;
        let Some(below) = self.stack.len().checked_sub(base + 1) else { return false };
        if matches!(self.stack[base + below], JsValue::Empty)
            || frame.bind_super_receiver
            || frame.chunk.is_async
        {
            return false;
        }
        if below > 0 {
            // The value of a `switch` remains when a case returns. Objects
            // may be iterators, which have to be closed.
            if frame.is_constructor
                || self.stack[base..base + below].iter().any(|value| {
                    matches!(value, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_))
                })
            {
                return false;
            }
            self.stack.swap(base, base + below);
            self.stack.truncate(base + 1);
        }
        if frame.is_constructor {
            if let JsValue::Object(made) = &frame.this_val {
                frame.chunk.made.set(made.borrow().properties.len().min(64) as u8);
            }
            match self.stack[frame.stack_base] {
                JsValue::Undefined => {
                    self.stack[frame.stack_base] = core::mem::replace(&mut frame.this_val, JsValue::Undefined);
                }
                JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => {}
                _ => return false,
            }
        }
        pop_frame!(self.frames, chunk, locals, [
            ip, stack_base, upvalue_cells, with_scopes, captured_with_scope_len, this_val, global_this,
            is_constructor, bind_super_receiver, all_args, self_ref, new_target, after,
        ]);
        // Its machine code may be what called this.
        self.left_code = Some(chunk);
        let mut locals = locals;
        if self.spare_locals.len() < Self::SPARE_LOCALS && (1..=128).contains(&locals.capacity()) {
            Self::clear_locals(&mut locals);
            self.spare_locals.push(locals);
        }
        true
    }

    /// Execute within the current frame. Returns true after entering or
    /// leaving a function.
    fn run_frame(&mut self) -> bool {
        #[cfg(target_arch = "x86_64")]
        let vm: *mut Self = self;
        let depth = self.frames.len();
        let Some(frame) = self.frames.last_mut() else { return false };
        let stack = &mut self.stack;
        let protos = Protos {
            array: &self.array_proto,
            object: &self.object_proto,
            string: &self.string_proto,
            function: &self.function_proto,
            array_shapes: self.initial_array_shapes,
        };
        let chunk = &*frame.chunk;
        let code = chunk.code.as_slice();
        let base = frame.stack_base;
        if stack.len() < base {
            return false;
        }
        let locals = frame.locals.as_mut_slice();
        let cells = frame.upvalue_cells.as_slice();
        let mut pc = frame.ip;
        let mut left = (self.next_check.saturating_sub(self.steps + 1)).min(STEP_CHECK_INTERVAL) as usize;
        let budget = left;

        macro_rules! name {
            ($index:expr) => {
                match chunk.constants.get($index as usize) {
                    Some(Constant::String(name)) => name,
                    _ => break,
                }
            };
        }
        // Continue after an instruction and the given number of merged ones.
        macro_rules! next {
            ($count:expr) => {{
                pc += $count;
                left = left.saturating_sub($count);
                continue;
            }};
        }
        // Push a value, or directly the property read by the next instruction.
        macro_rules! push_or_read {
            ($value:expr) => {{
                let value: &JsValue = $value;
                match value {
                    JsValue::Empty => break,
                    JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => {
                        if let Some(Op::GetPropNamed(key)) = code.get(pc + 1) {
                            let Some(found) = member(&protos, value, name!(*key)) else {
                                value.push_copy(stack);
                                next!(1);
                            };
                            found.push_to(stack);
                            next!(2);
                        }
                    }
                    _ => {}
                }
                value.push_copy(stack);
                next!(1);
            }};
        }
        // Take the operand if the next instruction would only discard it.
        macro_rules! assigned {
            () => {
                if matches!(code.get(pc + 1), Some(Op::Pop)) {
                    (stack.pop().unwrap(), 2)
                } else {
                    (stack.last().unwrap().clone(), 1)
                }
            };
        }
        macro_rules! numbers {
            (|$a:ident, $b:ident| $result:expr) => {{
                let [.., JsValue::Number(a), JsValue::Number(b)] = stack.as_slice() else { break };
                let ($a, $b) = (*a, *b);
                let result: f64 = $result;
                discard(stack);
                if let Some(JsValue::Number(slot)) = stack.last_mut() {
                    *slot = result;
                }
                next!(1);
            }};
        }
        // Finish a comparison, together with a jump that consumes it.
        macro_rules! decide {
            ($result:expr) => {{
                let result: bool = $result;
                discard(stack);
                match code.get(pc + 1) {
                    Some(&Op::JumpIfFalse(offset)) => {
                        discard(stack);
                        pc = if result { pc + 2 } else { (pc as i64 + 2 + offset as i64) as usize };
                        left = left.saturating_sub(2);
                        continue;
                    }
                    Some(&Op::JumpIfTrue(offset)) => {
                        discard(stack);
                        pc = if result { (pc as i64 + 2 + offset as i64) as usize } else { pc + 2 };
                        left = left.saturating_sub(2);
                        continue;
                    }
                    _ => {}
                }
                *stack.last_mut().unwrap() = JsValue::Bool(result);
                next!(1);
            }};
        }

        #[cfg(target_arch = "x86_64")]
        let machine_code = {
            if chunk.native.warm_up(self.native_after) {
                crate::native::prepare(chunk, &mut self.native_code, self.native_after);
            }
            chunk.native.ready().filter(|_| frame.with_scopes.is_empty())
        };

        // Merged instructions count up to three steps.
        while left > 3 {
            #[cfg(target_arch = "x86_64")]
            if let Some(native) = machine_code {
                if let Some(entry) = native.entry(pc) {
                    stack.reserve(native.depth + crate::native::SPACE);
                    // SAFETY: The context describes this frame. The stack
                    // has room for one pass above the limit.
                    unsafe {
                        let start = stack.as_mut_ptr();
                        let mut context = crate::native::Context {
                            sp: start.add(stack.len()),
                            locals: locals.as_mut_ptr(),
                            left: left as u64,
                            cells: cells.as_ptr(),
                            base: start.add(base),
                            limit: start.add(stack.capacity() - native.depth),
                            this: if frame.global_this { core::ptr::null() } else { &frame.this_val },
                            protos: &protos,
                            globals: &self.globals,
                            window: crate::native::address(&self.window),
                            old: [0; 2],
                            type_names: &self.type_names,
                            realm: &mut self.realm_allocations,
                            vm,
                            switched: crate::native::Switched::No,
                            caller: crate::native::NO_CALLER,
                        };
                        pc = native.run(entry, &mut context);
                        // A block may finish although the steps ran out.
                        let rest = context.left as u32 as i32;
                        self.steps += u64::from(rest.min(0).unsigned_abs());
                        left = rest.max(0) as usize;
                        if context.switched != crate::native::Switched::No {
                            // Nothing from before is certain to exist.
                            let vm = &mut *vm;
                            vm.stack.set_len(context.sp.offset_from(vm.stack.as_ptr()) as usize);
                            vm.steps += (budget - left) as u64;
                            if context.switched == crate::native::Switched::Yes {
                                vm.frames.last_mut().unwrap().ip = pc;
                                if let Some(getter) = vm.getter.take() {
                                    return vm.start_getter(getter);
                                }
                            }
                            return !vm.stopped();
                        }
                        stack.set_len(context.sp.offset_from(start) as usize);
                    }
                    if let Some(getter) = self.getter.take() {
                        frame.ip = pc;
                        self.steps += (budget - left) as u64;
                        return self.start_getter(getter);
                    }
                    #[cfg(feature = "exit-profile")]
                    crate::native::count_exit(code.get(pc), || {
                        let kind = |value: Option<&JsValue>| value.map_or("-", |value| match value {
                            JsValue::Empty => "empty", JsValue::Undefined => "undefined", JsValue::Null => "null",
                            JsValue::Bool(_) => "bool", JsValue::Number(_) => "number", JsValue::String(_) => "text",
                            JsValue::Object(_) => "object", JsValue::Array(_) => "array",
                            JsValue::Function(_) => "function", JsValue::BigInt(_) => "bigint",
                        });
                        let held = match code.get(pc) {
                            Some(Op::LoadLocal(slot) | Op::LoadUpdateLocal { slot, .. }) => {
                                let shared = matches!(locals.get(*slot as usize), Some(LocalSlot::Cell(_)));
                                return format!("{shared} {}", kind(locals.get(*slot as usize).map(|slot| slot.get()).as_ref()));
                            }
                            Some(Op::LoadUpvalue(slot)) => {
                                return kind(cells.get(*slot as usize).map(|cell| cell.borrow().clone()).as_ref()).into();
                            }
                            _ => &stack[base..],
                        };
                        let at = |from_end: usize| kind(held.len().checked_sub(from_end).and_then(|at| held.get(at)));
                        format!("{} {} {}", at(3), at(2), at(1))
                    });
                    // One step of the interpreter before the next attempt.
                    if left <= 3 {
                        break;
                    }
                }
            }
            let Some(op) = code.get(pc) else { break };
            match *op {
                Op::LoadLocal(slot) => match locals.get(slot as usize) {
                    Some(LocalSlot::Direct(value)) => push_or_read!(value),
                    Some(LocalSlot::Cell(cell)) => {
                        let value = cell.borrow();
                        push_or_read!(&value)
                    }
                    None => break,
                },
                Op::LoadUpvalue(slot) => {
                    let Some(cell) = cells.get(slot as usize) else { break };
                    let value = cell.borrow();
                    push_or_read!(&value)
                }
                Op::LoadThis if !frame.global_this => push_or_read!(&frame.this_val),
                Op::LoadConst(index) => {
                    let value = match chunk.constants.get(index as usize) {
                        Some(Constant::Number(n)) => JsValue::Number(*n),
                        Some(Constant::String(text)) => JsValue::String(text.clone()),
                        _ => break,
                    };
                    value.push_to(stack);
                    next!(1);
                }
                Op::LoadUndefined => {
                    JsValue::Undefined.push_to(stack);
                    next!(1);
                }
                Op::LoadNull => {
                    JsValue::Null.push_to(stack);
                    next!(1);
                }
                Op::LoadTrue => {
                    JsValue::Bool(true).push_to(stack);
                    next!(1);
                }
                Op::LoadFalse => {
                    JsValue::Bool(false).push_to(stack);
                    next!(1);
                }
                Op::LoadGlobal(index) => {
                    if !frame.with_scopes.is_empty() {
                        break;
                    }
                    let Some(value) = Vm::window_data(&self.globals, name!(index)) else { break };
                    value.push_to(stack);
                    next!(1);
                }
                Op::InitLocal(slot) => {
                    if stack.len() <= base {
                        break;
                    }
                    let Some(local) = locals.get_mut(slot as usize) else { break };
                    let (value, count) = assigned!();
                    local.set(value);
                    next!(count);
                }
                Op::StoreLocal(slot) => {
                    if stack.len() <= base || chunk.local_mutable.get(slot as usize) == Some(&false) {
                        break;
                    }
                    let Some(local) = locals.get_mut(slot as usize) else { break };
                    if local.is_empty() {
                        break;
                    }
                    let (value, count) = assigned!();
                    local.set(value);
                    next!(count);
                }
                Op::StoreUpvalue(slot) => {
                    if stack.len() <= base || chunk.upvalue_mutable.get(slot as usize) == Some(&false) {
                        break;
                    }
                    let Some(cell) = cells.get(slot as usize) else { break };
                    if matches!(*cell.borrow(), JsValue::Empty) {
                        break;
                    }
                    let (value, count) = assigned!();
                    *cell.borrow_mut() = value;
                    next!(count);
                }
                Op::LoadUpdateLocal { slot, increment, postfix } => {
                    if chunk.local_mutable.get(slot as usize) == Some(&false) {
                        break;
                    }
                    let Some(LocalSlot::Direct(JsValue::Number(n))) = locals.get_mut(slot as usize) else {
                        break;
                    };
                    let old = *n;
                    *n = if increment { old + 1.0 } else { old - 1.0 };
                    let tail = 3 + usize::from(postfix);
                    if matches!(code.get(pc + tail), Some(Op::Pop)) {
                        next!(tail + 1);
                    }
                    let value = if postfix { old } else { *n };
                    JsValue::Number(value).push_to(stack);
                    next!(tail);
                }
                Op::Pop => {
                    if stack.len() > base {
                        discard(stack);
                    }
                    next!(1);
                }
                Op::Dup => {
                    if stack.len() <= base {
                        break;
                    }
                    let top = stack.last().unwrap();
                    match code.get(pc + 1) {
                        // `a && b` and `a || b` keep the operand only if they jump.
                        Some(&(Op::JumpIfFalse(offset) | Op::JumpIfTrue(offset))) => {
                            let when = matches!(code[pc + 1], Op::JumpIfTrue(_));
                            if top.to_boolean() == when {
                                pc = (pc as i64 + 2 + offset as i64) as usize;
                                left -= 2;
                                continue;
                            }
                            next!(2);
                        }
                        Some(&Op::GetPropNamed(key)) => {
                            if let Some(value) = member(&protos, top, name!(key)) {
                                value.push_to(stack);
                                next!(2);
                            }
                        }
                        _ => {}
                    }
                    let top = top.clone();
                    top.push_to(stack);
                    next!(1);
                }
                Op::DupPair => {
                    let len = stack.len();
                    if len < base + 2 {
                        break;
                    }
                    stack.extend_from_within(len - 2..);
                    next!(1);
                }
                Op::Jump(offset) => {
                    pc = (pc as i64 + 1 + offset as i64) as usize;
                    left -= 1;
                    #[cfg(target_arch = "x86_64")]
                    if offset < 0 && machine_code.is_none() && chunk.native.warm_up(self.native_after) {
                        crate::native::prepare(chunk, &mut self.native_code, self.native_after);
                        if chunk.native.ready().is_some() {
                            // Start over at the loop, now with machine code.
                            frame.ip = pc;
                            self.steps += (budget - left) as u64;
                            return true;
                        }
                    }
                }
                Op::JumpIfTrue(offset) => {
                    if stack.len() <= base {
                        break;
                    }
                    let holds = stack.last().unwrap().to_boolean();
                    discard(stack);
                    left -= 1;
                    pc = (pc as i64 + 1 + if holds { offset as i64 } else { 0 }) as usize;
                }
                Op::JumpIfFalse(offset) => {
                    if stack.len() <= base {
                        break;
                    }
                    let holds = stack.last().unwrap().to_boolean();
                    discard(stack);
                    left -= 1;
                    pc = (pc as i64 + 1 + if holds { 0 } else { offset as i64 }) as usize;
                }
                Op::JumpIfNullish(offset) => {
                    let Some(value) = stack.last() else { break };
                    left -= 1;
                    pc = (pc as i64 + 1 + if value.is_nullish() { offset as i64 } else { 0 }) as usize;
                }
                Op::Add => {
                    if let [.., a, b] = &stack[base..] {
                        if operands::can_join(a, b) {
                            #[cfg(target_arch = "x86_64")]
                            chunk.native.note_text(pc);
                            let b = stack.pop().unwrap();
                            let a = stack.pop().unwrap();
                            operands::join(a, b).push_to(stack);
                            next!(1);
                        }
                    }
                    numbers!(|a, b| a + b)
                }
                Op::Sub => numbers!(|a, b| a - b),
                Op::Mul => numbers!(|a, b| a * b),
                Op::Div => numbers!(|a, b| a / b),
                Op::BitAnd => numbers!(|a, b| {
                    let (x, y) = (a as i32, b as i32);
                    if x as f64 != a || y as f64 != b {
                        break;
                    }
                    (x & y) as f64
                }),
                Op::BitOr => numbers!(|a, b| {
                    let (x, y) = (a as i32, b as i32);
                    if x as f64 != a || y as f64 != b {
                        break;
                    }
                    (x | y) as f64
                }),
                Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                    let [.., JsValue::Number(a), JsValue::Number(b)] = stack.as_slice() else { break };
                    decide!(match op {
                        Op::Lt => a < b,
                        Op::Le => a <= b,
                        Op::Gt => a > b,
                        _ => a >= b,
                    })
                }
                Op::StrictEq | Op::StrictNe => {
                    let [.., a, b] = &stack[base..] else { break };
                    decide!(a.strict_eq(b) == matches!(op, Op::StrictEq))
                }
                Op::Eq | Op::Ne => {
                    let [.., a, b] = &stack[base..] else { break };
                    let Some(equal) = plain_equality(a, b) else { break };
                    decide!(equal == matches!(op, Op::Eq))
                }
                Op::Not => {
                    let Some(value) = stack.last_mut() else { break };
                    *value = JsValue::Bool(!value.to_boolean());
                    next!(1);
                }
                Op::Update { increment, postfix } => {
                    let Some(&JsValue::Number(old)) = stack.last() else { break };
                    let new = JsValue::Number(if increment { old + 1.0 } else { old - 1.0 });
                    let below = usize::from(postfix.unwrap_or(0));
                    if stack.len() <= base + below {
                        break;
                    }
                    if postfix.is_some() {
                        stack.insert(stack.len() - 1 - below, JsValue::Number(old));
                    }
                    if let Some(top) = stack.last_mut() {
                        *top = new;
                    }
                    next!(1);
                }
                Op::Pos => {
                    let Some(value) = stack.last_mut() else { break };
                    if let JsValue::String(_) = value {
                        let Some(number) = operands::plain_number(value) else { break };
                        #[cfg(target_arch = "x86_64")]
                        chunk.native.note_text(pc);
                        *value = JsValue::Number(number);
                    }
                    let JsValue::Number(_) = value else { break };
                    next!(1);
                }
                Op::IterNext => {
                    let Some((value, more)) = stack.last().and_then(iterators::next_plain) else { break };
                    value.push_to(stack);
                    JsValue::Bool(more).push_to(stack);
                    next!(1);
                }
                Op::RequireObjectCoercible => {
                    let (None | Some(JsValue::Null | JsValue::Undefined)) = stack.last() else { next!(1) };
                    break;
                }
                Op::TryCatch(catch, _) => {
                    self.try_handlers.push(TryHandler {
                        catch_ip: (pc as i64 + 1 + i64::from(catch)) as usize,
                        stack_depth: stack.len(),
                        frame_depth: depth,
                    });
                    next!(1);
                }
                Op::TryEnd => {
                    self.try_handlers.pop();
                    next!(1);
                }
                Op::ForInNext => {
                    let Some(key) = stack.last().map(next_key) else { break };
                    let more = JsValue::Bool(key.is_some());
                    key.unwrap_or(JsValue::Undefined).push_to(stack);
                    more.push_to(stack);
                    next!(1);
                }
                Op::GetPropNamed(key) => {
                    let Some(receiver) = stack.last_mut() else { break };
                    let key = name!(key);
                    if let Some(value) = member(&protos, receiver, key) {
                        *receiver = value;
                        next!(1);
                    }
                    // Run a getter like the call of a method.
                    if key.as_bytes().first() == Some(&b'#') || stack.len() <= base {
                        break;
                    }
                    let Found::Getter(getter) = find(&protos, &stack[stack.len() - 1], key, key.key_hash()) else { break };
                    let callee = stack.len();
                    getter.push_to(stack);
                    frame.ip = pc + 1;
                    self.steps += (budget - left) as u64 + 1;
                    if self.enter_stack_call(callee, true) {
                        return true;
                    }
                    self.stack.pop();
                    self.steps -= 1;
                    self.frames[depth - 1].ip = pc;
                    return false;
                }
                Op::GetProp => {
                    let [.., receiver, key] = &stack[base..] else { break };
                    let Some(value) = computed_member(&protos, receiver, key) else { break };
                    discard(stack);
                    *stack.last_mut().unwrap() = value;
                    next!(1);
                }
                Op::SetPropNamed(key) => {
                    let key = name!(key);
                    if key.as_bytes().first() == Some(&b'#') || key.as_str() == "__proto__" {
                        break;
                    }
                    let [.., JsValue::Object(receiver), value] = &mut stack[base..] else { break };
                    if matches!(code.get(pc + 1), Some(Op::Pop)) {
                        if !fusion::store(receiver, key, value) {
                            break;
                        }
                        discard(stack);
                        discard(stack);
                        next!(2);
                    }
                    if !fusion::store_kept(receiver, key, value) {
                        break;
                    }
                    let value = stack.pop().unwrap();
                    *stack.last_mut().unwrap() = value;
                    next!(1);
                }
                Op::SetProp => {
                    let [.., receiver, key, value] = &stack[base..] else { break };
                    if let (JsValue::Object(object), JsValue::String(name)) = (receiver, key) {
                        if !fusion::store_computed(object, name, &mut value.clone()) {
                            break;
                        }
                        let value = stack.pop().unwrap();
                        discard(stack);
                        *stack.last_mut().unwrap() = value;
                        next!(1);
                    }
                    let Some(index) = Vm::numeric_array_index(key) else { break };
                    if let JsValue::Object(object) = receiver {
                        if !native_typed_array::store_number(&object.borrow(), index, value) {
                            break;
                        }
                        let value = stack.pop().unwrap();
                        discard(stack);
                        *stack.last_mut().unwrap() = value;
                        next!(1);
                    }
                    let JsValue::Array(array) = receiver else { break };
                    {
                        let mut array = array.borrow_mut();
                        if !protos.plain_array(&array) {
                            break;
                        }
                        array.set(index, value.clone());
                    }
                    let value = stack.pop().unwrap();
                    discard(stack);
                    *stack.last_mut().unwrap() = value;
                    next!(1);
                }
                Op::Call(count) | Op::CallMethod(count) => {
                    let method = matches!(op, Op::CallMethod(_));
                    let needed = count as usize + 1 + usize::from(method);
                    if stack.len() < base + needed {
                        break;
                    }
                    let callee = stack.len() - count as usize - 1;
                    frame.ip = pc + 1;
                    self.steps += (budget - left) as u64 + 1;
                    if self.enter_stack_call(callee, method) {
                        return true;
                    }
                    if method && self.call_simple_builtin(callee) {
                        return !self.stopped();
                    }
                    self.steps -= 1;
                    self.frames[depth - 1].ip = pc;
                    return false;
                }
                Op::Return => {
                    frame.ip = pc;
                    self.steps += (budget - left) as u64;
                    if !self.leave_frame() {
                        return false;
                    }
                    self.steps += 1;
                    return true;
                }
                _ => break,
            }
        }
        frame.ip = pc;
        self.steps += (budget - left) as u64;
        false
    }
}
