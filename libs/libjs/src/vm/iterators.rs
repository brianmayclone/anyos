//! Built-in iterators and the methods of Iterator.prototype.
//! https://tc39.es/ecma262/#sec-iterator-objects
//!
//! An iterator reads its source step by step, so changes made during the
//! iteration count, and `map`, `filter` or `take` accept endless sources.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::native_symbol::{WELL_KNOWN_ITERATOR, WELL_KNOWN_TO_STRING_TAG};
use super::{native_array, native_fn, native_fn_with_length, Vm};
use crate::collection::{Cursor, IterKind, Slot, Source, Step};
use crate::value::*;

/// The built-in iterator classes, each with a prototype of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Array,
    Map,
    Set,
    String,
    RegExpString,
    Helper,
}

const CLASSES: [(Class, &str); 6] = [
    (Class::Array, "Array Iterator"),
    (Class::Map, "Map Iterator"),
    (Class::Set, "Set Iterator"),
    (Class::String, "String Iterator"),
    (Class::RegExpString, "RegExp String Iterator"),
    (Class::Helper, "Iterator Helper"),
];

#[derive(Clone, Debug)]
pub enum Action {
    Map(JsValue),
    Filter(JsValue),
    Take(f64),
    Drop(f64),
    FlatMap(JsValue, Option<JsValue>),
}

/// An iterator over the results of another one.
#[derive(Clone, Debug)]
pub struct Helper {
    inner: JsValue,
    action: Action,
    count: usize,
}

fn cursor_of(value: &JsValue) -> Option<&Rc<RefCell<JsObject>>> {
    match value {
        JsValue::Object(object) if matches!(object.borrow().collection, Some(Slot::Cursor(_))) => Some(object),
        _ => None,
    }
}

/// The next value of a built-in iterator and whether there was one, unless
/// that takes more than looking into a list.
#[inline]
pub(crate) fn next_plain(iterator: &JsValue) -> Option<(JsValue, bool)> {
    let JsValue::Object(object) = iterator else { return None };
    let Some(Slot::Cursor(cursor)) = &mut object.borrow_mut().collection else { return None };
    match cursor.step() {
        Step::Value(value) => Some((value, true)),
        Step::End => Some((JsValue::Undefined, false)),
        Step::Read => None,
    }
}

impl Vm {
    pub(crate) fn iterator_over(&self, class: Class, source: Source, kind: IterKind) -> JsValue {
        let mut iterator = JsObject::with_tag("__iterator__");
        iterator.prototype = Some(self.iterator_classes[class as usize].clone());
        iterator.collection = Some(Slot::Cursor(Box::new(Cursor::new(source, kind))));
        JsValue::Object(Rc::new(RefCell::new(iterator)))
    }

    /// An iterator over values that are known already.
    pub fn make_internal_iterator(&self, items: Vec<JsValue>) -> JsValue {
        self.iterator_over(Class::Array, Source::List(items), IterKind::Values)
    }

    /// Moves an exception of the script just called to where natives leave it.
    fn failed(&mut self) -> bool {
        if let Some(exception) = self.last_exception.take() {
            self.pending_exception = Some(exception);
        }
        self.pending_exception.is_some()
    }

    fn end_iterator(object: &Rc<RefCell<JsObject>>) {
        if let Some(Slot::Cursor(cursor)) = &mut object.borrow_mut().collection {
            cursor.source = Source::Done;
        }
    }

    /// Advances a built-in iterator.
    fn advance(&mut self, object: &Rc<RefCell<JsObject>>) -> (JsValue, bool) {
        let (source, next, kind) = {
            let mut borrowed = object.borrow_mut();
            let Some(Slot::Cursor(cursor)) = &mut borrowed.collection else {
                return (JsValue::Undefined, false);
            };
            match cursor.step() {
                Step::Value(value) => return (value, true),
                Step::End => return (JsValue::Undefined, false),
                Step::Read => {}
            }
            // A helper is out of reach while its callbacks run.
            let source = match &cursor.source {
                Source::Helper(_) => core::mem::replace(&mut cursor.source, Source::Done),
                source => source.clone(),
            };
            (source, cursor.next, cursor.kind)
        };
        match source {
            Source::Indexed(list) => {
                let length = native_array::array_like_length(self, &list).unwrap_or(0);
                if next >= length {
                    Self::end_iterator(object);
                    return (JsValue::Undefined, false);
                }
                if let Some(Slot::Cursor(cursor)) = &mut object.borrow_mut().collection {
                    cursor.next = next + 1;
                }
                let index = JsValue::Number(next as f64);
                if kind == IterKind::Keys {
                    return (index, true);
                }
                let value = self.get_property_invoking_getter(&list, &alloc::format!("{next}"));
                if self.failed() {
                    Self::end_iterator(object);
                    return (JsValue::Undefined, false);
                }
                let value = if kind == IterKind::Entries { JsValue::new_array(alloc::vec![index, value]) } else { value };
                (value, true)
            }
            Source::Helper(mut helper) => {
                let result = self.advance_helper(&mut helper);
                if result.1 {
                    if let Some(Slot::Cursor(cursor)) = &mut object.borrow_mut().collection {
                        cursor.source = Source::Helper(helper);
                    }
                }
                result
            }
            _ => (JsValue::Undefined, false),
        }
    }

    /// Calls back with the next value. An exception closes the iterator.
    fn visit(&mut self, inner: &JsValue, callback: &JsValue, value: &JsValue, count: usize) -> Option<JsValue> {
        let result = self.call_value(callback, &[value.clone(), JsValue::Number(count as f64)], JsValue::Undefined);
        if !self.failed() && !matches!(result, JsValue::Empty) {
            return Some(result);
        }
        self.close_after_exception(inner);
        None
    }

    fn close_after_exception(&mut self, inner: &JsValue) {
        if let Some(exception) = self.pending_exception.take() {
            let exception = self.close_iterator_on_abrupt(inner, exception);
            self.pending_exception = Some(exception);
        }
    }

    /// Closes an iterator that is left early.
    fn close(&mut self, inner: &JsValue) {
        let error = self.close_iterator_on_abrupt(inner, JsValue::Undefined);
        if !error.is_undefined() {
            self.pending_exception = Some(error);
        }
    }

    fn advance_helper(&mut self, helper: &mut Helper) -> (JsValue, bool) {
        const END: (JsValue, bool) = (JsValue::Undefined, false);
        let inner = helper.inner.clone();
        loop {
            if let Action::FlatMap(_, current @ Some(_)) = &mut helper.action {
                let list = current.clone().unwrap_or(JsValue::Undefined);
                let step = self.iter_next_for(&list);
                if step.1 {
                    return step;
                }
                if self.pending_exception.is_some() {
                    self.close_after_exception(&inner);
                    return END;
                }
                *current = None;
            }
            if let Action::Take(rest) = &mut helper.action {
                if *rest <= 0.0 {
                    self.close(&inner);
                    return END;
                }
                *rest -= 1.0;
            }
            let (value, more) = self.iter_next_for(&inner);
            if !more {
                return (value, false);
            }
            let count = helper.count;
            helper.count += 1;
            match &mut helper.action {
                Action::Take(_) => return (value, true),
                Action::Drop(rest) if *rest > 0.0 => *rest -= 1.0,
                Action::Drop(_) => return (value, true),
                Action::Map(callback) => {
                    let callback = callback.clone();
                    return self.visit(&inner, &callback, &value, count).map_or(END, |value| (value, true));
                }
                Action::Filter(callback) => {
                    let callback = callback.clone();
                    match self.visit(&inner, &callback, &value, count) {
                        None => return END,
                        Some(keep) if keep.to_boolean() => return (value, true),
                        _ => {}
                    }
                }
                Action::FlatMap(callback, current) => {
                    let callback = callback.clone();
                    let Some(mapped) = self.visit(&inner, &callback, &value, count) else { return END };
                    if !matches!(mapped, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
                        self.pending_exception = Some(self.make_type_error("Iterator.prototype.flatMap needs iterable objects"));
                        self.close_after_exception(&inner);
                        return END;
                    }
                    *current = Some(self.create_iterator(&mapped));
                    if self.pending_exception.is_some() {
                        self.close_after_exception(&inner);
                        return END;
                    }
                }
            }
        }
    }

    /// ES2023 §7.4.2 IteratorNext for the iterator on top of the stack.
    ///
    /// Returns the value and whether there was one.
    pub fn iter_next_mut(&mut self) -> (JsValue, bool) {
        match self.stack.last().cloned() {
            Some(iterator) => self.iter_next_for(&iterator),
            None => (JsValue::Undefined, false),
        }
    }

    /// Like `iter_next_mut` but takes the iterator explicitly (not from stack).
    pub fn iter_next_for(&mut self, iterator: &JsValue) -> (JsValue, bool) {
        const NONE: (JsValue, bool) = (JsValue::Undefined, false);
        const RESTORED: (JsValue, bool) = (JsValue::Empty, false);
        if let Some(object) = cursor_of(iterator) {
            return self.advance(object);
        }
        if !matches!(iterator, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
            return NONE;
        }
        let next = self.get_property_invoking_getter(iterator, "next");
        if matches!(next, JsValue::Empty) {
            return RESTORED;
        }
        if self.failed() {
            return NONE;
        }
        if !next.is_function() {
            self.pending_exception = Some(self.make_type_error("Iterator protocol violation: missing next method"));
            return NONE;
        }
        let result = self.call_value(&next, &[], iterator.clone());
        if matches!(result, JsValue::Empty) {
            return RESTORED;
        }
        if self.failed() {
            return NONE;
        }
        if !result.is_object() && !result.is_array() && !result.is_function() {
            self.pending_exception = Some(
                self.make_type_error("Iterator protocol violation: next() returned a non-object value"),
            );
            return NONE;
        }
        let done = self.get_property_invoking_getter(&result, "done");
        if matches!(done, JsValue::Empty) {
            return RESTORED;
        }
        if self.failed() || done.to_boolean() {
            return NONE;
        }
        let value = self.get_property_invoking_getter(&result, "value");
        if matches!(value, JsValue::Empty) {
            return RESTORED;
        }
        if self.failed() {
            return NONE;
        }
        (value, true)
    }
}

pub(crate) fn init(vm: &mut Vm) {
    let methods: [(&str, fn(&mut Vm, &[JsValue]) -> JsValue, usize); 11] = [
        ("toArray", to_array, 0),
        ("forEach", for_each, 1),
        ("map", map, 1),
        ("filter", filter, 1),
        ("take", take, 1),
        ("drop", drop_first, 1),
        ("some", some, 1),
        ("every", every, 1),
        ("find", find, 1),
        ("reduce", reduce, 1),
        ("flatMap", flat_map, 1),
    ];
    {
        let mut proto = vm.iterator_proto.borrow_mut();
        proto.prototype = Some(vm.object_proto.clone());
        proto.set_hidden(WELL_KNOWN_ITERATOR.into(), native_fn("[Symbol.iterator]", |vm, _| vm.current_this.clone()));
        for (name, method, length) in methods {
            proto.set_hidden(name.into(), native_fn_with_length(name, method, length));
        }
    }
    for (class, tag) in CLASSES {
        let mut proto = vm.iterator_classes[class as usize].borrow_mut();
        proto.prototype = Some(vm.iterator_proto.clone());
        proto.set_hidden("next".into(), native_fn("next", next));
        if class == Class::Helper {
            proto.set_hidden("return".into(), native_fn("return", helper_return));
        }
        proto.properties.insert(WELL_KNOWN_TO_STRING_TAG.into(), Property::class_name(tag));
    }
}

/// The constructor `Iterator` with `Iterator.from`.
pub(crate) fn install(vm: &mut Vm) {
    let constructor = super::native_ctor_fn("Iterator", |_, _| JsValue::Undefined);
    if let JsValue::Function(function) = &constructor {
        let mut function = function.borrow_mut();
        function.prototype = Some(vm.iterator_proto.clone());
        function.own_props.insert("prototype".into(), JsValue::Object(vm.iterator_proto.clone()));
        function.own_props.insert("from".into(), native_fn_with_length("from", from, 1));
    }
    vm.iterator_proto.borrow_mut().set_hidden("constructor".into(), constructor.clone());
    vm.set_global("Iterator", constructor);
    // An accessor, so that classes with a field of this name still work
    // (ECMA-262, 27.1.4.14).
    let mut tag = Property::accessor(
        Some(native_fn("get [Symbol.toStringTag]", |_, _| JsValue::String(String::from("Iterator").into()))),
        Some(native_fn_with_length("set [Symbol.toStringTag]", set_tag, 1)),
    );
    tag.enumerable = false;
    vm.iterator_proto.borrow_mut().properties.insert(WELL_KNOWN_TO_STRING_TAG.into(), tag);
}

/// SetterThatIgnoresPrototypeProperties: the receiver gets a property of its
/// own, and the prototype stays as it is.
fn set_tag(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let home = matches!(&this, JsValue::Object(object) if Rc::ptr_eq(object, &vm.iterator_proto));
    if home || !matches!(this, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
        let error = vm.make_type_error("Cannot set Symbol.toStringTag of this value");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    this.set_property(WELL_KNOWN_TO_STRING_TAG.into(), args.first().cloned().unwrap_or(JsValue::Undefined));
    JsValue::Undefined
}

fn result(value: JsValue, done: bool) -> JsValue {
    let result = JsValue::new_object();
    result.set_property(String::from("value"), value);
    result.set_property(String::from("done"), JsValue::Bool(done));
    result
}

fn next(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let Some(object) = cursor_of(&this) else {
        let error = vm.make_type_error("next method called on incompatible receiver");
        vm.throw_native(error);
        return JsValue::Undefined;
    };
    let (value, more) = vm.advance(object);
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    result(value, !more)
}

fn helper_return(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    if let Some(object) = cursor_of(&this) {
        let source = match &mut object.borrow_mut().collection {
            Some(Slot::Cursor(cursor)) => core::mem::replace(&mut cursor.source, Source::Done),
            _ => Source::Done,
        };
        if let Source::Helper(helper) = source {
            if let Action::FlatMap(_, Some(current)) = &helper.action {
                vm.close(current);
            }
            vm.close(&helper.inner);
        }
    }
    result(JsValue::Undefined, true)
}

/// The receiver and the callback, which must be callable.
fn receiver(vm: &mut Vm, args: &[JsValue]) -> Option<(JsValue, JsValue)> {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    if callback.is_function() {
        return Some((vm.current_this.clone(), callback));
    }
    let error = vm.make_type_error(&alloc::format!("{} is not a function", callback.to_js_string()));
    vm.throw_native(error);
    None
}

fn helper(vm: &Vm, inner: JsValue, action: Action) -> JsValue {
    let helper = Helper { inner, action, count: 0 };
    vm.iterator_over(Class::Helper, Source::Helper(Box::new(helper)), IterKind::Values)
}

fn with_callback(vm: &mut Vm, args: &[JsValue], action: fn(JsValue) -> Action) -> JsValue {
    receiver(vm, args).map_or(JsValue::Undefined, |(inner, callback)| helper(vm, inner, action(callback)))
}

fn map(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    with_callback(vm, args, Action::Map)
}

fn filter(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    with_callback(vm, args, Action::Filter)
}

fn flat_map(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    with_callback(vm, args, |callback| Action::FlatMap(callback, None))
}

fn with_limit(vm: &mut Vm, args: &[JsValue], action: fn(f64) -> Action) -> JsValue {
    let limit = native_array::to_number_vm(vm, args.first().unwrap_or(&JsValue::Undefined));
    if vm.failed() {
        return JsValue::Undefined;
    }
    if limit.is_nan() || limit <= -1.0 {
        let error = vm.make_range_error("The limit must be a positive number");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let limit = if limit < 9e15 { limit as i64 as f64 } else { f64::INFINITY };
    helper(vm, vm.current_this.clone(), action(limit))
}

fn take(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    with_limit(vm, args, Action::Take)
}

fn drop_first(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    with_limit(vm, args, Action::Drop)
}

fn to_array(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let inner = vm.current_this.clone();
    let mut items = Vec::new();
    while let (value, true) = vm.iter_next_for(&inner) {
        items.push(value);
    }
    JsValue::new_array(items)
}

/// Passes every value to the callback until `decide` returns a result.
fn search(
    vm: &mut Vm,
    args: &[JsValue],
    otherwise: JsValue,
    decide: fn(&JsValue, bool) -> Option<JsValue>,
) -> JsValue {
    let Some((inner, callback)) = receiver(vm, args) else { return JsValue::Undefined };
    let mut count = 0;
    while let (value, true) = vm.iter_next_for(&inner) {
        let Some(answer) = vm.visit(&inner, &callback, &value, count) else { return JsValue::Undefined };
        if let Some(found) = decide(&value, answer.to_boolean()) {
            vm.close(&inner);
            return found;
        }
        count += 1;
    }
    otherwise
}

fn for_each(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    search(vm, args, JsValue::Undefined, |_, _| None)
}

fn some(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    search(vm, args, JsValue::Bool(false), |_, yes| yes.then_some(JsValue::Bool(true)))
}

fn every(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    search(vm, args, JsValue::Bool(true), |_, yes| (!yes).then_some(JsValue::Bool(false)))
}

fn find(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    search(vm, args, JsValue::Undefined, |value, yes| yes.then(|| value.clone()))
}

fn reduce(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((inner, callback)) = receiver(vm, args) else { return JsValue::Undefined };
    let mut count = 0;
    let mut result = match args.get(1) {
        Some(initial) => initial.clone(),
        None => {
            let (first, more) = vm.iter_next_for(&inner);
            if !more {
                if vm.pending_exception.is_none() {
                    let error = vm.make_type_error("Reduce of a done iterator with no initial value");
                    vm.throw_native(error);
                }
                return JsValue::Undefined;
            }
            count = 1;
            first
        }
    };
    while let (value, true) = vm.iter_next_for(&inner) {
        result = vm.call_value(&callback, &[result, value, JsValue::Number(count as f64)], JsValue::Undefined);
        if vm.failed() {
            vm.close_after_exception(&inner);
            return JsValue::Undefined;
        }
        count += 1;
    }
    result
}

fn from(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let source = args.first().cloned().unwrap_or(JsValue::Undefined);
    let method = vm.get_property_invoking_getter(&source, WELL_KNOWN_ITERATOR);
    if vm.failed() {
        return JsValue::Undefined;
    }
    let iterator = if method.is_function() { vm.create_iterator(&source) } else { source };
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    let inherits = {
        let mut above = match &iterator {
            JsValue::Object(object) => object.borrow().prototype.clone(),
            _ => None,
        };
        loop {
            match above {
                Some(proto) if Rc::ptr_eq(&proto, &vm.iterator_proto) => break true,
                Some(proto) => above = proto.borrow().prototype.clone(),
                None => break false,
            }
        }
    };
    // Others get the methods of Iterator.prototype through a wrapper.
    if inherits { iterator } else { helper(vm, iterator, Action::Drop(0.0)) }
}

#[cfg(test)]
#[test]
fn iterators_follow_their_source() {
    let mut engine = crate::JsEngine::new();
    engine.eval(r#"
        const log = [], proto = Object.getPrototypeOf;
        const values = [].values(), array = proto(values), base = proto(array);
        log.push(array.hasOwnProperty('next'), base === Iterator.prototype, proto(base) === Object.prototype, Object.keys(values).length);
        log.push([[].keys(), new Map().values(), new Set().entries(), ''[Symbol.iterator](), 'a'.matchAll(/a/g)]
            .map(x => x[Symbol.toStringTag]).join());
        const grows = [1]; let text = '';
        for (const x of grows) { text += x; if (grows.length < 3) grows.push(x + 1) }
        const entries = grows.entries(); grows[0] = 9;
        log.push(text, JSON.stringify([...entries]), JSON.stringify([...new Uint8Array([4, 5]).entries()]), [...[, 2]].length);
        let closed = 0;
        function* endless() { try { let i = 0; for (;;) yield i++ } finally { closed++ } }
        log.push(endless().filter(x => x % 2).map((x, i) => x * 10 + i).drop(1).take(2).toArray().join());
        log.push(endless().some(x => x > 3), endless().find(x => x > 6), closed, [1, 2].values().flatMap(x => [x, x]).toArray().join());
        try { [1].values().map(() => { throw new Error('stop') }).next() } catch (e) { log.push(e.message) }
        log.push(Iterator.from({ next() { return { done: this.n > 2, value: this.n++ } }, n: 1 }).toArray().join());
        log.push([1, 2, 3].values().reduce((a, b) => a + b), JSON.stringify('0|a|b'.split('|', 2)), 'xy'.split('', 1).join());
        function* outer() {
            for (const x of { [Symbol.iterator]() { return { next: () => ({ value: 1 }), return() { log.push('closed'); return {} } } } })
                try { yield* endless() } finally { log.push('left'); yield 'late' }
        }
        const run = outer(); run.next(); closed = 0;
        log.push(run.return(5).value, closed, JSON.stringify(run.next()), JSON.stringify(run.next()));
        console.log(log.join(' '));
    "#);
    assert_eq!(engine.console_output(), [concat!(
        "true true true 0 Array Iterator,Map Iterator,Set Iterator,String Iterator,RegExp String Iterator ",
        r#"123 [[0,9],[1,2],[2,3]] [[0,4],[1,5]] 2 31,52 true 7 3 1,1,2,2 stop 1,2 6 ["0","a"] x left closed late 1 "#,
        r#"{"value":5,"done":true} {"done":true}"#,
    )]);
}
