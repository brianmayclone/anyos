// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Generator object and protocol implementation.
//!
//! A generator function (`function*`) returns a GeneratorObject.
//! The GeneratorObject stores a suspended call frame (chunk, ip, locals, stack).
//! Calling `.next(value)` resumes execution from where `yield` suspended it.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::{LocalSlot, TryHandler, Vm};
use crate::bytecode::Chunk;
use crate::value::*;

/// Internal tag for generator objects.
pub const GENERATOR_TAG: &str = "__generator__";

/// Generator state.
#[derive(Debug, Clone, PartialEq)]
pub enum GeneratorState {
    /// Created but `.next()` not yet called.
    Suspended,
    /// Currently executing (re-entrancy guard).
    Executing,
    /// Finished (returned or threw).
    Completed,
}

/// Suspended generator frame state.
#[derive(Clone)]
pub struct GeneratorFrame {
    pub chunk: Rc<Chunk>,
    pub ip: usize,
    pub locals: Vec<LocalSlot>,
    pub upvalue_cells: Captures,
    pub this_val: JsValue,
    pub stack_snapshot: Vec<JsValue>,
    pub state: GeneratorState,
    pub handlers: Vec<TryHandler>,
    pub(super) delegate: Option<Delegate>,
    pub(super) started: bool,
    /// Calls an asynchronous generator has not answered yet.
    pub(super) requests: super::async_generator::Queue,
}

/// Key used to store GeneratorFrame index in hidden property.
const GEN_FRAME_KEY: &str = "__gen_id__";

// IDs are never recycled while the VM lives. Completed generator objects
// can therefore be queried again without resuming an unrelated generator.
/// Create a generator object from a generator function call.
pub fn create_generator_object(
    vm: &mut Vm,
    callee: &JsValue,
    chunk: Rc<Chunk>,
    start_ip: usize,
    locals: Vec<LocalSlot>,
    upvalue_cells: Captures,
    this_val: JsValue,
    stack_snapshot: Vec<JsValue>,
) -> JsValue {
    let frame = GeneratorFrame {
        chunk,
        ip: start_ip,
        locals,
        upvalue_cells,
        this_val,
        stack_snapshot,
        state: GeneratorState::Suspended,
        handlers: Vec::new(),
        delegate: None,
        started: false,
        requests: Default::default(),
    };
    let prototype = match vm.get_property_with_proto(callee, "prototype") {
        JsValue::Object(prototype) => prototype,
        _ if frame.chunk.is_async => vm.async_generator_proto.clone(),
        _ => vm.generator_proto.clone(),
    };
    let id = vm.next_generator_id;
    vm.next_generator_id += 1;
    vm.generators.insert(id, frame);

    let mut obj = JsObject::with_tag(GENERATOR_TAG);
    obj.prototype = Some(prototype);
    obj.set_hidden(String::from(GEN_FRAME_KEY), JsValue::Number(id as f64));

    JsValue::Object(Rc::new(RefCell::new(obj)))
}

pub(super) fn get_gen_id(this: &JsValue) -> Option<u64> {
    if let JsValue::Object(obj) = this {
        let o = obj.borrow();
        if o.internal_tag.as_deref() != Some(GENERATOR_TAG) {
            return None;
        }
        if let JsValue::Number(n) = o.get(GEN_FRAME_KEY) {
            return Some(n as u64);
        }
    }
    None
}

/// Build `{ value, done }` iterator result.
pub(super) fn iter_result(vm: &Vm, value: JsValue, done: bool) -> JsValue {
    let mut obj = JsObject::new();
    obj.prototype = Some(vm.object_proto.clone());
    obj.set(String::from("value"), value);
    obj.set(String::from("done"), JsValue::Bool(done));
    JsValue::Object(Rc::new(RefCell::new(obj)))
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Resume {
    Next,
    Throw,
    Return,
}

/// The iterator record for yield*. Cache next, but look up throw and return
/// at the time the corresponding abrupt completion is received.
#[derive(Clone)]
pub struct Delegate {
    pub(super) iterator: JsValue,
    next: JsValue,
}

pub enum Step {
    Yield(JsValue),
    Done(JsValue),
}

pub(super) fn check(vm: &mut Vm) -> Result<(), JsValue> {
    match vm
        .pending_exception
        .take()
        .or_else(|| vm.last_exception.take())
    {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

impl Delegate {
    pub fn start(vm: &mut Vm, iterable: JsValue) -> Result<(Self, Step), JsValue> {
        let iterator = vm.create_iterator(&iterable);
        check(vm)?;
        let delegate = Self::over(vm, iterator)?;
        let step = delegate.step(vm, Resume::Next, JsValue::Undefined)?;
        Ok((delegate, step))
    }

    pub(super) fn over(vm: &mut Vm, iterator: JsValue) -> Result<Self, JsValue> {
        let next = vm.get_property_invoking_getter(&iterator, "next");
        check(vm)?;
        Ok(Self { iterator, next })
    }

    fn call(&self, vm: &mut Vm, method: JsValue, args: &[JsValue]) -> Result<JsValue, JsValue> {
        if !method.is_function() {
            return Err(vm.make_type_error("Iterator method is not callable"));
        }
        let result = vm.call_value(&method, args, self.iterator.clone());
        check(vm)?;
        if !matches!(
            result,
            JsValue::Object(_) | JsValue::Function(_) | JsValue::Array(_)
        ) {
            return Err(vm.make_type_error("Iterator result must be an object"));
        }
        Ok(result)
    }

    /// The method for a request; `None` when a return() ends here.
    pub(super) fn method(&self, vm: &mut Vm, kind: Resume) -> Result<Option<JsValue>, JsValue> {
        let method = match kind {
            Resume::Next => self.next.clone(),
            Resume::Return => {
                let method = vm.get_property_invoking_getter(&self.iterator, "return");
                check(vm)?;
                if method.is_nullish() {
                    return Ok(None);
                }
                method
            }
            Resume::Throw => {
                let method = vm.get_property_invoking_getter(&self.iterator, "throw");
                check(vm)?;
                if method.is_nullish() {
                    let close = vm.get_property_invoking_getter(&self.iterator, "return");
                    check(vm)?;
                    if !close.is_nullish() {
                        self.call(vm, close, &[])?;
                    }
                    return Err(vm.make_type_error("Delegated iterator has no throw method"));
                }
                method
            }
        };
        if !method.is_function() {
            return Err(vm.make_type_error("Iterator method is not callable"));
        }
        Ok(Some(method))
    }

    fn step(&self, vm: &mut Vm, kind: Resume, value: JsValue) -> Result<Step, JsValue> {
        let Some(method) = self.method(vm, kind)? else { return Ok(Step::Done(value)) };
        let result = self.call(vm, method, &[value])?;
        let done = vm.get_property_invoking_getter(&result, "done");
        check(vm)?;
        if !done.to_boolean() {
            // Preserve identity and avoid observing value before the caller does.
            return Ok(Step::Yield(result));
        }
        let value = vm.get_property_invoking_getter(&result, "value");
        check(vm)?;
        Ok(Step::Done(value))
    }
}

pub fn generator_next(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    resume(vm, args, Resume::Next)
}

pub fn generator_return(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    resume(vm, args, Resume::Return)
}

pub fn generator_throw(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    resume(vm, args, Resume::Throw)
}

fn resume(vm: &mut Vm, args: &[JsValue], mut kind: Resume) -> JsValue {
    let mut value = args.first().cloned().unwrap_or(JsValue::Undefined);
    let Some(id) = get_gen_id(&vm.current_this) else {
        let err = vm.make_type_error("Incompatible generator receiver");
        vm.throw_native(err);
        return JsValue::Undefined;
    };
    let Some(frame) = vm.generators.get_mut(&id) else {
        return match kind {
            Resume::Throw => {
                vm.throw_native(value);
                JsValue::Undefined
            }
            Resume::Return => iter_result(vm, value, true),
            Resume::Next => iter_result(vm, JsValue::Undefined, true),
        };
    };
    if frame.state == GeneratorState::Executing {
        let err = vm.make_type_error("Generator is already executing");
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    frame.state = GeneratorState::Executing;
    let delegate = frame.delegate.take();
    if let Some(delegate) = delegate {
        match delegate.step(vm, kind, value) {
            Ok(Step::Yield(result)) => {
                let frame = vm.generators.get_mut(&id).unwrap();
                frame.state = GeneratorState::Suspended;
                frame.delegate = Some(delegate);
                return result;
            }
            Ok(Step::Done(result)) => {
                value = result;
                if kind == Resume::Throw {
                    kind = Resume::Next;
                }
            }
            Err(error) => {
                value = error;
                kind = Resume::Throw;
            }
        }
    } else if kind == Resume::Return && !frame.started {
        vm.generators.remove(&id);
        return iter_result(vm, value, true);
    }
    match run_body(vm, id, kind, value) {
        // The result object of the inner iterator passes through unchanged.
        Outcome::Delegating(result) => result,
        Outcome::Yielded(value) | Outcome::Awaiting(value) => iter_result(vm, value, false),
        Outcome::Returned(value) => {
            vm.generators.remove(&id);
            iter_result(vm, value, true)
        }
        Outcome::Threw(error) => {
            vm.generators.remove(&id);
            vm.throw_native(error);
            JsValue::Undefined
        }
    }
}

pub(super) enum Outcome {
    Yielded(JsValue),
    Delegating(JsValue),
    Awaiting(JsValue),
    Returned(JsValue),
    Threw(JsValue),
}

/// Continues a suspended body with the given completion.
pub(super) fn run_body(vm: &mut Vm, id: u64, kind: Resume, mut value: JsValue) -> Outcome {
    if kind == Resume::Throw {
        vm.pending_exception = Some(core::mem::replace(&mut value, JsValue::Undefined));
    }
    let frame = vm.generators.get_mut(&id).unwrap();
    if !frame.started {
        value = JsValue::Undefined;
    }
    frame.started = true;
    let chunk = frame.chunk.clone();
    // Behind the yield stands a jump over the code that leaves the function.
    let ip = frame.ip + usize::from(kind == Resume::Return);
    let locals = core::mem::take(&mut frame.locals);
    let upvalue_cells = frame.upvalue_cells.clone();
    let this_val = frame.this_val.clone();
    let stack_snapshot = core::mem::take(&mut frame.stack_snapshot);
    let handlers = core::mem::take(&mut frame.handlers);
    match vm.run_generator_step(chunk, ip, locals, upvalue_cells, this_val, stack_snapshot, value, handlers) {
        GeneratorResult::Suspended { value, pause, ip, locals, stack, handlers } => {
            let frame = vm.generators.get_mut(&id).unwrap();
            frame.ip = ip;
            frame.locals = locals;
            frame.stack_snapshot = stack;
            frame.handlers = handlers;
            if !frame.chunk.is_async {
                frame.state = GeneratorState::Suspended;
            }
            match pause {
                Pause::Yield => Outcome::Yielded(value),
                Pause::Await => Outcome::Awaiting(value),
                Pause::Delegate(delegate) => {
                    frame.delegate = delegate;
                    Outcome::Delegating(value)
                }
            }
        }
        GeneratorResult::Returned(value) => Outcome::Returned(value),
        GeneratorResult::Threw(error) => Outcome::Threw(error),
    }
}

/// Why a body stopped.
pub enum Pause {
    Yield,
    Await,
    /// `yield*`. An asynchronous generator starts the inner iterator itself.
    Delegate(Option<Delegate>),
}

/// Result of running a generator step.
pub enum GeneratorResult {
    Suspended {
        value: JsValue,
        pause: Pause,
        ip: usize,
        locals: Vec<LocalSlot>,
        stack: Vec<JsValue>,
        handlers: Vec<TryHandler>,
    },
    /// Hit a `return` — generator is done.
    Returned(JsValue),
    /// Hit an unhandled exception.
    Threw(JsValue),
}
