//! Function.prototype methods: call, apply, bind, toString.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::{call::CallArgs, Vm};
use crate::value::*;

// ═══════════════════════════════════════════════════════════
// Function.prototype methods
// ═══════════════════════════════════════════════════════════

/// Function.prototype.call(thisArg, ...args)
pub fn function_call(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let func = vm.current_this.clone();
    if is_function_prototype(vm, &func) {
        return JsValue::Undefined;
    }
    if !func.is_function() {
        return refuse(vm, "call", &func);
    }
    let this_arg = args.first().cloned().unwrap_or(JsValue::Undefined);
    invoke_with_this(vm, &func, &this_arg, args.get(1..).unwrap_or_default())
}

/// %Function.prototype% is a function itself that accepts anything and
/// returns undefined.
fn is_function_prototype(vm: &Vm, value: &JsValue) -> bool {
    matches!(value, JsValue::Object(object) if alloc::rc::Rc::ptr_eq(object, &vm.function_proto))
}

/// Function.prototype.apply(thisArg, argsArray)
pub fn function_apply(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let func = vm.current_this.clone();
    if is_function_prototype(vm, &func) {
        return JsValue::Undefined;
    }
    if !func.is_function() {
        return refuse(vm, "apply", &func);
    }
    let this_arg = args.first().cloned().unwrap_or(JsValue::Undefined);
    let call_args = match args.get(1) {
        None | Some(JsValue::Null | JsValue::Undefined) => Vec::new(),
        Some(list) => match array_like_to_vec(vm, list) {
            Some(list) => list,
            None => return JsValue::Undefined,
        },
    };

    invoke_with_this(vm, &func, &this_arg, &call_args)
}

/// CreateListFromArrayLike (ES2023 §7.3.18). None when an exception is pending.
pub(crate) fn array_like_to_vec(vm: &mut Vm, value: &JsValue) -> Option<Vec<JsValue>> {
    if let JsValue::Array(array) = value {
        let array = array.borrow();
        // Holes and accessors need the generic path.
        if array.properties.is_empty() && array.elements.len() == array.length {
            return Some(array.to_dense_vec());
        }
    }
    if !matches!(value, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
        let error = vm.make_type_error("CreateListFromArrayLike called on non-object");
        vm.throw_native(error);
        return None;
    }
    let length = vm.get_property_invoking_getter(value, "length");
    if vm.pending_exception.is_some() { return None; }
    let length = super::native_string::arg_to_number_checked(vm, &length)?;
    // The argument list has to fit the VM stack.
    if length > 4_000_000.0 {
        let error = vm.make_range_error("Too many arguments in function call");
        vm.throw_native(error);
        return None;
    }
    let mut out = Vec::new();
    for index in 0..length.max(0.0) as usize {
        out.push(vm.get_property_invoking_getter(value, &format!("{index}")));
        if vm.pending_exception.is_some() { return None; }
    }
    Some(out)
}

/// Function.prototype.bind(thisArg, ...args)
pub fn function_bind(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let func = vm.current_this.clone();
    let bound_this = args.first().cloned().unwrap_or(JsValue::Undefined);
    let extra = args.get(1..).unwrap_or_default();

    // Create a new function that wraps the original with bound this + args.
    // We clone the original function, install the bound `this` binding, and
    // store the bound argument list — `invoke_with_this` below prepends them
    // to the call-site arguments for both native and bytecode functions.
    match &func {
        JsValue::Function(f) => {
            let original = f.borrow();
            // Bind adds arguments after any previous prefix. It cannot
            // replace an existing binding, including an arrow's lexical this.
            let mut bound_args = original.bound_args.clone();
            bound_args.extend_from_slice(extra);
            let arity = original.arity.map_or(original.params.len(), |n| n as usize);
            let bound = JsFunction {
                name: original.name.as_ref().map(|n| {
                    let mut s = String::from("bound ");
                    s.push_str(n);
                    s.into()
                }),
                kind: original.kind.clone(),
                object_proto: original.object_proto.clone(),
                this_binding: original.this_binding.clone().or(Some(bound_this)),
                upvalues: original.upvalues.clone(),
                // ES2023 §10.4.1.3: Bound functions do NOT have own .prototype
                prototype: None,
                own_props: original.own_props.clone(),
                arity: Some(arity.saturating_sub(extra.len()) as u32),
                extras: FunctionExtras {
                    params: original.params.clone(),
                    bound_args,
                    bound_target: original.bound_target.clone().or_else(|| Some(f.clone())),
                    with_scopes: original.with_scopes.clone(),
                    super_class: original.super_class.clone(),
                }
                .into(),
            };
            drop(original);
            JsValue::Function(Rc::new(RefCell::new(bound)))
        }
        proxy if proxy.is_function() => {
            let mut bound_args = alloc::vec![func.clone(), bound_this];
            bound_args.extend_from_slice(extra);
            Vm::make_bound_native_callback("bound ", |vm, args| {
                super::native_proxy::forward(vm, &args[0], args[1].clone(), &args[2..])
            }, bound_args)
        }
        _ => refuse(vm, "bind", &func),
    }
}

/// Function.prototype.toString()
pub fn function_to_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    match &vm.current_this {
        JsValue::Function(f) => {
            let func = f.borrow();
            if let (FnKind::Bytecode(chunk), None) = (&func.kind, &func.bound_target) {
                if let Some(text) = chunk.source.text() {
                    return JsValue::String(String::from(text).into());
                }
            }
            let name = func.name.as_deref().map_or("", |name| name.as_str());
            JsValue::String(format!("function {}() {{ [native code] }}", name).into())
        }
        proxy if proxy.is_function() => JsValue::String(String::from("function () { [native code] }").into()),
        other => {
            let other = other.clone();
            refuse(vm, "toString", &other)
        }
    }
}

// ═══════════════════════════════════════════════════════════
// Helper
// ═══════════════════════════════════════════════════════════

/// Function.prototype[Symbol.hasInstance](value)
pub fn has_instance(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let class = vm.current_this.clone();
    let value = args.first().cloned().unwrap_or(JsValue::Undefined);
    JsValue::Bool(class.is_function() && vm.instance_of(&value, &class))
}

/// These methods work on nothing but functions (ES2023, 20.2.3).
fn refuse(vm: &mut Vm, method: &str, receiver: &JsValue) -> JsValue {
    let kind = if receiver.is_null() { "null" } else { receiver.type_of() };
    let error = vm.make_type_error(&format!("Function.prototype.{method} was called on {kind}, which is not a function"));
    vm.throw_native(error);
    JsValue::Undefined
}

fn invoke_with_this(vm: &mut Vm, func: &JsValue, this_val: &JsValue, args: &[JsValue]) -> JsValue {
    match func {
        JsValue::Function(func_rc) => {
            let kind = vm.callable_kind(func_rc);
            // GeneratorStart suspends a dedicated prologue run. Entering it
            // as an ordinary bytecode frame would stop the caller instead.
            if matches!(&kind, FnKind::Bytecode(chunk) if chunk.is_generator) {
                return vm.call_value(func, args, this_val.clone());
            }
            if let FnKind::Bytecode(chunk) = &kind {
                if chunk.is_class_constructor {
                    let name = chunk.name.as_ref().map_or("", |name| name.as_str());
                    let error = vm.make_type_error(&alloc::format!("Class constructor {name} cannot be invoked without 'new'"));
                    vm.throw_native(error);
                    return JsValue::Undefined;
                }
            }
            let this_bind = func_rc.borrow().this_binding.clone();
            let captured_upvalues = func_rc.borrow().upvalues.clone();

            let effective_this = this_bind.unwrap_or_else(|| this_val.clone());
            let is_arrow = match &kind {
                FnKind::Bytecode(chunk) => chunk.is_arrow,
                _ => false,
            };
            let is_strict_fn = match &kind {
                FnKind::Bytecode(chunk) => chunk.strict,
                FnKind::Native(_) => true,
            };
            let effective_this = if !is_arrow
                && !is_strict_fn
                && matches!(effective_this, JsValue::Undefined | JsValue::Null)
            {
                vm.global_this_value()
            } else {
                effective_this
            };
            let saved_current_this = vm.current_this.clone();
            vm.current_this = effective_this.clone();

            let effective_args = CallArgs::with_prefix(&func_rc.borrow().bound_args, args);
            let args = effective_args.as_deref().unwrap_or(args);

            match kind {
                FnKind::Native(native) => {
                    let property = func_rc.borrow().params.first().map(|name| name.as_str().into());
                    let outer = property.map(|name| core::mem::replace(&mut vm.current_property_name, name));
                    let result = native(vm, args);
                    if let Some(outer) = outer {
                        vm.current_property_name = outer;
                    }
                    vm.current_this = saved_current_this;
                    result
                }
                FnKind::Bytecode(chunk) => {
                    #[cfg(feature = "host")]
                    if crate::debug_flag!("LIBJS_DEBUG_CALLS") && chunk.code.len() > 1000 {
                        eprintln!(
                            "[libjs-call] function.call/apply bytecode name={} ops={} args={} this={}",
                            chunk.name.as_ref().map_or("<anon>", |n| n.as_str()),
                            chunk.code.len(),
                            args.len(),
                            effective_this.type_of()
                        );
                    }
                    let captured_with_scopes = match &func {
                        JsValue::Function(f) => f.borrow().with_scopes.clone(),
                        _ => Vec::new(),
                    };
                    let locals = super::Vm::make_call_locals(&chunk, args);
                    let (ip, all_args) = super::Vm::call_prologue(&chunk, &args);
                    let frame = super::CallFrame {
                        chunk,
                        ip,
                        stack_base: vm.stack.len(),
                        locals,
                        upvalue_cells: captured_upvalues,
                        with_scopes: captured_with_scopes,
                        captured_with_scope_len: match &func {
                            JsValue::Function(f) => f.borrow().with_scopes.len(),
                            _ => 0,
                        },
                        this_val: effective_this,
                        global_this: false,
                        is_constructor: false,
                        bind_super_receiver: false,
                        all_args,
                        self_ref: func.clone(),
                        new_target: JsValue::Undefined,
                        after: Default::default(),
                    };
                    vm.frames.push(frame);
                    vm.current_this = saved_current_this;
                    JsValue::Empty
                }
            }
        }
        _ => super::native_proxy::forward(vm, func, this_val.clone(), args),
    }
}

#[cfg(test)]
#[test]
fn bound_calls_keep_prefix_order_and_receiver() {
    let mut engine = crate::JsEngine::new();
    let result = engine.eval(r#"
        function join(a, b, c) { return this.tag + a + b + c + arguments.length; }
        const f = join.bind({tag:'x'}, 'a').bind({tag:'y'}, 'b');
        const slice = String.prototype.slice.bind('abcd', 1);
        function Pair(a, b) { this.value = a + b; }
        const First = Pair.bind(null, 'a');
        const Plain = Pair.bind(null);
        [f('c'), f.call(null, 'd'), f.apply(null, ['e']),
         slice.call(null, 3), slice(4), join.call({tag:'z'}, 'a', 'b', 'c'),
         new First('b').value, new Plain('c','d').value,
         (function() { return arguments.length; }).call()].join('/');
    "#);
    assert_eq!(result.to_js_string(), "xabc3/xabd3/xabe3/bc/bcd/zabc3/ab/cd/0");
}

#[cfg(test)]
#[test]
fn the_prototype_of_functions_can_be_called() {
    let mut engine = crate::JsEngine::new();
    let result = engine.eval("[Function.prototype.call(1), Function.prototype.apply(null, [2]), Function.prototype(3), \
        Function.prototype.call(class {}) === Function.prototype.call({})].join()");
    assert_eq!(result.to_js_string(), ",,,true");
}

#[cfg(test)]
#[test]
fn a_bound_function_calls_its_own_self() {
    let mut engine = crate::JsEngine::new();
    let result = engine.eval("const walk = function step(sign, n) { return n ? sign + step(sign, n - 1) : ''; }.bind(null, '+');\
        const who = function me() { return [me, arguments.callee]; }, bound = who.bind().bind();\
        [walk(3), bound()[0] === who, bound()[1] === who].join()");
    assert_eq!(result.to_js_string(), "+++,true,true");
}
