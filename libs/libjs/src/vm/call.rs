//! Function call, method call, and constructor handling.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

mod numeric;

use super::{CallFrame, Vm};
use crate::value::*;

// A native callback may re-enter the VM and grow the operand stack.
// Move arguments into independent storage, keeping short calls off the heap.
pub(super) enum CallArgs {
    Empty,
    One([JsValue; 1]),
    Two([JsValue; 2]),
    Three([JsValue; 3]),
    Many(Vec<JsValue>),
}

impl CallArgs {
    /// Keep the caller's slice when there is no prefix. Bound calls need
    /// independent storage so the function borrow ends before JS re-entry.
    pub(super) fn with_prefix(prefix: &[JsValue], args: &[JsValue]) -> Option<Vec<JsValue>> {
        (!prefix.is_empty()).then(|| [prefix, args].concat())
    }

    #[inline]
    pub(super) fn take(stack: &mut Vec<JsValue>, start: usize) -> Self {
        match stack.len() - start {
            0 => Self::Empty,
            1 => Self::One([stack.pop().unwrap()]),
            2 => {
                let b = stack.pop().unwrap();
                Self::Two([stack.pop().unwrap(), b])
            }
            3 => {
                let c = stack.pop().unwrap();
                let b = stack.pop().unwrap();
                Self::Three([stack.pop().unwrap(), b, c])
            }
            _ => Self::Many(stack.drain(start..).collect()),
        }
    }

    #[inline]
    pub(super) fn as_slice(&self) -> &[JsValue] {
        match self {
            Self::Empty => &[],
            Self::One(a) => a,
            Self::Two(a) => a,
            Self::Three(a) => a,
            Self::Many(a) => a,
        }
    }
}

impl Vm {
    fn materialize_prototype_object_from_value(
        &mut self,
        value: &JsValue,
    ) -> Option<Rc<RefCell<JsObject>>> {
        match value {
            JsValue::Object(obj_rc) => Some(obj_rc.clone()),
            JsValue::Array(arr_rc) => {
                let arr = arr_rc.borrow();
                let mut obj = JsObject::new();
                obj.prototype = Some(self.array_proto.clone());
                obj.properties.insert(
                    String::from("length"),
                    Property::data(JsValue::Number(arr.length as f64)),
                );
                for (&idx, val) in &arr.elements {
                    obj.properties
                        .insert(alloc::format!("{}", idx), Property::data(val.clone()));
                }
                for (key, prop) in &arr.properties {
                    obj.properties.insert(key.clone().into(), prop.clone());
                }
                Some(Rc::new(RefCell::new(obj)))
            }
            JsValue::Function(func_rc) => {
                let func = func_rc.borrow();
                let mut obj = JsObject::new();
                obj.prototype = Some(self.function_proto.clone());
                for (key, val) in func.own_props.iter() {
                    obj.properties
                        .insert(key.clone().into(), Property::data(val.clone()));
                }
                Some(Rc::new(RefCell::new(obj)))
            }
            _ => None,
        }
    }

    pub(super) fn is_constructable_value(&mut self, value: &JsValue) -> bool {
        match value {
            JsValue::Function(func_rc) => {
                let func = func_rc.borrow();
                match &func.kind {
                    FnKind::Bytecode(chunk) => chunk.is_constructable(),
                    FnKind::Native(_) => matches!(
                        func.own_props.get("__constructable__"),
                        Some(JsValue::Bool(true))
                    ),
                }
            }
            JsValue::Object(obj_rc)
                if obj_rc.borrow().internal_tag.as_deref()
                    == Some(super::native_proxy::PROXY_TAG) =>
            {
                super::native_proxy::proxy_target(value)
                    .map(|target| self.is_constructable_value(&target))
                    .unwrap_or(false)
            }
            _ => false,
        }
    }

    fn unwrap_namespace_constructor_candidate(
        &mut self,
        value: &JsValue,
        preferred_prop: Option<&str>,
        depth: usize,
    ) -> Option<JsValue> {
        if depth == 0 {
            return None;
        }
        if self.is_constructable_value(value) {
            return Some(value.clone());
        }

        if let Some(prop_name) = preferred_prop {
            let candidate = self.get_property_invoking_getter(value, prop_name);
            if self.is_constructable_value(&candidate) {
                return Some(candidate);
            }
            if let Some(unwrapped) =
                self.unwrap_namespace_constructor_candidate(&candidate, None, depth - 1)
            {
                return Some(unwrapped);
            }
        }

        let keys = match value {
            JsValue::Object(obj) => {
                let mut keys = obj.borrow().keys();
                keys.sort();
                keys
            }
            _ => return None,
        };

        if keys.len() != 1 {
            return None;
        }

        let candidate = self.get_property_invoking_getter(value, &keys[0]);
        if self.is_constructable_value(&candidate) {
            return Some(candidate);
        }
        self.unwrap_namespace_constructor_candidate(&candidate, None, depth - 1)
    }

    fn constructor_prototype_from_value(
        &mut self,
        value: &JsValue,
    ) -> Option<Rc<RefCell<JsObject>>> {
        match value {
            JsValue::Function(func_rc) => {
                let maybe_proto = {
                    let f = func_rc.borrow();
                    if let Some(proto_val) = f.own_props.get("prototype") {
                        match proto_val {
                            JsValue::Object(proto_obj) => Some(proto_obj.clone()),
                            JsValue::Array(_) | JsValue::Function(_) => None,
                            _ => Some(self.object_proto.clone()),
                        }
                    } else if matches!(
                        &f.kind,
                        FnKind::Native(_) if !matches!(
                            f.own_props.get("__constructable__"),
                            Some(JsValue::Bool(true))
                        )
                    ) {
                        None
                    } else {
                        f.prototype.clone()
                    }
                };
                if maybe_proto.is_some() {
                    return maybe_proto;
                }

                let own_proto_val = {
                    let f = func_rc.borrow();
                    f.own_props.get("prototype").cloned()
                };
                if let Some(proto_val @ (JsValue::Array(_) | JsValue::Function(_))) = own_proto_val
                {
                    if let Some(proto_obj) =
                        self.materialize_prototype_object_from_value(&proto_val)
                    {
                        func_rc.borrow_mut().prototype = Some(proto_obj.clone());
                        return Some(proto_obj);
                    }
                }

                let proto = Rc::new(RefCell::new(JsObject::new()));
                proto.borrow_mut().prototype = Some(self.object_proto.clone());
                proto.borrow_mut().set_hidden(
                    String::from("constructor"),
                    JsValue::Function(func_rc.clone()),
                );
                func_rc.borrow_mut().prototype = Some(proto.clone());
                Some(proto)
            }
            JsValue::Object(obj_rc)
                if obj_rc.borrow().internal_tag.as_deref()
                    == Some(super::native_proxy::PROXY_TAG) =>
            {
                super::native_proxy::proxy_target(value)
                    .and_then(|target| self.constructor_prototype_from_value(&target))
            }
            _ => None,
        }
    }

    pub(super) fn construct_with_new_target(
        &mut self,
        ctor: &JsValue,
        args: &[JsValue],
        new_target: &JsValue,
    ) -> bool {
        self.construct_with_receiver(ctor, args, new_target, None)
    }

    /// Raise an exception inside a call instruction. Without a handler the
    /// calling script must stop as well, instead of going on with undefined.
    /// Returns whether a handler took over.
    fn throw_from_call(&mut self, error: JsValue) -> bool {
        let handled = self.handle_exception(error);
        if !handled {
            self.stack.push(JsValue::Undefined);
            self.unwinding = true;
        }
        handled
    }

    /// Native constructors often build a plain object of their own. It is an
    /// instance of the called class all the same.
    fn adopt_instance(&self, result: &JsValue, instance: &JsValue) {
        let (JsValue::Object(result), JsValue::Object(instance)) = (result, instance) else { return };
        if Rc::ptr_eq(result, instance) {
            return;
        }
        let Some(class) = instance.borrow().prototype.clone() else { return };
        let mut result = result.borrow_mut();
        let plain = result.prototype.as_ref().is_some_and(|proto| Rc::ptr_eq(proto, &self.object_proto));
        let unset = result.prototype.is_none() && result.internal_tag.is_none();
        if (plain || unset) && !Rc::ptr_eq(&class, &self.object_proto) {
            result.prototype = Some(class);
        }
    }

    fn construct_with_receiver(
        &mut self,
        ctor: &JsValue,
        args: &[JsValue],
        new_target: &JsValue,
        receiver: Option<JsValue>,
    ) -> bool {
        if self.frames.len() >= Self::MAX_CALL_DEPTH {
            let err = self.make_range_error("Maximum call stack size exceeded");
            self.throw_from_call(err);
            return true;
        }
        if !self.is_constructable_value(new_target) {
            let name = match new_target {
                JsValue::Function(f) => f.borrow().name.clone().unwrap_or_default(),
                value => value.type_of().into(),
            };
            let exc = self.make_type_error(&alloc::format!("{name} is not a constructor"));
            self.throw_from_call(exc);
            return true;
        }
        // A bound constructor ignores bound this, prepends its arguments
        // and substitutes the original target only for an ordinary new call.
        if let JsValue::Function(bound) = ctor {
            let target = bound.borrow().bound_target.clone();
            if let Some(target) = target {
                let target = JsValue::Function(target);
                let combined = CallArgs::with_prefix(&bound.borrow().bound_args, args);
                let effective = if new_target.strict_eq(ctor) { &target } else { new_target };
                return self.construct_with_receiver(&target, combined.as_deref().unwrap_or(args), effective, receiver);
            }
        }
        let mut ctor = ctor.clone();
        loop {
            match ctor {
                JsValue::Function(func_rc) => {
                    let kind = self.callable_kind(&func_rc);
                    let constructable = {
                        let f = func_rc.borrow();
                        match &f.kind {
                            FnKind::Bytecode(chunk) => chunk.is_constructable(),
                            FnKind::Native(_) => matches!(
                                f.own_props.get("__constructable__"),
                                Some(JsValue::Bool(true))
                            ),
                        }
                    };
                    if !constructable {
                        let name = func_rc.borrow().name.clone().unwrap_or_default();
                        let msg = alloc::format!(
                            "{} is not a constructor",
                            if name.is_empty() {
                                "(intermediate value)".into()
                            } else {
                                name
                            }
                        );
                        let exc = self.make_type_error(&msg);
                        self.throw_from_call(exc);
                        return true;
                    }

                    let is_arrow = match &kind {
                        FnKind::Bytecode(chunk) => chunk.is_arrow,
                        _ => false,
                    };
                    // Arrow functions and generators cannot be constructors (ES2023 §15.4.1)
                    let is_generator = match &kind {
                        FnKind::Bytecode(chunk) => chunk.is_generator,
                        _ => false,
                    };
                    if is_arrow || is_generator {
                        let name = func_rc.borrow().name.clone().unwrap_or_default();
                        let msg = alloc::format!(
                            "{} is not a constructor",
                            if name.is_empty() {
                                "(intermediate value)".into()
                            } else {
                                name
                            }
                        );
                        let exc = self.make_type_error(&msg);
                        self.throw_from_call(exc);
                        return true;
                    }

                    let ctor_proto = self
                        .constructor_prototype_from_value(new_target)
                        .or(Some(self.object_proto.clone()));
                    let new_obj = if let Some(JsValue::Object(existing)) = &receiver {
                        existing.borrow_mut().prototype = ctor_proto;
                        JsValue::Object(existing.clone())
                    } else {
                        let instance = JsObject::allocate(ctor_proto);
                        if let FnKind::Bytecode(chunk) = &kind {
                            if chunk.made.get() > 0 {
                                instance.borrow_mut().properties.expect(chunk.made.get() as usize);
                            }
                        }
                        if let Some(realm) = &mut self.realm_allocations {
                            realm.objects.remember(&instance);
                        }
                        JsValue::Object(instance)
                    };

                    self.current_this = new_obj.clone();

                    match kind {
                        FnKind::Native(native_fn) => {
                            self.native_constructor_depth += 1;
                            let result = native_fn(self, args);
                            self.native_constructor_depth -= 1;
                            if let Some(exc) = self.pending_exception.take() {
                                self.throw_from_call(exc);
                            } else if result.is_object()
                                || result.is_array()
                                || result.is_function()
                            {
                                // ES2015 9.2.2: a constructor returning an
                                // Object (functions included — `new Function`
                                // relies on this) overrides the fresh `this`.
                                self.adopt_instance(&result, &new_obj);
                                self.stack.push(result);
                            } else {
                                self.stack.push(new_obj);
                            }
                        }
                        FnKind::Bytecode(chunk) => {
                            let captured_upvalues = func_rc.borrow().upvalues.clone();
                            let captured_with_scopes = func_rc.borrow().with_scopes.clone();
                            let locals = self.call_locals(&chunk, args);
                            let ctor_ref = JsValue::Function(func_rc.clone());
                            let (ip, all_args) = super::Vm::call_prologue(&chunk, &args);
                            push_frame!(self.frames, {
                                chunk: chunk,
                                ip: ip,
                                stack_base: self.stack.len(),
                                locals: locals,
                                upvalue_cells: captured_upvalues,
                                with_scopes: captured_with_scopes,
                                captured_with_scope_len: func_rc.borrow().with_scopes.len(),
                                this_val: new_obj,
                                global_this: false,
                                is_constructor: true,
                                bind_super_receiver: false,
                                all_args: all_args,
                                self_ref: ctor_ref,
                                new_target: new_target.clone(),
                                after: Default::default(),
                            });
                        }
                    }
                    return true;
                }
                JsValue::Object(ref obj_rc)
                    if obj_rc.borrow().internal_tag.as_deref()
                        == Some(super::native_proxy::PROXY_TAG) =>
                {
                    if let Some(result) = super::native_proxy::proxy_construct(self, &ctor, args, new_target) {
                        self.stack.push(result);
                        return true;
                    }
                    if let Some(target) = super::native_proxy::proxy_target(&ctor) {
                        ctor = target;
                        continue;
                    }
                }
                _ => return false,
            }
        }
    }

    /// Transfer arguments from the operand stack straight into ordinary
    /// bytecode frames. Native, bound-argument, generator and constructor
    /// calls still need the complete invocation protocol below.
    pub(crate) fn enter_stack_call(&mut self, callee_index: usize, method: bool) -> bool {
        if self.frames.len() >= Self::MAX_CALL_DEPTH {
            return false;
        }
        let JsValue::Function(callee) = &self.stack[callee_index] else {
            return false;
        };
        let function = callee.borrow();
        let FnKind::Bytecode(chunk) = &function.kind else {
            return false;
        };
        if chunk.pending.is_some() || !function.bound_args.is_empty()
            || chunk.is_generator || chunk.is_class_constructor
        {
            return false;
        }
        #[cfg(feature = "host")]
        if chunk.code.len() > 1000 && crate::debug_flag!("LIBJS_DEBUG_CALLS") {
            return false;
        }
        if let Some((value, steps)) = self.numeric_leaf(chunk, &self.stack[callee_index + 1..]) {
            #[cfg(target_arch = "x86_64")]
            if chunk.native.warm_up(self.native_after) {
                // Machine code calls it without coming here.
                let chunk = chunk.clone();
                crate::native::prepare(&chunk, &mut self.native_code, self.native_after);
            }
            drop(function);
            self.steps += steps;
            self.stack.truncate(callee_index - usize::from(method));
            self.stack.push(JsValue::Number(value));
            if !method {
                self.current_this = JsValue::Undefined;
            }
            self.last_exception = None;
            self.control_flow_restored = false;
            return true;
        }
        drop(function);
        self.push_script_frame(callee_index, method, None);
        true
    }

    /// `new` for an ordinary function or class whose arguments end the
    /// operand stack. False if nothing was done.
    fn enter_new(&mut self, callee_index: usize) -> bool {
        if self.frames.len() >= Self::MAX_CALL_DEPTH {
            return false;
        }
        let JsValue::Function(function) = &self.stack[callee_index] else { return false };
        let (expected, prototype) = {
            let function = function.borrow();
            let FnKind::Bytecode(chunk) = &function.kind else { return false };
            if chunk.pending.is_some() || chunk.is_generator || chunk.is_arrow || !chunk.is_constructable()
                || function.bound_target.is_some() || !function.bound_args.is_empty()
            {
                return false;
            }
            let prototype = match function.own_props.get("prototype") {
                Some(JsValue::Object(prototype)) => prototype.clone(),
                None => match &function.prototype {
                    Some(prototype) => prototype.clone(),
                    None => return false,
                },
                Some(_) => return false,
            };
            (chunk.made.get(), prototype)
        };
        let instance = JsObject::allocate(Some(prototype));
        if expected > 0 {
            instance.borrow_mut().properties.expect(expected as usize);
        }
        if let Some(realm) = &mut self.realm_allocations {
            realm.objects.remember(&instance);
        }
        let instance = JsValue::Object(instance);
        self.current_this = instance.clone();
        self.push_script_frame(callee_index, false, Some(instance));
        true
    }

    /// Begin the script function at this place of the operand stack with the
    /// arguments behind it. `made` is the new object of a constructor.
    #[inline(always)]
    pub(crate) fn push_script_frame(&mut self, callee_index: usize, method: bool, made: Option<JsValue>) {
        let JsValue::Function(callee) = &self.stack[callee_index] else { unreachable!() };
        let function = callee.borrow();
        let FnKind::Bytecode(chunk) = &function.kind else { unreachable!() };
        let chunk = chunk.clone();
        // `arguments` and rest parameters read all of them.
        let all_args = if chunk.call_entry == 0 {
            self.stack[callee_index + 1..].to_vec()
        } else {
            Vec::new()
        };
        let bound_this = if made.is_some() { None } else { function.this_binding.clone() };
        let mut locals = self.spare_locals.pop().unwrap_or_default();
        let upvalue_cells = function.upvalues.clone();
        // Hardly any function was made within `with`.
        let with_scopes = if function.with_scopes.is_empty() { Vec::new() } else { function.with_scopes.clone() };
        drop(function);

        if let Some(special) = &chunk.special_locals {
            // Parameters move over as they are, all other slots are undefined.
            let given = self.stack.len() - callee_index - 1;
            let count = chunk.local_count as usize;
            let taken = given.min(chunk.parameter_slots as usize).min(count);
            Self::reserve_locals(&mut locals, count);
            self.stack.truncate(callee_index + 1 + taken);
            // SAFETY: The arguments leave the stack by shortening it, and the
            // reserved slots become their only owner.
            unsafe {
                self.stack.set_len(callee_index + 1);
                let source = self.stack.as_ptr().add(callee_index + 1);
                let target: *mut super::LocalSlot = locals.as_mut_ptr();
                for at in 0..taken {
                    target.add(at).write(super::LocalSlot::Direct(source.add(at).read()));
                }
                for at in taken..count {
                    target.add(at).write(super::LocalSlot::Direct(JsValue::Undefined));
                }
                locals.set_len(count);
            }
            for &at in special.iter() {
                Self::begin_special_local(&mut locals[at as usize], &chunk, at as usize, taken);
            }
        } else {
            Self::init_locals(&mut locals, &chunk, self.stack.drain(callee_index + 1..));
        }
        let self_ref = self.stack.pop().unwrap();
        let receiver = if method {
            self.stack.pop().unwrap()
        } else if made.is_none() {
            self.current_this = JsValue::Undefined;
            JsValue::Undefined
        } else {
            JsValue::Undefined
        };
        let is_constructor = made.is_some();
        let new_target = if is_constructor { self_ref.clone() } else { JsValue::Undefined };
        let this_val = made.or(bound_this).unwrap_or(receiver);
        let global_this = !chunk.is_arrow && !chunk.strict && this_val.is_nullish();
        let stack_base = self.stack.len();
        let ip = chunk.call_entry;
        let captured_with_scope_len = with_scopes.len();
        push_frame!(self.frames, {
            chunk: chunk,
            ip: ip,
            stack_base: stack_base,
            locals: locals,
            upvalue_cells: upvalue_cells,
            captured_with_scope_len: captured_with_scope_len,
            with_scopes: with_scopes,
            this_val: this_val,
            global_this: global_this,
            is_constructor: is_constructor,
            bind_super_receiver: false,
            all_args: all_args,
            self_ref: self_ref,
            new_target: new_target,
            after: Default::default(),
        });
        self.last_exception = None;
        self.control_flow_restored = false;
    }

    /// Read `proxy[key]` by a script trap that runs as a frame of its own: the
    /// loop goes on in it and finds the value on the stack. False if nothing
    /// was started, as for proxies without such a trap.
    pub(super) fn enter_proxy_get(&mut self, proxy: &JsValue, key: &JsStr, receiver: &JsValue) -> bool {
        let Some((target, handler)) = super::native_proxy::get_target_handler(proxy) else { return false };
        let super::lookup::Found::Value(trap) = self.find_named(&handler, "get") else { return false };
        if !matches!(&trap, JsValue::Function(function)
            if matches!(function.borrow().kind, FnKind::Bytecode(_)))
        {
            return false;
        }
        let base = self.stack.len();
        self.stack.extend([handler, trap, target, JsValue::String(key.clone()), receiver.clone()]);
        if self.enter_stack_call(base + 1, true) {
            return true;
        }
        self.stack.truncate(base);
        false
    }

    /// Call with the arguments of `f(...list)`: Stack = [..., callee, list].
    /// Returns how many arguments replaced the list.
    pub(super) fn unpack_arguments(&mut self) -> usize {
        let Some(JsValue::Array(list)) = self.stack.pop() else { return 0 };
        // The list was built for this call only.
        let list = match Rc::try_unwrap(list) {
            Ok(list) => list.into_inner(),
            Err(shared) => {
                let values = shared.borrow().to_dense_vec();
                self.stack.extend(values.iter().cloned());
                return values.len();
            }
        };
        let count = list.len();
        list.move_to(&mut self.stack);
        count
    }

    /// Regular function call: Stack = [..., callee, arg1..argN]
    pub fn call_function(&mut self, argc: usize) {
        let frame_stack_base = self.frames.last().map(|f| f.stack_base).unwrap_or(0);
        if self.stack.len().saturating_sub(frame_stack_base) < argc + 1 {
            #[cfg(feature = "host")]
            if crate::debug_flag!("LIBJS_DEBUG_CALLFUNCTION") {
                let frame = self.frames.last();
                let ops = frame
                    .map(|f| {
                        let mut s = alloc::string::String::new();
                        let ip = f.ip;
                        for back in 1..=ip.min(10) {
                            let check_ip = ip - back;
                            if !s.is_empty() {
                                s.push_str(" <- ");
                            }
                            s.push_str(&alloc::format!("{:?}", f.chunk.code[check_ip]));
                        }
                        s
                    })
                    .unwrap_or_default();
                std::eprintln!(
                    "[libjs-callfunction] underflow argc={} len={} frame_base={} ops=[{}]",
                    argc,
                    self.stack.len(),
                    frame_stack_base,
                    ops
                );
            }
            self.stack.truncate(frame_stack_base);
            self.stack.push(JsValue::Undefined);
            return;
        }
        let args_start = self.stack.len() - argc;
        let callee_idx = args_start - 1;
        if self.enter_stack_call(callee_idx, false) {
            return;
        }
        #[cfg(feature = "host")]
        let callee = &self.stack[callee_idx];
        #[cfg(feature = "host")]
        if crate::debug_flag!("LIBJS_DEBUG_CALLFUNCTION")
            && !matches!(callee, JsValue::Function(_))
        {
            let mut ops = alloc::string::String::new();
            if let Some(frame) = self.frames.last() {
                let ip = frame.ip;
                for back in 1..=ip.min(10) {
                    let check_ip = ip - back;
                    if !ops.is_empty() {
                        ops.push_str(" <- ");
                    }
                    ops.push_str(&alloc::format!("{:?}", frame.chunk.code[check_ip]));
                }
            }
            let stack_tail = self
                .stack
                .iter()
                .enumerate()
                .rev()
                .take(12)
                .map(|(idx, value)| {
                    alloc::format!("{}:{}:{}", idx, value.type_of(), value.to_js_string())
                })
                .collect::<Vec<_>>()
                .join(",");
            std::eprintln!(
                "[libjs-callfunction] argc={} len={} callee_idx={} args_start={} callee={}:{} ops=[{}] tail=[{}]",
                argc,
                self.stack.len(),
                callee_idx,
                args_start,
                callee.type_of(),
                callee.to_js_string(),
                ops,
                stack_tail
            );
        }
        let args = CallArgs::take(&mut self.stack, args_start);
        let callee = self.stack.pop().unwrap();
        self.last_exception = None;
        self.current_this = JsValue::Undefined;
        self.invoke_function(&callee, args.as_slice(), JsValue::Undefined);
        // `control_flow_restored` is a one-shot signal that pertains to a
        // single call_value invocation. Bytecode-level Op::Call is not
        // consumed by call_value, so reset the flag here to prevent it from
        // bleeding into the next, unrelated `call_value` (which would
        // otherwise see a phantom control-flow restoration and return
        // JsValue::Empty for an unrelated native call).
        self.control_flow_restored = false;
    }

    /// Method call: Stack = [..., this_obj, method_fn, arg1..argN]
    pub fn call_method(&mut self, argc: usize) {
        let frame_stack_base = self.frames.last().map(|f| f.stack_base).unwrap_or(0);
        if self.stack.len().saturating_sub(frame_stack_base) < argc + 2 {
            self.stack.truncate(frame_stack_base);
            self.stack.push(JsValue::Undefined);
            return;
        }
        let args_start = self.stack.len() - argc;
        let method_idx = args_start - 1;
        if self.enter_stack_call(method_idx, true) {
            return;
        }
        #[cfg(feature = "host")]
        let this_idx = method_idx - 1;

        // Method arguments and receiver are consumed by the call. Move
        // their strings out of the operand stack, including large parsers'
        // receiver strings that used to be cloned on every charCodeAt.
        let args = CallArgs::take(&mut self.stack, args_start);
        let callee = self.stack.pop().unwrap();
        let this_val = self.stack.pop().unwrap();
        #[cfg(feature = "host")]
        if crate::debug_flag!("LIBJS_DEBUG_CALLMETHOD")
            && !matches!(callee, JsValue::Function(_))
        {
            let stack_tail = self
                .stack
                .iter()
                .enumerate()
                .rev()
                .take(12)
                .map(|(idx, value)| {
                    alloc::format!("{}:{}:{}", idx, value.type_of(), value.to_js_string())
                })
                .collect::<Vec<_>>()
                .join(",");
            std::eprintln!(
                "[libjs-callmethod] argc={} len={} this_idx={} method_idx={} args_start={} this={}:{} callee={}:{} tail=[{}]",
                argc,
                self.stack.len(),
                this_idx,
                method_idx,
                args_start,
                this_val.type_of(),
                this_val.to_js_string(),
                callee.type_of(),
                callee.to_js_string(),
                stack_tail
            );
        }

        self.last_exception = None;
        self.invoke_function(&callee, args.as_slice(), this_val);
        self.control_flow_restored = false;
    }

    /// Component renderers schedule several callbacks per nesting level.
    /// These frames live on the heap. Keep native re-entry independently
    /// bounded in call_value to protect the much smaller Rust stack.
    pub(crate) const MAX_CALL_DEPTH: usize = 768;

    pub(super) fn invoke_native(
        &mut self,
        native_fn: fn(&mut Vm, &[JsValue]) -> JsValue,
        args: &[JsValue],
        effective_this: JsValue,
    ) {
        let saved_current_this = core::mem::replace(&mut self.current_this, effective_this);
        let frame_depth_before_native = self.frames.len();
        let result = native_fn(self, args);
        // Check if the native function signalled an exception.
        if let Some(exc) = self.pending_exception.take() {
            if self.throw_from_call(exc) {
                // Control transferred into a JS catch handler.
                // Internal helpers must stop normal execution
                // without disturbing the handler-prepared stack.
                self.control_flow_restored = true;
            }
        } else {
            if matches!(result, JsValue::Empty) {
                // Some native helpers (notably Function.prototype.call/apply
                // dispatching to bytecode) push a new frame and return Empty as
                // a control-transfer marker. A plain native call still needs a
                // JavaScript completion value, otherwise expression evaluation
                // silently consumes values from the caller's stack.
                if self.frames.len() == frame_depth_before_native {
                    self.stack.push(JsValue::Undefined);
                }
            } else {
                self.stack.push(result);
            }
        }
        self.current_this = saved_current_this;
    }

    /// Invoke a function value with the given arguments and this binding.
    pub(super) fn invoke_function(
        &mut self,
        callee: &JsValue,
        args: &[JsValue],
        this_val: JsValue,
    ) {
        // Guard against stack overflow from deep recursion
        if self.frames.len() >= Self::MAX_CALL_DEPTH {
            let err = self.make_range_error("Maximum call stack size exceeded");
            self.throw_from_call(err);
            return;
        }
        match callee {
            JsValue::Function(func_rc) => {
                let native = {
                    let function = func_rc.borrow();
                    match &function.kind {
                        FnKind::Native(native)
                            if function.bound_args.is_empty()
                                && function.this_binding.is_none()
                                && function.params.is_empty() =>
                        {
                            Some(*native)
                        }
                        _ => None,
                    }
                };
                if let Some(native) = native {
                    self.invoke_native(native, args, this_val);
                    return;
                }
                // Extract what we need before any mutable VM operations
                let kind = self.callable_kind(&func_rc);
                let this_bind = func_rc.borrow().this_binding.clone();
                let captured_upvalues = func_rc.borrow().upvalues.clone();

                // ES2023 §15.7.1: Class constructors cannot be invoked without `new`.
                let is_class_ctor = match &kind {
                    FnKind::Bytecode(chunk) => chunk.is_class_constructor,
                    _ => false,
                };
                if is_class_ctor {
                    let name = func_rc.borrow().name.clone().unwrap_or_default();
                    let msg = alloc::format!(
                        "Class constructor {} cannot be invoked without 'new'",
                        if name.is_empty() {
                            "(anonymous)".into()
                        } else {
                            name
                        }
                    );
                    let exc = self.make_type_error(&msg);
                    self.throw_from_call(exc);
                    return;
                }

                let effective_this = this_bind.unwrap_or(this_val);
                // ES2023 §10.2.1.1: In sloppy mode, if `this` is undefined/null,
                // coerce to the global object (the "this substitution" rule).
                // Arrow functions don't have their own `this` — they inherit from
                // the enclosing scope via `this_binding`, so this only applies
                // to regular functions.
                let is_arrow = match &kind {
                    FnKind::Bytecode(c) => c.is_arrow,
                    _ => false,
                };
                let is_strict_fn = match &kind {
                    FnKind::Bytecode(c) => c.strict,
                    FnKind::Native(_) => true,
                };
                let effective_this = if !is_arrow
                    && !is_strict_fn
                    && matches!(effective_this, JsValue::Undefined | JsValue::Null)
                {
                    self.global_this_value()
                } else {
                    effective_this
                };
                // Prepend bound arguments (from Function.prototype.bind) to call args
                // per ES2023 §10.4.1.1 [[Call]].
                let effective_args = CallArgs::with_prefix(&func_rc.borrow().bound_args, args);
                let args = effective_args.as_deref().unwrap_or(args);

                match kind {
                    FnKind::Native(native_fn) => {
                        // Shared accessors look up which property they serve.
                        let property = func_rc.borrow().params.first().map(|name| JsStr::from(name.as_str()));
                        let outer = property.map(|name| core::mem::replace(&mut self.current_property_name, name));
                        self.invoke_native(native_fn, args, effective_this);
                        if let Some(outer) = outer {
                            self.current_property_name = outer;
                        }
                    }
                    FnKind::Bytecode(chunk) => {
                        // Native callbacks (including Array.sort comparators)
                        // also invoke bytecode without entering enter_stack_call.
                        if let Some((value, steps)) = self.numeric_leaf(&chunk, args) {
                            self.steps += steps;
                            self.stack.push(JsValue::Number(value));
                            return;
                        }
                        let saved_current_this = core::mem::replace(&mut self.current_this, effective_this.clone());
                        #[cfg(feature = "host")]
                        if crate::debug_flag!("LIBJS_DEBUG_CALLS")
                            && chunk.code.len() > 1000
                        {
                            eprintln!(
                                "[libjs-call] invoke bytecode name={} ops={} args={} this={}",
                                chunk.name.as_ref().map_or("<anon>", |n| n.as_str()),
                                chunk.code.len(),
                                args.len(),
                                effective_this.type_of()
                            );
                        }
                        let locals = self.call_locals(&chunk, args);

                        // Generator function: return a GeneratorObject instead of executing
                        if chunk.is_generator {
                            match self.run_generator_prologue(
                                chunk.clone(),
                                locals,
                                captured_upvalues.clone(),
                                effective_this.clone(),
                                callee.clone(),
                                args.to_vec(),
                            ) {
                                Ok((start_ip, locals, stack_snapshot)) => {
                                    let gen_obj = super::native_generator::create_generator_object(
                                        self,
                                        callee,
                                        chunk,
                                        start_ip,
                                        locals,
                                        captured_upvalues,
                                        effective_this,
                                        stack_snapshot,
                                    );
                                    self.stack.push(gen_obj);
                                }
                                Err(exc) => {
                                    if self.throw_from_call(exc) {
                                        self.control_flow_restored = true;
                                    }
                                }
                            }
                            self.current_this = saved_current_this;
                            return;
                        }

                        let captured_with_scopes = match callee {
                            JsValue::Function(f) => f.borrow().with_scopes.clone(),
                            _ => Vec::new(),
                        };
                        let (ip, all_args) = super::Vm::call_prologue(&chunk, &args);
                        push_frame!(self.frames, {
                            chunk: chunk,
                            ip: ip,
                            stack_base: self.stack.len(),
                            locals: locals,
                            upvalue_cells: captured_upvalues,
                            with_scopes: captured_with_scopes,
                            captured_with_scope_len: match callee {
                                JsValue::Function(ref f) => f.borrow().with_scopes.len(),
                                _ => 0,
                            },
                            this_val: effective_this,
                            global_this: false,
                            is_constructor: false,
                            bind_super_receiver: false,
                            all_args: all_args,
                            self_ref: callee.clone(),
                            new_target: JsValue::Undefined,
                            after: Default::default(),
                        });
                        self.current_this = saved_current_this;
                    }
                }
            }
            JsValue::Object(ref obj_rc)
                if obj_rc.borrow().internal_tag.as_deref()
                    == Some(super::native_proxy::PROXY_TAG) =>
            {
                use super::native_proxy::{proxy_apply, Applied};
                match proxy_apply(self, callee, &this_val, args) {
                    Applied::Result(result) => self.stack.push(result),
                    Applied::Target(target) => self.invoke_function(&target, args, this_val),
                    Applied::Threw => {
                        let error = self.pending_exception.take().unwrap_or(JsValue::Undefined);
                        self.throw_from_call(error);
                    }
                    Applied::Revoked => {
                        let error = self.make_type_error("Cannot perform 'apply' on a proxy that has been revoked");
                        self.throw_from_call(error);
                    }
                }
            }
            // %Function.prototype% accepts anything and returns undefined.
            JsValue::Object(ref object) if Rc::ptr_eq(object, &self.function_proto) => {
                self.stack.push(JsValue::Undefined);
            }
            _other => {
                // Try to extract the method name from the current call frame's bytecode
                let mut context = alloc::string::String::new();
                if let Some(frame) = self.frames.last() {
                    let ip = frame.ip;
                    let code = &frame.chunk.code;
                    let consts = &frame.chunk.constants;
                    if ip >= 2 {
                        for back in 1..ip.min(10) {
                            let check_ip = ip - back;
                            if check_ip < code.len() {
                                if let crate::bytecode::Op::GetPropNamed(ci) = &code[check_ip] {
                                    if let Some(crate::bytecode::Constant::String(s)) =
                                        consts.get(*ci as usize)
                                    {
                                        // Show the `this` object type for method calls
                                        let this_desc = match &this_val {
                                            JsValue::Empty => "empty",
                                            JsValue::Undefined => "undefined",
                                            JsValue::Null => "null",
                                            JsValue::Number(_) => "number",
                                            JsValue::String(_) => "string",
                                            JsValue::Bool(_) => "bool",
                                            JsValue::Object(o) => {
                                                let b = o.borrow();
                                                if b.has("__nodeId") {
                                                    "DOMElement"
                                                } else if b.internal_tag.as_deref() == Some("Map") {
                                                    "Map"
                                                } else if b.internal_tag.as_deref() == Some("Set") {
                                                    "Set"
                                                } else {
                                                    "object"
                                                }
                                            }
                                            JsValue::Array(_) => "array",
                                            JsValue::Function(_) => "function",
                                            JsValue::BigInt(_) => "bigint",
                                        };
                                        context = alloc::format!(" {}.{}()", this_desc, s);
                                        break;
                                    }
                                }
                                if let crate::bytecode::Op::LoadGlobal(ci) = &code[check_ip] {
                                    if let Some(crate::bytecode::Constant::String(s)) =
                                        consts.get(*ci as usize)
                                    {
                                        context = alloc::format!(" global={}", s);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    if context.is_empty() && ip > 0 {
                        let mut ops = alloc::string::String::new();
                        let max_back = ip.min(6);
                        for back in 1..=max_back {
                            let check_ip = ip - back;
                            if !ops.is_empty() {
                                ops.push_str(" <- ");
                            }
                            match code[check_ip] {
                                crate::bytecode::Op::GetPropNamed(ci)
                                | crate::bytecode::Op::SetPropNamed(ci)
                                | crate::bytecode::Op::LoadGlobal(ci) => {
                                    if let Some(crate::bytecode::Constant::String(s)) =
                                        consts.get(ci as usize)
                                    {
                                        ops.push_str(&alloc::format!(
                                            "{:?}({})",
                                            code[check_ip],
                                            s
                                        ));
                                    } else {
                                        ops.push_str(&alloc::format!("{:?}", code[check_ip]));
                                    }
                                }
                                _ => ops.push_str(&alloc::format!("{:?}", code[check_ip])),
                            }
                        }
                        if !ops.is_empty() {
                            context = alloc::format!(" after {}", ops);
                        }
                    }
                }
                let mut stack = alloc::string::String::new();
                for (fi, frame) in self.frames.iter().rev().take(6).enumerate() {
                    let fname = frame.chunk.name.as_ref().map_or("(anon)", |n| n.as_str());
                    if fi > 0 {
                        stack.push_str(" <- ");
                    }
                    stack.push_str(fname);
                }
                // ES2023 §7.3.13: TypeError when calling a non-callable value.
                let desc = if context.is_empty() {
                    alloc::format!("{} is not a function", callee.type_of())
                } else {
                    alloc::format!("{} is not a function", crate::parser::privates::without_numbers(context.trim()))
                };
                #[cfg(feature = "host")]
                if crate::debug_flag!("LIBJS_DEBUG_NONCALLABLE") {
                    let stack_tail = self
                        .stack
                        .iter()
                        .rev()
                        .take(8)
                        .map(|value| alloc::format!("{}:{}", value.type_of(), value.to_js_string()))
                        .collect::<Vec<_>>()
                        .join(",");
                    std::eprintln!(
                        "[libjs-debug] non-callable call: {} callee_type={} frames=[{}] stack_tail=[{}]",
                        desc,
                        callee.type_of(),
                        stack,
                        stack_tail
                    );
                }
                let exc = self.make_type_error(&desc);
                self.throw_from_call(exc);
            }
        }
    }

    /// `new Constructor(args)` — creates a new object and calls constructor.
    pub fn new_object(&mut self, argc: usize) {
        if self.stack.len() < argc + 1 {
            self.stack.push(JsValue::Undefined);
            return;
        }
        let args_start = self.stack.len() - argc;
        let ctor_idx = args_start - 1;
        if self.enter_new(ctor_idx) {
            return;
        }

        let ctor = self.stack[ctor_idx].clone();
        let args: Vec<JsValue> = self.stack[args_start..].to_vec();
        self.stack.truncate(ctor_idx);

        let mut ctor_to_construct = ctor.clone();
        if !self.is_constructable_value(&ctor_to_construct) {
            let mut fallback_prop: Option<alloc::string::String> = None;
            if let Some(frame) = self.frames.last() {
                let ip = frame.ip;
                let code = &frame.chunk.code;
                let consts = &frame.chunk.constants;
                if ip >= 1 {
                    for back in 1..ip.min(10) {
                        let check_ip = ip - back;
                        if check_ip < code.len() {
                            if let crate::bytecode::Op::GetPropNamed(ci) = &code[check_ip] {
                                if let Some(crate::bytecode::Constant::String(s)) =
                                    consts.get(*ci as usize)
                                {
                                    fallback_prop = Some(s.clone().into());
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            if let Some(maybe_ctor) = self.unwrap_namespace_constructor_candidate(
                &ctor_to_construct,
                fallback_prop.as_deref(),
                4,
            ) {
                ctor_to_construct = maybe_ctor;
            }
        }

        if self.construct_with_new_target(&ctor_to_construct, &args, &ctor_to_construct) {
            return;
        }

        {
            let mut context = alloc::string::String::new();
            let mut fallback_prop: Option<alloc::string::String> = None;
            if let Some(frame) = self.frames.last() {
                let ip = frame.ip;
                let code = &frame.chunk.code;
                let consts = &frame.chunk.constants;
                if ip >= 1 {
                    for back in 1..ip.min(10) {
                        let check_ip = ip - back;
                        if check_ip < code.len() {
                            if let crate::bytecode::Op::LoadGlobal(ci) = &code[check_ip] {
                                if let Some(crate::bytecode::Constant::String(s)) =
                                    consts.get(*ci as usize)
                                {
                                    context = alloc::format!(" global={}", s);
                                    break;
                                }
                            }
                            if let crate::bytecode::Op::GetPropNamed(ci) = &code[check_ip] {
                                if let Some(crate::bytecode::Constant::String(s)) =
                                    consts.get(*ci as usize)
                                {
                                    context = alloc::format!(" prop={}", s);
                                    fallback_prop = Some(s.clone().into());
                                    break;
                                }
                            }
                        }
                    }
                }
            }

            if let Some(maybe_ctor) =
                self.unwrap_namespace_constructor_candidate(&ctor, fallback_prop.as_deref(), 4)
            {
                if self.construct_with_new_target(&maybe_ctor, &args, &maybe_ctor) {
                    self.log_engine("[libjs] recovered constructor via namespace wrapper");
                    return;
                }
            }

            let value_type = match &ctor {
                JsValue::Empty => "empty",
                JsValue::Undefined => "undefined",
                JsValue::Null => "null",
                JsValue::Bool(_) => "bool",
                JsValue::Number(_) => "number",
                JsValue::String(_) => "string",
                JsValue::Object(obj) => {
                    let b = obj.borrow();
                    let mut keys = b.keys();
                    keys.sort();
                    let preview: alloc::vec::Vec<JsStr> =
                        keys.into_iter().take(6).collect();
                    self.log_engine(&alloc::format!(
                        "[libjs] WARN: constructor target object keys={:?}{}",
                        preview,
                        context
                    ));
                    if let Some(tag) = &b.internal_tag {
                        self.log_engine(&alloc::format!(
                            "[libjs] WARN: constructor target object tag={}{}",
                            tag,
                            context
                        ));
                    }
                    "object"
                }
                JsValue::Array(_) => "array",
                JsValue::Function(_) => "function",
                JsValue::BigInt(_) => "bigint",
            };
            self.log_engine(&alloc::format!(
                "[libjs] WARN: new on non-constructor type={}{}",
                value_type,
                context
            ));
            let exc = self.make_type_error("is not a constructor");
            self.throw_from_call(exc);
            return;
        }
    }

    /// Call a JS function value directly from Rust.
    /// Handles both native and bytecode functions, including re-entrant execution.
    pub fn call_value(&mut self, callee: &JsValue, args: &[JsValue], this_val: JsValue) -> JsValue {
        self.call_value_inner(callee, args, this_val, false)
    }

    /// Upgrade an existing host object, e.g. a parser-created HTML custom
    /// element, through the ordinary constructor path with its original identity.
    /// Calling a class as a JS function still raises a TypeError.
    pub fn construct_into(&mut self, ctor: &JsValue, args: &[JsValue], receiver: JsValue) -> JsValue {
        self.call_value_inner(ctor, args, receiver, true)
    }

    fn call_value_inner(&mut self, callee: &JsValue, args: &[JsValue], this_val: JsValue, construct: bool) -> JsValue {
        // Guard against Rust-level stack overflow from re-entrant run() calls.
        // Each run() frame is large (~100KB on the Rust stack), so we limit depth.
        self.call_value_depth += 1;
        if self.call_value_depth > 50 {
            self.call_value_depth -= 1;
            let err = self.make_range_error("Maximum call stack size exceeded (re-entrant)");
            self.last_exception = Some(err);
            return JsValue::Undefined;
        }

        // Script calls and constructors use current_this as scratch storage.
        // The enclosing native call can still need its receiver after re-entry.
        let saved_receiver = self.current_this.clone();
        let saved_depth = self.frames.len();
        let stack_before = self.stack.len();
        #[cfg(target_arch = "x86_64")]
        if !construct {
            let earlier = self.last_exception.take();
            let prev_target = core::mem::replace(&mut self.run_target_depth, saved_depth);
            let ran = self.run_leaf(callee, args, &this_val);
            self.run_target_depth = prev_target;
            if self.last_exception.is_none() {
                self.last_exception = earlier;
            }
            if ran {
                return self.finish_callback(saved_receiver, saved_depth, stack_before);
            }
        }
        if !construct && self.enter_callback(callee, args, &this_val) {
            return self.finish_callback(saved_receiver, saved_depth, stack_before);
        }
        // Handlers of the script around this call must wait for the native
        // caller, also when the callee itself is native.
        let prev_target = core::mem::replace(&mut self.run_target_depth, saved_depth);
        if construct {
            self.construct_with_receiver(callee, args, callee, Some(this_val));
        } else {
            self.invoke_function(callee, args, this_val);
        }
        self.run_target_depth = prev_target;

        // Native function: result already on stack, no new frame pushed.
        if self.frames.len() <= saved_depth {
            // The Rust caller reads the exception, no script loop is left here.
            self.unwinding = false;
            self.current_this = saved_receiver;
            self.call_value_depth -= 1;
            if self.control_flow_restored {
                self.control_flow_restored = false;
                return JsValue::Empty;
            }
            let result = self.stack.pop().unwrap_or(JsValue::Undefined);
            return result;
        }

        self.finish_callback(saved_receiver, saved_depth, stack_before)
    }

    /// Ordinary script functions start as in a call from script.
    fn enter_callback(&mut self, callee: &JsValue, args: &[JsValue], this_val: &JsValue) -> bool {
        let JsValue::Function(function) = callee else { return false };
        if !matches!(&function.borrow().kind, FnKind::Bytecode(_)) {
            return false;
        }
        let base = self.stack.len();
        self.stack.push(this_val.clone());
        self.stack.push(callee.clone());
        self.stack.extend_from_slice(args);
        // The native caller may not have looked at an earlier exception yet.
        let earlier = self.last_exception.take();
        let entered = self.enter_stack_call(base + 1, true);
        self.last_exception = earlier;
        if !entered {
            self.stack.truncate(base);
        }
        entered
    }

    /// Run what `call_value` has started until its frame is gone.
    fn finish_callback(&mut self, saved_receiver: JsValue, saved_depth: usize, stack_before: usize) -> JsValue {
        let prev_target = core::mem::replace(&mut self.run_target_depth, saved_depth);
        // A calculation may already have left its result.
        let result = if core::mem::take(&mut self.unwinding) {
            JsValue::Undefined
        } else if self.frames.len() > saved_depth {
            self.run_callback()
        } else {
            self.stack.pop().unwrap_or(JsValue::Undefined)
        };
        self.run_target_depth = prev_target;
        self.current_this = saved_receiver;
        if self.frames.len() > saved_depth {
            self.frames.truncate(saved_depth);
        }
        self.call_value_depth -= 1;
        // Op::Return pushes the return value onto the stack AND returns it
        // from run(). Restore stack to pre-call depth to avoid pollution.
        // Use truncate (not pop) because run() might exit without pushing
        // (e.g. step limit, empty frames, exception).
        self.stack.truncate(stack_before);
        result
    }

    /// Construct a value directly from Rust and wait for bytecode constructors
    /// to complete before returning the constructed result.
    pub fn construct_value(
        &mut self,
        ctor: &JsValue,
        args: &[JsValue],
        new_target: &JsValue,
    ) -> Option<JsValue> {
        // Script calls and constructors use current_this as scratch storage.
        // The enclosing native call can still need its receiver after re-entry.
        let saved_receiver = self.current_this.clone();
        let saved_depth = self.frames.len();
        let stack_before = self.stack.len();

        let prev_target = core::mem::replace(&mut self.run_target_depth, saved_depth);
        let constructed = self.construct_with_new_target(ctor, args, new_target);
        self.run_target_depth = prev_target;
        if !constructed {
            self.current_this = saved_receiver;
            return None;
        }

        if self.frames.len() <= saved_depth {
            self.unwinding = false;
            self.current_this = saved_receiver;
            let result = self.stack.pop().unwrap_or(JsValue::Undefined);
            return Some(result);
        }

        self.run_target_depth = saved_depth;
        let result = self.run();
        self.run_target_depth = prev_target;
        self.current_this = saved_receiver;
        if self.frames.len() > saved_depth {
            self.frames.truncate(saved_depth);
        }
        self.stack.truncate(stack_before);
        Some(result)
    }

    /// `super(args)` — call parent constructor, forwarding new.target from the
    /// current (derived) constructor frame.  Stack: [..., SuperClass, arg1..argN]
    pub fn super_call(&mut self, argc: usize) {
        if self.frames.len() >= Self::MAX_CALL_DEPTH {
            let err = self.make_range_error("Maximum call stack size exceeded");
            self.throw_from_call(err);
            return;
        }
        if self.stack.len() < argc + 1 {
            self.stack.push(JsValue::Undefined);
            return;
        }
        let args_start = self.stack.len() - argc;
        let ctor_idx = args_start - 1;

        let mut super_ctor = self.stack[ctor_idx].clone();
        let args: Vec<JsValue> = self.stack[args_start..].to_vec();
        self.stack.truncate(ctor_idx);

        // If stack value isn't a function, try the constructor's super_class field.
        // This handles cases where the upvalue for $$super$$ was lost (e.g. timer callbacks).
        if !matches!(super_ctor, JsValue::Function(_)) {
            for f in self.frames.iter().rev() {
                if f.is_constructor {
                    if let JsValue::Function(ref ctor_fn) = f.self_ref {
                        if let Some(ref sc) = ctor_fn.borrow().super_class {
                            super_ctor = sc.clone();
                        }
                    }
                    break;
                }
            }
        }

        // Find the current new.target from the enclosing constructor frame.
        let mut new_target = JsValue::Undefined;
        for f in self.frames.iter().rev() {
            if f.is_constructor {
                new_target = f.new_target.clone();
                break;
            }
        }

        // Get `this` from the current constructor frame.
        let this_val = self
            .frames
            .last()
            .map(|f| f.this_val.clone())
            .unwrap_or(JsValue::Undefined);

        match super_ctor {
            JsValue::Function(func_rc) => {
                let kind = self.callable_kind(&func_rc);
                let captured_upvalues = func_rc.borrow().upvalues.clone();

                self.current_this = this_val.clone();
                match kind {
                    FnKind::Native(native_fn) => {
                        self.native_constructor_depth += 1;
                        let result = native_fn(self, &args);
                        self.native_constructor_depth -= 1;
                        if let Some(exc) = self.pending_exception.take() {
                            self.throw_from_call(exc);
                        } else {
                            // A constructor that returns an object of its own
                            // provides the receiver of the derived class.
                            if let JsValue::Array(array) = &result {
                                let proto = self.constructor_prototype_from_value(&new_target);
                                array.borrow_mut().prototype = proto;
                                if let Some(frame) = self.frames.last_mut() {
                                    frame.this_val = result.clone();
                                }
                                self.current_this = result.clone();
                            }
                            if let JsValue::Object(view) = &result {
                                if !matches!(&this_val, JsValue::Object(this) if Rc::ptr_eq(this, view)) {
                                    view.borrow_mut().prototype =
                                        self.constructor_prototype_from_value(&new_target);
                                    if let Some(frame) = self.frames.last_mut() {
                                        frame.this_val = result.clone();
                                    }
                                    self.current_this = result.clone();
                                }
                            }
                            self.stack.push(result);
                        }
                    }
                    FnKind::Bytecode(chunk) => {
                        let captured_with_scopes = func_rc.borrow().with_scopes.clone();
                        let locals = Vm::make_call_locals(&chunk, &args);
                        let (ip, all_args) = super::Vm::call_prologue(&chunk, &args);
                        push_frame!(self.frames, {
                            chunk: chunk,
                            ip: ip,
                            stack_base: self.stack.len(),
                            locals: locals,
                            upvalue_cells: captured_upvalues,
                            with_scopes: captured_with_scopes,
                            captured_with_scope_len: func_rc.borrow().with_scopes.len(),
                            this_val: this_val,
                            global_this: false,
                            is_constructor: true,
                            bind_super_receiver: true,
                            all_args: all_args,
                            self_ref: JsValue::Function(func_rc.clone()),
                            // new.target is forwarded from the derived constructor.
                            new_target: new_target,
                            after: Default::default(),
                        });
                    }
                }
            }
            ref proxy if super::native_proxy::is_proxy(proxy) => {
                if let Some(result) = self.construct_value(proxy, &args, &new_target) {
                    if let Some(frame) = self.frames.last_mut() {
                        frame.this_val = result.clone();
                    }
                    self.current_this = result.clone();
                    self.stack.push(result);
                } else if let Some(exc) = self.pending_exception.take().or_else(|| self.last_exception.take()) {
                    self.throw_from_call(exc);
                }
            }
            JsValue::Null => {
                let exc = self.make_type_error("Super constructor null is not a constructor");
                self.throw_from_call(exc);
            }
            _ => {
                let mut stack_info = alloc::string::String::new();
                for (fi, frame) in self.frames.iter().rev().take(6).enumerate() {
                    let fname = frame.chunk.name.as_ref().map_or("(anon)", |n| n.as_str());
                    if fi > 0 {
                        stack_info.push_str(" <- ");
                    }
                    stack_info.push_str(fname);
                }
                let super_type = match &super_ctor {
                    JsValue::Undefined => "undefined",
                    JsValue::Object(_) => "object",
                    JsValue::String(_) => "string",
                    JsValue::Number(_) => "number",
                    JsValue::Bool(_) => "bool",
                    _ => "other",
                };
                self.log_engine(&alloc::format!(
                    "[libjs] WARN: super() called on non-function (got {}) [{}]",
                    super_type,
                    stack_info
                ));
                self.stack.push(JsValue::Undefined);
            }
        }
    }

    /// `left instanceof right` — walks the left-hand prototype chain and
    /// compares it against `right.prototype`.
    pub(crate) fn enter_try(&mut self, stack_depth: usize, catch_ip: usize) {
        self.try_handlers.push(super::TryHandler { catch_ip, stack_depth, frame_depth: self.frames.len() });
    }

    pub(crate) fn leave_try(&mut self) {
        self.try_handlers.pop();
    }

    pub fn instance_of(&mut self, left: &JsValue, right: &JsValue) -> bool {
        if let JsValue::Function(bound) = right {
            if let Some(target) = bound.borrow().bound_target.clone() {
                return self.instance_of(left, &JsValue::Function(target));
            }
        }
        if let Some(target) = super::native_proxy::proxy_target(right) {
            return self.instance_of(left, &target);
        }
        let target_proto = match right {
            JsValue::Function(func) => {
                let f = func.borrow();
                if let Some(proto_val) = f.own_props.get("prototype") {
                    match proto_val {
                        JsValue::Object(proto_obj) => Some(proto_obj.clone()),
                        JsValue::Array(_) | JsValue::Function(_) => f.prototype.clone(),
                        _ => Some(self.object_proto.clone()),
                    }
                } else {
                    f.prototype.clone()
                }
            }
            _ => None,
        };
        let Some(target_proto) = target_proto else {
            return false;
        };

        let mut current_proto = match left {
            JsValue::Object(obj) => obj.borrow().prototype.clone(),
            JsValue::Array(arr) => match super::native_array::array_effective_proto_value(self, &arr.borrow()) {
                JsValue::Object(proto) => Some(proto),
                _ => None,
            },
            JsValue::Function(_) => Some(self.function_proto.clone()),
            _ => None,
        };

        if super::native_proxy::is_proxy(left) {
            current_proto = match super::native_proxy::proxy_get_prototype_of(self, left) {
                Some(JsValue::Object(proto)) => Some(proto),
                _ => None,
            };
        }

        while let Some(proto) = current_proto {
            if Rc::ptr_eq(&proto, &target_proto) {
                return true;
            }
            current_proto = proto.borrow().prototype.clone();
        }

        match super::native_object::foreign_prototype(self, left) {
            Some(foreign) => {
                matches!(&foreign, JsValue::Object(proto) if Rc::ptr_eq(proto, &target_proto))
                    || self.instance_of(&foreign, right)
            }
            None => false,
        }
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn super_binds_a_replacement_receiver_only_on_success() {
    let mut engine = crate::JsEngine::new();
    let result = engine.eval(r#"
        const replacement = {};
        class Base {
            constructor(obj) {
                if (obj === null) throw 17;
                return obj;
            }
        }
        class Forward extends Base {}
        class Derived extends Forward {
            constructor(obj) {
                const returned = super(obj);
                this.same = returned === this;
                new Base({});
                this.initialized = true;
            }
        }
        const value = new Derived(replacement);
        const ordinary = new Derived(undefined);
        let caught = false;
        try { new Derived(null); } catch (e) { caught = e === 17; }
        [value === replacement, value.same, value.initialized,
         ordinary instanceof Derived, ordinary.initialized, caught].join(',');
    "#);
    assert_eq!(result.to_js_string(), "true,true,true,true,true,true");
}
