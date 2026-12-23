//! Asynchronous generators, `for await` and iterators wrapped for them.
//! https://tc39.es/ecma262/#sec-asyncgenerator-objects

use alloc::collections::VecDeque;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::native_generator::{check, get_gen_id, iter_result, run_body, Delegate, GeneratorState, Outcome, Resume};
use super::native_symbol::{WELL_KNOWN_ASYNC_ITERATOR, WELL_KNOWN_TO_STRING_TAG};
use super::{native_fn, native_fn_with_length, native_promise, Vm};
use crate::bytecode::AsyncStep;
use crate::value::*;

/// A call of next(), throw() or return() that waits for its turn.
#[derive(Clone)]
pub struct Request {
    kind: Resume,
    value: JsValue,
    promise: JsValue,
}

pub type Queue = VecDeque<Request>;

fn first(args: &[JsValue]) -> JsValue {
    args.first().cloned().unwrap_or(JsValue::Undefined)
}

fn bound(run: fn(&mut Vm, &[JsValue]) -> JsValue, args: Vec<JsValue>) -> JsValue {
    Vm::make_bound_native_callback("", run, args)
}

/// Runs one of the callbacks in a later job, once `value` is settled.
fn when_settled(vm: &mut Vm, value: JsValue, fulfilled: JsValue, rejected: JsValue) {
    let promise = native_promise::promise_resolve(vm, &[value]);
    let saved = core::mem::replace(&mut vm.current_this, promise);
    native_promise::promise_then(vm, &[fulfilled, rejected]);
    vm.current_this = saved;
}

fn fulfill(vm: &mut Vm, promise: &JsValue, value: JsValue, done: bool) {
    let result = iter_result(vm, value, done);
    native_promise::settle_host_promise(vm, promise, Ok(result));
}

fn reject(vm: &mut Vm, promise: &JsValue, reason: JsValue) {
    native_promise::settle_host_promise(vm, promise, Err(reason));
}

/// Settles `promise` with an iterator result once `value` is known.
fn fulfill_later(vm: &mut Vm, promise: JsValue, value: JsValue, done: bool) {
    let fulfilled = bound(
        |vm, args| {
            fulfill(vm, &args[0], args.get(2).cloned().unwrap_or(JsValue::Undefined), args[1].to_boolean());
            JsValue::Undefined
        },
        alloc::vec![promise.clone(), JsValue::Bool(done)],
    );
    let rejected = bound(
        |vm, args| {
            reject(vm, &args[0], args.get(1).cloned().unwrap_or(JsValue::Undefined));
            JsValue::Undefined
        },
        alloc::vec![promise],
    );
    when_settled(vm, value, fulfilled, rejected);
}

/// The answer of a generator that has finished.
fn answer_completed(vm: &mut Vm, request: Request) {
    match request.kind {
        Resume::Next => fulfill(vm, &request.promise, JsValue::Undefined, true),
        Resume::Throw => reject(vm, &request.promise, request.value),
        Resume::Return => fulfill_later(vm, request.promise, request.value, true),
    }
}

fn enqueue(vm: &mut Vm, args: &[JsValue], kind: Resume) -> JsValue {
    let promise = native_promise::make_pending_promise(vm);
    let request = Request { kind, value: first(args), promise: promise.clone() };
    let Some(id) = get_gen_id(&vm.current_this) else {
        let error = vm.make_type_error("Incompatible async generator receiver");
        reject(vm, &promise, error);
        return promise;
    };
    match vm.generators.get_mut(&id) {
        None => answer_completed(vm, request),
        Some(frame) => {
            frame.requests.push_back(request);
            if frame.state != GeneratorState::Executing {
                serve(vm, id);
            }
        }
    }
    promise
}

/// Works on the oldest request.
fn serve(vm: &mut Vm, id: u64) {
    let Some(frame) = vm.generators.get_mut(&id) else { return };
    let Some(request) = frame.requests.front().cloned() else { return };
    if !frame.started && request.kind != Resume::Next {
        return finish(vm, id);
    }
    frame.state = GeneratorState::Executing;
    if frame.delegate.is_some() {
        call_delegate(vm, id, request.kind, request.value);
    } else {
        run(vm, id, request.kind, request.value);
    }
}

/// Takes the generator out of service and answers what is still waiting.
fn finish(vm: &mut Vm, id: u64) {
    if let Some(frame) = vm.generators.remove(&id) {
        for request in frame.requests {
            answer_completed(vm, request);
        }
    }
}

fn take_request(vm: &mut Vm, id: u64) -> Option<Request> {
    vm.generators.get_mut(&id)?.requests.pop_front()
}

/// Hands a value to the caller and goes on with the next request.
fn yield_value(vm: &mut Vm, id: u64, value: JsValue) {
    if let Some(frame) = vm.generators.get_mut(&id) {
        frame.state = GeneratorState::Suspended;
    }
    if let Some(request) = take_request(vm, id) {
        fulfill(vm, &request.promise, value, false);
    }
    serve(vm, id);
}

/// Continues the body until it waits, yields or ends.
fn run(vm: &mut Vm, id: u64, kind: Resume, value: JsValue) {
    if !vm.generators.contains_key(&id) {
        return;
    }
    let (value, failed) = match run_body(vm, id, kind, value) {
        Outcome::Awaiting(value) => {
            let id = JsValue::Number(id as f64);
            let fulfilled = bound(
                |vm, args| {
                    run(vm, args[0].to_number() as u64, Resume::Next, args.get(1).cloned().unwrap_or(JsValue::Undefined));
                    JsValue::Undefined
                },
                alloc::vec![id.clone()],
            );
            let rejected = bound(
                |vm, args| {
                    run(vm, args[0].to_number() as u64, Resume::Throw, args.get(1).cloned().unwrap_or(JsValue::Undefined));
                    JsValue::Undefined
                },
                alloc::vec![id],
            );
            return when_settled(vm, value, fulfilled, rejected);
        }
        Outcome::Yielded(value) => return yield_value(vm, id, value),
        Outcome::Delegating(iterable) => {
            let iterator = vm.async_iterator(&iterable);
            let delegate = check(vm).and_then(|_| Delegate::over(vm, iterator));
            return match delegate {
                Ok(delegate) => {
                    if let Some(frame) = vm.generators.get_mut(&id) {
                        frame.delegate = Some(delegate);
                    }
                    call_delegate(vm, id, Resume::Next, JsValue::Undefined)
                }
                Err(error) => run(vm, id, Resume::Throw, error),
            };
        }
        Outcome::Returned(value) => (value, false),
        Outcome::Threw(error) => (error, true),
    };
    if let Some(request) = take_request(vm, id) {
        if failed {
            reject(vm, &request.promise, value);
        } else {
            fulfill(vm, &request.promise, value, true);
        }
    }
    finish(vm, id);
}

/// Leaves `yield*` and continues the body.
fn leave_delegate(vm: &mut Vm, id: u64, kind: Resume, value: JsValue) {
    if let Some(frame) = vm.generators.get_mut(&id) {
        frame.delegate = None;
    }
    run(vm, id, kind, value);
}

/// Passes a request on to the iterator of `yield*`.
fn call_delegate(vm: &mut Vm, id: u64, kind: Resume, value: JsValue) {
    let Some(delegate) = vm.generators.get(&id).and_then(|frame| frame.delegate.clone()) else { return };
    let result = match delegate.method(vm, kind) {
        Ok(Some(method)) => {
            let result = vm.call_value(&method, &[value], delegate.iterator.clone());
            check(vm).map(|_| result)
        }
        Ok(None) => return leave_delegate(vm, id, Resume::Return, value),
        Err(error) => Err(error),
    };
    let result = match result {
        Ok(result) => result,
        Err(error) => return leave_delegate(vm, id, Resume::Throw, error),
    };
    let id = JsValue::Number(id as f64);
    let fulfilled = bound(
        |vm, args| {
            let id = args[0].to_number() as u64;
            match read_result(vm, args.get(2).unwrap_or(&JsValue::Undefined)) {
                Ok((value, false)) => yield_value(vm, id, value),
                Ok((value, true)) if args[1].to_boolean() => leave_delegate(vm, id, Resume::Return, value),
                Ok((value, true)) => leave_delegate(vm, id, Resume::Next, value),
                Err(error) => leave_delegate(vm, id, Resume::Throw, error),
            }
            JsValue::Undefined
        },
        alloc::vec![id.clone(), JsValue::Bool(kind == Resume::Return)],
    );
    let rejected = bound(
        |vm, args| {
            let error = args.get(1).cloned().unwrap_or(JsValue::Undefined);
            leave_delegate(vm, args[0].to_number() as u64, Resume::Throw, error);
            JsValue::Undefined
        },
        alloc::vec![id],
    );
    when_settled(vm, result, fulfilled, rejected);
}

/// `value` and `done` of an iterator result.
fn read_result(vm: &mut Vm, result: &JsValue) -> Result<(JsValue, bool), JsValue> {
    if !matches!(result, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
        return Err(vm.make_type_error("Iterator result must be an object"));
    }
    let done = vm.get_property_invoking_getter(result, "done").to_boolean();
    check(vm)?;
    let value = vm.get_property_invoking_getter(result, "value");
    check(vm)?;
    Ok((value, done))
}

/// next(), throw() and return() of a synchronous iterator used in place of
/// an asynchronous one. The first arguments are the iterator and the kind.
fn call_wrapped(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let promise = native_promise::make_pending_promise(vm);
    let kind = [Resume::Next, Resume::Throw, Resume::Return][args[1].to_number() as usize];
    let value = args.get(2).cloned().unwrap_or(JsValue::Undefined);
    let result = Delegate::over(vm, args[0].clone())
        .and_then(|delegate| Ok((delegate.method(vm, kind)?, delegate)))
        .and_then(|(method, delegate)| {
            let Some(method) = method else { return Ok((value.clone(), true)) };
            let result = vm.call_value(&method, &[value.clone()], delegate.iterator);
            check(vm)?;
            read_result(vm, &result)
        });
    match result {
        Ok((value, done)) => fulfill_later(vm, promise.clone(), value, done),
        Err(error) => reject(vm, &promise, error),
    }
    promise
}

impl Vm {
    /// GetIterator(value, async). Failures are left pending.
    pub(super) fn async_iterator(&mut self, value: &JsValue) -> JsValue {
        let method = self.get_property_invoking_getter(value, WELL_KNOWN_ASYNC_ITERATOR);
        if let Err(error) = check(self) {
            self.pending_exception = Some(error);
            return JsValue::Undefined;
        }
        if !method.is_nullish() {
            if !method.is_function() {
                self.pending_exception = Some(self.make_type_error("Symbol.asyncIterator is not a function"));
                return JsValue::Undefined;
            }
            let iterator = self.call_value(&method, &[], value.clone());
            if let Err(error) = check(self) {
                self.pending_exception = Some(error);
            } else if !matches!(iterator, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
                self.pending_exception = Some(self.make_type_error("Symbol.asyncIterator returned a non-object value"));
            }
            return iterator;
        }
        let iterator = self.create_iterator(value);
        if self.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        let mut wrapper = JsObject::new();
        wrapper.prototype = Some(self.object_proto.clone());
        for (kind, name) in ["next", "throw", "return"].into_iter().enumerate() {
            wrapper.set_hidden(name.into(), bound(call_wrapped, alloc::vec![iterator.clone(), JsValue::Number(kind as f64)]));
        }
        JsValue::Object(Rc::new(RefCell::new(wrapper)))
    }

    /// The parts of `for await`. The iterator stays on the stack; between
    /// the call and the reading of its result the code awaits.
    pub(super) fn async_iteration(&mut self, step: AsyncStep) {
        match step {
            AsyncStep::Start => {
                let value = self.stack.pop().unwrap_or(JsValue::Undefined);
                let iterator = self.async_iterator(&value);
                if self.pending_exception.is_none() {
                    self.stack.push(iterator);
                }
            }
            AsyncStep::Call | AsyncStep::Close => {
                let iterator = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                let closing = step == AsyncStep::Close;
                let method = self.get_property_invoking_getter(&iterator, if closing { "return" } else { "next" });
                let result = check(self).and_then(|_| {
                    if closing && method.is_nullish() {
                        return Ok(JsValue::Undefined);
                    }
                    if !method.is_function() {
                        return Err(self.make_type_error("Iterator method is not callable"));
                    }
                    let result = self.call_value(&method, &[], iterator);
                    check(self).map(|_| result)
                });
                match result {
                    Ok(result) => self.stack.push(result),
                    Err(error) => self.pending_exception = Some(error),
                }
            }
            AsyncStep::Read => {
                let result = self.stack.pop().unwrap_or(JsValue::Undefined);
                match read_result(self, &result) {
                    Ok((value, done)) => {
                        self.stack.push(value);
                        self.stack.push(JsValue::Bool(!done));
                    }
                    Err(error) => self.pending_exception = Some(error),
                }
            }
        }
    }

    pub(super) fn init_async_generators(&mut self) {
        let tag = |object: &mut JsObject, name: &str| {
            object.properties.insert(WELL_KNOWN_TO_STRING_TAG.into(), Property {
                writable: false, configurable: true, ..Property::hidden(JsValue::String(name.into()))
            });
        };
        let mut iterator = JsObject::new();
        iterator.prototype = Some(self.object_proto.clone());
        iterator.set_hidden(
            String::from(WELL_KNOWN_ASYNC_ITERATOR),
            native_fn("[Symbol.asyncIterator]", |vm, _| vm.current_this.clone()),
        );
        let mut proto = self.async_generator_proto.borrow_mut();
        proto.prototype = Some(Rc::new(RefCell::new(iterator)));
        proto.set_hidden("next".into(), native_fn_with_length("next", |vm, args| enqueue(vm, args, Resume::Next), 1));
        proto.set_hidden("return".into(), native_fn_with_length("return", |vm, args| enqueue(vm, args, Resume::Return), 1));
        proto.set_hidden("throw".into(), native_fn_with_length("throw", |vm, args| enqueue(vm, args, Resume::Throw), 1));
        tag(&mut proto, "AsyncGenerator");
    }
}
