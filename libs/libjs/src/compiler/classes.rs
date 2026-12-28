//! Classes.
use super::*;

impl Compiler {
    /// `this.<key> = <value>` for a class field.
    pub(super) fn field_initializer(key: &PropKey, computed: Option<&String>, value: Expr) -> Stmt {
        let (op, index) = match key {
            PropKey::Ident(name) | PropKey::String(name) if name.starts_with('#') => {
                (AssignOp::Assign, Expr::String(Self::mangle_private_name(name)))
            }
            PropKey::Ident(name) | PropKey::String(name) => (AssignOp::Define, Expr::String(name.clone())),
            PropKey::Number(number) => (AssignOp::Define, Expr::Number(*number)),
            PropKey::Computed(_) => {
                let slot = computed.cloned().unwrap_or_else(|| String::from("__missing_class_key__"));
                (AssignOp::Define, Expr::Ident(slot))
            }
        };
        Stmt::Expr(Expr::Assign {
            op,
            left: Box::new(Expr::Index { object: Box::new(Expr::This), index: Box::new(index) }),
            right: Box::new(value),
        })
    }

    pub(super) fn compile_class(
        &mut self,
        name: Option<&String>,
        super_class: Option<&Expr>,
        body: &[ClassMember],
        bind_class_name: bool,
    ) {
        let class_source = core::mem::take(&mut self.pending_source);
        // Each evaluation must capture fresh cells for its hidden bindings.
        // Another class, or unrelated code in a later block, may reuse the
        // physical slots once the class body has been evaluated.
        // A nested class must release its hidden super binding before
        // compiling the rest of the surrounding method.
        // A class declaration and a named class expression both have an
        // inner name binding. The constructor and static initializers must
        // capture that same binding before the outer declaration is assigned.
        // It is not yet usable in the heritage and in computed names.
        let class_name_slot = name.filter(|_| bind_class_name).map(|n| {
            self.begin_scope();
            let slot = self.scope_mut().add_local_with_flags(n.clone(), false, true);
            // An earlier block may have captured the same slot.
            self.emit(Op::ResetLocal(slot));
            slot
        });
        self.begin_scope();
        let mut class_bindings = Vec::new();
        // Step 0: If there's a super class, evaluate it and stash it in a local named
        // "$$super$$" so that constructor/method closures can capture it as an upvalue
        // and emit correct `super()` / `super.method()` calls.
        let super_local: Option<u16> = if let Some(super_expr) = super_class {
            self.compile_expr(super_expr); // → [SuperClass]
            let slot = self.scope_mut().add_local(String::from("$$super$$"));
            class_bindings.push(slot);
            self.emit(Op::ResetLocal(slot));
            self.emit(Op::StoreLocal(slot)); // peek — leaves [SuperClass] on stack
            self.emit(Op::Pop); // → []
            Some(slot)
        } else {
            if class_source.text().map_or(true, |text| text.contains("super")) {
                class_bindings.push(self.emit_no_parent());
            }
            None
        };

        // Step 1: Evaluate all computed member names once, in class element order.
        // These locals are then captured by the constructor / method definitions
        // so instance fields do not re-evaluate their computed key per instance.
        let mut computed_key_locals: Vec<Option<String>> = vec![None; body.len()];
        for (member_idx, member) in body.iter().enumerate() {
            if let PropKey::Computed(expr) = &member.key {
                self.compile_expr(expr);
                self.emit(Op::ToPropertyKey);
                let local_name = alloc::format!("__class_key_{}", member_idx);
                let slot = self.scope_mut().add_local(local_name.as_str().into());
                class_bindings.push(slot);
                self.emit(Op::ResetLocal(slot));
                self.emit(Op::StoreLocal(slot));
                self.emit(Op::Pop);
                computed_key_locals[member_idx] = Some(local_name.into());
            }
        }

        let enclosing_static = core::mem::replace(&mut self.super_base, SuperBase::Instance);
        // Step 2: Collect instance properties (public + private fields).
        // These need to be initialized in the constructor on `this`, NOT on prototype.
        let mut instance_inits: Vec<Stmt> = Vec::new();
        for (member_idx, member) in body.iter().enumerate() {
            if member.is_static {
                continue;
            }
            if let ClassMemberKind::Property { ref value } = member.kind {
                let value = value.clone().unwrap_or(Expr::Undefined);
                let key = computed_key_locals[member_idx].as_ref();
                instance_inits.push(Self::field_initializer(&member.key, key, value));
            }
        }
        if !instance_inits.is_empty() {
            instance_inits = vec![Stmt::Fields(instance_inits)];
        }

        // Step 3: compile the constructor (or a default one), with instance field
        // initializers prepended to the body.
        let ctor = body
            .iter()
            .find(|m| matches!(m.kind, ClassMemberKind::Constructor { .. }));
        self.pending_source = class_source;
        if let Some(ctor_member) = ctor {
            if let ClassMemberKind::Constructor {
                ref params,
                ref body,
            } = ctor_member.kind
            {
                let mut full_body = Vec::new();
                if super_class.is_some() {
                    self.fields_of_next = instance_inits.pop().map(Rc::new);
                } else {
                    full_body = instance_inits;
                }
                full_body.extend(body.iter().cloned());
                self.compile_function(name, params, &full_body, false);
                self.mark_last_function_as_class_constructor();
            }
        } else {
            if super_class.is_some() {
                let default_body = [Stmt::Expr(Expr::Call {
                    callee: Box::new(Expr::Ident(String::from("super"))),
                    arguments: vec![Expr::Spread(Box::new(Expr::Ident(String::from("args"))))],
                })];
                self.fields_of_next = instance_inits.pop().map(Rc::new);
                let params = vec![Param {
                    pattern: Pattern::Ident(String::from("args")),
                    default: None,
                    is_rest: true,
                }];
                self.compile_function(name, &params, &default_body, false);
            } else if instance_inits.is_empty() {
                self.compile_function(name, &[], &[], false);
            } else {
                self.compile_function(name, &[], &instance_inits, false);
            }
            self.mark_last_function_as_class_constructor();
        }
        // Stack: [..., Constructor]

        // Step 4: if there's a super class, set up the prototype chain.
        if let Some(super_slot) = super_local {
            // Store super class directly on the constructor function
            // Stack: [..., Constructor]
            self.emit(Op::Dup); // [..., Ctor, Ctor]
            self.emit(Op::LoadLocal(super_slot)); // [..., Ctor, Ctor, SuperClass]
            self.emit(Op::SetSuperClass); // [..., Ctor, Ctor]  (pops SuperClass, sets ctor.super_class)
            self.emit(Op::Pop); // [..., Ctor]

            // Set up prototype chain
            self.emit(Op::Dup);
            let proto_idx = self.add_const(Constant::String(String::from("prototype").into()));
            self.emit(Op::GetPropNamed(proto_idx)); // [..., Constructor, Constructor.prototype]
            self.emit(Op::LoadLocal(super_slot)); // [..., Constructor, Constructor.prototype, SuperClass]
            // `extends null` means a prototype without a prototype.
            let none = self.emit(Op::JumpIfNullish(0));
            let proto_idx2 = self.add_const(Constant::String(String::from("prototype").into()));
            self.emit(Op::GetPropNamed(proto_idx2)); // [..., Constructor, Constructor.prototype, SuperClass.prototype]
            self.patch_jump(none);
                                                     // Set Constructor.prototype.__proto__ = SuperClass.prototype
            let proto_key_idx = self.add_const(Constant::String(String::from("__proto__").into()));
            self.emit(Op::SetPropNamed(proto_key_idx)); // [..., Constructor, SuperClass.prototype]
            self.emit(Op::Pop); // [..., Constructor]
        }

        if let Some(slot) = class_name_slot {
            self.emit(Op::Dup);
            self.emit(Op::InitLocal(slot));
            self.emit(Op::Pop);
        }

        // Step 5: add instance methods and static members to Constructor/prototype.
        // Static fields and blocks run last, in order, once all methods exist.
        let runs = |member: &ClassMember| {
            member.is_static && matches!(member.kind, ClassMemberKind::Property { .. } | ClassMemberKind::StaticBlock { .. })
        };
        let members = body.iter().enumerate();
        for (member_idx, member) in members.clone().filter(|m| !runs(m.1)).chain(members.filter(|m| runs(m.1))) {
            if matches!(member.kind, ClassMemberKind::Constructor { .. }) {
                continue;
            }
            self.super_base = if member.is_static { SuperBase::Static } else { SuperBase::Instance };
            self.pending_source = member.source.clone();
            // Static blocks have independent variable scopes and execute
            // with the constructor as their receiver.
            if let ClassMemberKind::StaticBlock { ref body } = member.kind {
                self.emit(Op::Dup);
                self.compile_function(None, &[], body, false);
                self.emit(Op::CallMethod(0));
                self.emit(Op::Pop);
                continue;
            }
            // Skip non-static properties — they are initialized in the constructor.
            if !member.is_static {
                if let ClassMemberKind::Property { .. } = member.kind {
                    continue;
                }
            }
            // Resolve the member key: named keys get a string, computed keys
            // are evaluated at runtime via SetProp.
            let key_name = match &member.key {
                PropKey::Ident(s) | PropKey::String(s) => {
                    if s.starts_with('#') {
                        Some(Self::mangle_private_name(s))
                    } else {
                        Some(s.clone())
                    }
                }
                PropKey::Number(n) => {
                    let mut s = alloc::format!("{}", n);
                    // Strip trailing ".0" for integer numbers (e.g. 10.0 → "10")
                    if s.ends_with(".0") {
                        s.truncate(s.len() - 2);
                    }
                    Some(s.into())
                }
                PropKey::Computed(_) => None,
            };
            // Helper: for computed keys, push the computed key expression onto
            // the stack BEFORE pushing the value.  SetProp expects [obj, key, val].
            // For named keys, we push key after value via SetPropNamed(idx).
            let is_computed = matches!(member.key, PropKey::Computed(_));
            let fn_name = key_name.clone().unwrap_or_else(|| String::new());
            // What `name` says.
            let shown_name: String = match &member.key {
                PropKey::Ident(s) if s.starts_with('#') => crate::parser::privates::written(s).into(),
                _ => fn_name.clone(),
            };
            if member.is_static {
                // Static methods/properties/accessors: set directly on Constructor.
                match &member.kind {
                    ClassMemberKind::Method {
                        params,
                        body,
                        is_generator,
                        is_async,
                    } => {
                        self.emit(Op::Dup); // [Ctor, Ctor]
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        }
                        self.compile_function_gen(
                            Some(&shown_name),
                            params,
                            body,
                            *is_async,
                            *is_generator,
                        );
                        if is_computed {
                            self.emit(Op::NameFunction(0));
                            self.emit(Op::SetProp);
                        } else {
                            let ki = self.add_const(Constant::String(fn_name.clone().into()));
                            self.emit(Op::DefineMethod(ki));
                        }
                        self.emit(Op::Pop);
                    }
                    ClassMemberKind::Property { value: Some(value) }
                        if !matches!(value, Expr::Number(_) | Expr::String(_) | Expr::Bool(_) | Expr::Null | Expr::Undefined) =>
                    {
                        // The class is `this` in the initializer.
                        let key = computed_key_locals[member_idx].as_ref();
                        let body = [Self::field_initializer(&member.key, key, value.clone())];
                        self.emit(Op::Dup);
                        self.compile_function(None, &[], &body, false);
                        self.emit(Op::CallMethod(0));
                        self.emit(Op::Pop);
                    }
                    ClassMemberKind::Property { value } => {
                        self.emit(Op::Dup);
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        } else {
                            self.compile_expr(&Expr::String(fn_name.clone()));
                        }
                        self.compile_expr(value.as_ref().unwrap_or(&Expr::Undefined));
                        let private = matches!(&member.key, PropKey::Ident(s) | PropKey::String(s) if s.starts_with('#'));
                        self.emit(if private { Op::SetProp } else { Op::DefineField });
                        self.emit(Op::Pop);
                    }
                    ClassMemberKind::Getter { body } => {
                        self.emit(Op::Dup);
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        }
                        let getter_name = alloc::format!("get {}", shown_name);
                        self.compile_function(Some(&getter_name.into()), &[], body, false);
                        if is_computed {
                            self.emit(Op::NameFunction(1));
                            self.emit(Op::DefineGetterComputed);
                        } else if let Some(ref kn) = key_name {
                            let ki = self.add_const(Constant::String(kn.clone().into()));
                            self.emit(Op::DefineGetter(ki));
                        }
                        self.emit(Op::Pop);
                    }
                    ClassMemberKind::Setter { params, body } => {
                        self.emit(Op::Dup);
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        }
                        let setter_name = alloc::format!("set {}", shown_name);
                        self.compile_function(Some(&setter_name.into()), params, body, false);
                        if is_computed {
                            self.emit(Op::NameFunction(2));
                            self.emit(Op::DefineSetterComputed);
                        } else if let Some(ref kn) = key_name {
                            let ki = self.add_const(Constant::String(kn.clone().into()));
                            self.emit(Op::DefineSetter(ki));
                        }
                        self.emit(Op::Pop);
                    }
                    _ => {}
                }
            } else {
                // Instance methods/accessors: set on Constructor.prototype.
                match &member.kind {
                    ClassMemberKind::Method {
                        params,
                        body,
                        is_generator,
                        is_async,
                    } => {
                        self.emit(Op::Dup);
                        let proto_idx = self.add_const(Constant::String(String::from("prototype").into()));
                        self.emit(Op::GetPropNamed(proto_idx));
                        // Stack: [..., Constructor, Constructor.prototype]
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        }
                        self.compile_function_gen(
                            Some(&shown_name),
                            params,
                            body,
                            *is_async,
                            *is_generator,
                        );
                        if is_computed {
                            self.emit(Op::NameFunction(0));
                            self.emit(Op::SetProp); // TODO: non-enum for computed methods
                        } else {
                            let ki = self.add_const(Constant::String(fn_name.clone().into()));
                            self.emit(Op::DefineMethod(ki));
                        }
                        self.emit(Op::Pop);
                    }
                    ClassMemberKind::Getter { body } => {
                        self.emit(Op::Dup);
                        let proto_idx = self.add_const(Constant::String(String::from("prototype").into()));
                        self.emit(Op::GetPropNamed(proto_idx));
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        }
                        let getter_name = alloc::format!("get {}", shown_name);
                        self.compile_function(Some(&getter_name.into()), &[], body, false);
                        if is_computed {
                            self.emit(Op::NameFunction(1));
                            self.emit(Op::DefineGetterComputed);
                        } else if let Some(ref kn) = key_name {
                            let ki = self.add_const(Constant::String(kn.clone().into()));
                            self.emit(Op::DefineGetter(ki));
                        }
                        self.emit(Op::Pop);
                    }
                    ClassMemberKind::Setter { params, body } => {
                        self.emit(Op::Dup);
                        let proto_idx = self.add_const(Constant::String(String::from("prototype").into()));
                        self.emit(Op::GetPropNamed(proto_idx));
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        }
                        let setter_name = alloc::format!("set {}", shown_name);
                        self.compile_function(Some(&setter_name.into()), params, body, false);
                        if is_computed {
                            self.emit(Op::NameFunction(2));
                            self.emit(Op::DefineSetterComputed);
                        } else if let Some(ref kn) = key_name {
                            let ki = self.add_const(Constant::String(kn.clone().into()));
                            self.emit(Op::DefineSetter(ki));
                        }
                        self.emit(Op::Pop);
                    }
                    _ => {}
                }
            }
        }
        // Stack: [..., Constructor]
        for slot in class_bindings {
            self.emit(Op::ResetLocal(slot));
        }
        self.end_scope();
        if let Some(slot) = class_name_slot {
            // A later declaration may reuse this local slot. Preserve the
            // captured binding for methods on this specific constructor.
            self.emit(Op::CloneLocal(slot));
            self.end_scope();
        }
        self.super_base = enclosing_static;
    }
}
