//! Expressions.
use super::*;

impl Compiler {
    /// Compile an expression, inferring a name for anonymous functions/arrows/classes.
    /// ES2023 §14.1.20 — function name inference from variable or property assignment.
    pub(super) fn compile_expr_with_name(&mut self, expr: &Expr, inferred_name: &str) {
        match expr {
            Expr::FunctionExpr {
                name: None,
                params,
                body,
                is_async,
                is_generator,
                source,
            } => {
                let n = String::from(inferred_name);
                self.pending_source = source.clone();
                self.compile_function_gen(Some(&n), params, body, *is_async, *is_generator);
            }
            Expr::Arrow {
                params,
                body,
                is_async,
                source,
            } => {
                let n = String::from(inferred_name);
                self.pending_source = source.clone();
                match body {
                    ArrowBody::Block(stmts) => {
                        self.compile_function_impl(
                            Some(&n),
                            params,
                            stmts,
                            *is_async,
                            false,
                            false,
                            true,
                        );
                    }
                    ArrowBody::Expr(e) => {
                        let return_stmt = Stmt::Return(Some(e.as_ref().clone()));
                        self.compile_function_impl(
                            Some(&n),
                            params,
                            &[return_stmt],
                            *is_async,
                            false,
                            false,
                            true,
                        );
                    }
                }
            }
            Expr::ClassExpr {
                name: None,
                super_class,
                body,
                source,
            } => {
                let n = String::from(inferred_name);
                self.pending_source = source.clone();
                self.compile_class(Some(&n), super_class.as_deref(), body, false);
            }
            _ => {
                self.compile_expr(expr);
            }
        }
    }

    pub(super) fn compile_expr(&mut self, expr: &Expr) {
        if Self::is_optional_chain(expr) {
            return self.compile_chain(expr);
        }
        match expr {
            Expr::Number(n) => {
                let ci = self.add_const(Constant::Number(*n));
                self.emit(Op::LoadConst(ci));
            }
            Expr::BigIntLit(s) => {
                let ci = self.add_const(Constant::BigInt(s.clone()));
                self.emit(Op::LoadConst(ci));
            }
            Expr::String(s) => {
                let ci = self.add_const(Constant::String(s.clone().into()));
                self.emit(Op::LoadConst(ci));
            }
            Expr::Template { texts, expressions } => {
                let mut texts = texts.iter();
                let first = self.add_const(Constant::String(texts.next().cloned().unwrap_or_default().into()));
                self.emit(Op::LoadConst(first));
                for (inner, text) in expressions.iter().zip(texts) {
                    self.compile_expr(inner);
                    self.emit(Op::ToText);
                    self.emit(Op::Add);
                    if !text.is_empty() {
                        let text = self.add_const(Constant::String(text.clone().into()));
                        self.emit(Op::LoadConst(text));
                        self.emit(Op::Add);
                    }
                }
            }
            Expr::Bool(true) => {
                self.emit(Op::LoadTrue);
            }
            Expr::Bool(false) => {
                self.emit(Op::LoadFalse);
            }
            Expr::Null => {
                self.emit(Op::LoadNull);
            }
            Expr::Undefined => {
                self.emit(Op::LoadUndefined);
            }
            Expr::This => {
                self.emit(Op::LoadThis);
            }
            Expr::Ident(name) => {
                let name = name.clone();
                self.emit_load_name(&name);
            }
            Expr::Array(elements) => {
                let has_spread = elements.iter().any(|e| matches!(e, Some(Expr::Spread(_))));
                if has_spread {
                    // Build incrementally: start with empty array, then push/spread each element.
                    // Spread/ArrayPush use pop-modify-push semantics: no Dup needed.
                    self.emit(Op::NewArray(0));
                    for elem in elements {
                        if let Some(Expr::Spread(inner)) = elem {
                            self.compile_expr(inner);
                            self.emit(Op::Spread);
                        } else if let Some(e) = elem {
                            self.compile_expr(e);
                            self.emit(Op::ArrayPush);
                        } else {
                            self.emit(Op::LoadEmpty);
                            self.emit(Op::ArrayPush);
                        }
                    }
                } else {
                    for elem in elements {
                        if let Some(e) = elem {
                            self.compile_expr(e);
                        } else {
                            self.emit(Op::LoadEmpty);
                        }
                    }
                    self.emit(Op::NewArray(elements.len() as u32));
                }
            }
            Expr::Object(props) => {
                let home = props.iter().any(|prop| prop.uses_super).then(|| self.begin_home());
                let done = if home.is_some() { 0 } else { self.compile_plain_properties(props) };
                for prop in &props[done..] {
                    if let Some(home) = &home {
                        self.enter_property(home, prop.uses_super);
                    }
                    // Spread property: { ...source }
                    if let PropKey::Ident(k) = &prop.key {
                        if k == "..." {
                            self.compile_expr(&prop.value); // [obj, source]
                            self.emit(Op::ObjectSpread); // [obj]  (copies source → obj, peeks target)
                            continue;
                        }
                    }

                    // Getter/Setter: { get prop() { }, set prop(v) { } }
                    if prop.kind == PropKind::Get || prop.kind == PropKind::Set {
                        match &prop.key {
                            PropKey::Ident(name) | PropKey::String(name) => {
                                self.emit(Op::Dup); // [obj, obj]
                                let accessor_name = if prop.kind == PropKind::Get {
                                    alloc::format!("get {}", name)
                                } else {
                                    alloc::format!("set {}", name)
                                };
                                self.compile_expr_with_name(&prop.value, &accessor_name); // [obj, obj, fn]
                                let ci = self.add_const(Constant::String(name.clone().into()));
                                if prop.kind == PropKind::Get {
                                    self.emit(Op::DefineGetter(ci));
                                } else {
                                    self.emit(Op::DefineSetter(ci));
                                }
                                self.emit(Op::Pop); // [obj]
                            }
                            PropKey::Number(n) => {
                                self.emit(Op::Dup); // [obj, obj]
                                let key_ci = self.add_const(Constant::Number(*n));
                                self.emit(Op::LoadConst(key_ci)); // [obj, obj, key]
                                let key_name = if *n == (*n as i64) as f64 {
                                    alloc::format!("{}", *n as i64)
                                } else {
                                    alloc::format!("{}", n)
                                };
                                let accessor_name = if prop.kind == PropKind::Get {
                                    alloc::format!("get {}", key_name)
                                } else {
                                    alloc::format!("set {}", key_name)
                                };
                                self.compile_expr_with_name(&prop.value, &accessor_name); // [obj, obj, key, fn]
                                if prop.kind == PropKind::Get {
                                    self.emit(Op::DefineGetterComputed);
                                } else {
                                    self.emit(Op::DefineSetterComputed);
                                }
                                self.emit(Op::Pop); // [obj]
                            }
                            PropKey::Computed(key) => {
                                self.emit(Op::Dup); // [obj, obj]
                                self.compile_expr(key); // [obj, obj, key]
                                self.emit(Op::ToPropertyKey);
                                self.compile_expr(&prop.value); // [obj, obj, key, fn]
                                self.emit(Op::NameFunction(if prop.kind == PropKind::Get { 1 } else { 2 }));
                                if prop.kind == PropKind::Get {
                                    self.emit(Op::DefineGetterComputed);
                                } else {
                                    self.emit(Op::DefineSetterComputed);
                                }
                                self.emit(Op::Pop); // [obj]
                            }
                        }
                        continue;
                    }

                    match &prop.key {
                        // A quoted CSS selector such as "#header" is an ordinary
                        // string. Use the same public write as a computed key.
                        PropKey::String(name) if name.starts_with('#') => {
                            self.emit(Op::Dup);
                            let key = self.add_const(Constant::String(name.clone().into()));
                            self.emit(Op::LoadConst(key));
                            self.compile_expr_with_name(&prop.value, name);
                            self.emit(Op::SetProp);
                            self.emit(Op::Pop);
                        }
                        PropKey::Ident(name) | PropKey::String(name) => {
                            self.emit(Op::Dup); // [obj, obj]
                            self.compile_expr_with_name(&prop.value, name); // [obj, obj, val]
                            let ci = self.add_const(Constant::String(name.clone().into()));
                            self.emit(Op::SetPropNamed(ci)); // [obj, val]
                            self.emit(Op::Pop); // [obj]
                        }
                        PropKey::Number(n) => {
                            // [obj] → [obj, obj] → [obj, obj, key] → [obj, obj, key, val] → [obj, val] → [obj]
                            self.emit(Op::Dup);
                            let key_ci = self.add_const(Constant::Number(*n));
                            self.emit(Op::LoadConst(key_ci));
                            self.compile_expr_with_name(&prop.value, &crate::JsValue::Number(*n).to_js_string());
                            self.emit(Op::SetProp);
                            self.emit(Op::Pop);
                        }
                        PropKey::Computed(key) => {
                            // [obj] → [obj, obj] → [obj, obj, key] → [obj, obj, key, val] → [obj, val] → [obj]
                            self.emit(Op::Dup);
                            self.compile_expr(key);
                            self.emit(Op::ToPropertyKey);
                            self.compile_expr(&prop.value);
                            if matches!(
                                &prop.value,
                                Expr::FunctionExpr { name: None, .. } | Expr::Arrow { .. } | Expr::ClassExpr { name: None, .. }
                            ) {
                                self.emit(Op::NameFunction(0));
                            }
                            self.emit(Op::SetProp);
                            self.emit(Op::Pop);
                        }
                    }
                }
                if let Some(home) = home {
                    self.end_home(home);
                }
            }
            Expr::Member {
                object, property, ..
            } => {
                if matches!(object.as_ref(), Expr::Ident(n) if n == "super") {
                    self.emit_super_base();
                    let ci = self.add_const(Constant::String(property.clone().into()));
                    self.emit(Op::LoadConst(ci));
                    self.emit(Op::GetSuperProp);
                } else {
                    self.compile_expr(object);
                    let ci = self.add_const(Constant::String(property.clone().into()));
                    self.emit(Op::GetPropNamed(ci));
                }
            }
            Expr::Index { object, index } => {
                if matches!(object.as_ref(), Expr::Ident(n) if n == "super") {
                    self.emit_super_base();
                    self.compile_expr(index);
                    self.emit(Op::GetSuperProp);
                } else {
                    self.compile_expr(object);
                    self.compile_expr(index);
                    self.emit(Op::GetProp);
                }
            }
            Expr::Call { callee, arguments } => {
                // Check for super() and super.method() before other patterns.
                match callee.as_ref() {
                    Expr::Ident(name) if name == "super" => {
                        // super(args) — call parent constructor with current `this`.
                        self.emit_load_name("$$super$$");
                        if Self::args_have_spread(arguments) {
                            // super(...args) — spread arguments into array, then SuperCallSpread.
                            // Stack layout: [..., SuperClass, args_array]
                            self.compile_args_as_array(arguments);
                            self.emit(Op::SuperCallSpread);
                        } else {
                            // Stack layout: [..., SuperClass, arg1..argN]
                            for arg in arguments {
                                self.compile_expr(arg);
                            }
                            self.emit(Op::SuperCall(arguments.len() as u8));
                        }
                        // The object exists from here on, whatever branch this is.
                        if let Some(fields) = self.fields.clone() {
                            self.compile_stmt(&fields);
                        }
                    }
                    Expr::Member { object, .. } | Expr::Index { object, .. }
                        if matches!(object.as_ref(), Expr::Ident(n) if n == "super") =>
                    {
                        // Resolve the method on the parent prototype, but call
                        // it on the derived instance. Compute the key only once.
                        self.emit(Op::LoadThis);
                        self.compile_expr(callee);
                        if Self::args_have_spread(arguments) {
                            self.compile_args_as_array(arguments);
                            self.emit(Op::CallMethodSpread);
                        } else {
                            for arg in arguments {
                                self.compile_expr(arg);
                            }
                            self.emit(Op::CallMethod(arguments.len() as u8));
                        }
                    }
                    Expr::Member {
                        object, property, ..
                    } => {
                        // Stack: [..., this_obj, method_fn, arg1, ..., argN]
                        self.compile_expr(object); // push this
                        let ci = self.add_const(Constant::String(property.clone().into()));
                        self.emit(Op::Dup); // dup for GetPropNamed
                        self.emit(Op::GetPropNamed(ci)); // pop dup, push method
                        if Self::args_have_spread(arguments) {
                            self.compile_args_as_array(arguments);
                            self.emit(Op::CallMethodSpread);
                        } else {
                            for arg in arguments {
                                self.compile_expr(arg);
                            }
                            self.emit(Op::CallMethod(arguments.len() as u8));
                        }
                    }
                    Expr::Index { object, index } => {
                        // Computed method call: obj[expr](args)
                        self.compile_expr(object);
                        self.emit(Op::Dup);
                        self.compile_expr(index);
                        self.emit(Op::GetProp);
                        if Self::args_have_spread(arguments) {
                            self.compile_args_as_array(arguments);
                            self.emit(Op::CallMethodSpread);
                        } else {
                            for arg in arguments {
                                self.compile_expr(arg);
                            }
                            self.emit(Op::CallMethod(arguments.len() as u8));
                        }
                    }
                    Expr::Ident(name)
                        if self.with_depth > 0 && name != "super" && !self.declared_inside_with(name) =>
                    {
                        // A function found on the object is called on it.
                        let ci = self.add_const(Constant::String(name.to_string().into()));
                        let hint = self.local_hint(name);
                        self.emit(Op::LoadNameThis(ci, hint));
                        self.compile_expr(callee);
                        if Self::args_have_spread(arguments) {
                            self.compile_args_as_array(arguments);
                            self.emit(Op::CallMethodSpread);
                        } else {
                            for arg in arguments {
                                self.compile_expr(arg);
                            }
                            self.emit(Op::CallMethod(arguments.len() as u8));
                        }
                    }
                    Expr::Ident(name)
                        if self.is_direct_eval(name) && !Self::args_have_spread(arguments) && arguments.len() < 250 =>
                    {
                        self.emit_direct_eval(callee, arguments);
                    }
                    _ => {
                        self.compile_expr(callee);
                        if Self::args_have_spread(arguments) {
                            self.compile_args_as_array(arguments);
                            self.emit(Op::CallSpread);
                        } else {
                            for arg in arguments {
                                self.compile_expr(arg);
                            }
                            self.emit(Op::Call(arguments.len() as u8));
                        }
                    }
                }
            }
            Expr::New { callee, arguments } => {
                self.compile_expr(callee);
                if Self::args_have_spread(arguments) {
                    // Build the argument list as an array (which iterates any
                    // spread expressions via the Symbol.iterator protocol),
                    // then call Op::NewSpread to construct.
                    self.compile_args_as_array(arguments);
                    self.emit(Op::NewSpread);
                } else {
                    for arg in arguments {
                        self.compile_expr(arg);
                    }
                    self.emit(Op::New(arguments.len() as u8));
                }
            }
            Expr::Unary { op, argument, .. } => {
                self.compile_expr(argument);
                match op {
                    UnaryOp::Neg => {
                        self.emit(Op::Neg);
                    }
                    UnaryOp::Pos => {
                        self.emit(Op::Pos);
                    }
                    UnaryOp::Not => {
                        self.emit(Op::Not);
                    }
                    UnaryOp::BitNot => {
                        self.emit(Op::BitNot);
                    }
                    UnaryOp::Typeof => {
                        self.emit(Op::Typeof);
                    }
                    UnaryOp::Void => {
                        self.emit(Op::Void);
                    }
                    UnaryOp::Delete => {
                        self.emit(Op::Pop);
                        self.emit(Op::LoadTrue);
                    }
                }
            }
            Expr::Update {
                op,
                argument,
                prefix,
            } => {
                self.compile_update(op, argument, *prefix);
            }
            Expr::Binary { op, left, right } => {
                self.compile_expr(left);
                self.compile_expr(right);
                match op {
                    BinaryOp::Add => {
                        self.emit(Op::Add);
                    }
                    BinaryOp::Sub => {
                        self.emit(Op::Sub);
                    }
                    BinaryOp::Mul => {
                        self.emit(Op::Mul);
                    }
                    BinaryOp::Div => {
                        self.emit(Op::Div);
                    }
                    BinaryOp::Mod => {
                        self.emit(Op::Mod);
                    }
                    BinaryOp::Exp => {
                        self.emit(Op::Exp);
                    }
                    BinaryOp::Eq => {
                        self.emit(Op::Eq);
                    }
                    BinaryOp::Ne => {
                        self.emit(Op::Ne);
                    }
                    BinaryOp::StrictEq => {
                        self.emit(Op::StrictEq);
                    }
                    BinaryOp::StrictNe => {
                        self.emit(Op::StrictNe);
                    }
                    BinaryOp::Lt => {
                        self.emit(Op::Lt);
                    }
                    BinaryOp::Le => {
                        self.emit(Op::Le);
                    }
                    BinaryOp::Gt => {
                        self.emit(Op::Gt);
                    }
                    BinaryOp::Ge => {
                        self.emit(Op::Ge);
                    }
                    BinaryOp::BitAnd => {
                        self.emit(Op::BitAnd);
                    }
                    BinaryOp::BitOr => {
                        self.emit(Op::BitOr);
                    }
                    BinaryOp::BitXor => {
                        self.emit(Op::BitXor);
                    }
                    BinaryOp::Shl => {
                        self.emit(Op::Shl);
                    }
                    BinaryOp::Shr => {
                        self.emit(Op::Shr);
                    }
                    BinaryOp::UShr => {
                        self.emit(Op::UShr);
                    }
                    BinaryOp::In => {
                        self.emit(Op::In);
                    }
                    BinaryOp::InstanceOf => {
                        self.emit(Op::InstanceOf);
                    }
                }
            }
            Expr::Logical { op, left, right } => {
                self.compile_expr(left);
                match op {
                    LogicalOp::And => {
                        self.emit(Op::Dup);
                        let skip = self.emit(Op::JumpIfFalse(0));
                        self.emit(Op::Pop);
                        self.compile_expr(right);
                        self.patch_jump(skip);
                    }
                    LogicalOp::Or => {
                        self.emit(Op::Dup);
                        let skip = self.emit(Op::JumpIfTrue(0));
                        self.emit(Op::Pop);
                        self.compile_expr(right);
                        self.patch_jump(skip);
                    }
                    LogicalOp::NullishCoalesce => {
                        let skip = self.emit(Op::JumpIfNullish(0));
                        let end = self.emit(Op::Jump(0));
                        self.patch_jump(skip);
                        self.emit(Op::Pop);
                        self.compile_expr(right);
                        self.patch_jump(end);
                    }
                }
            }
            Expr::Assign { op, left, right } => {
                self.compile_assignment(op, left, right);
            }
            Expr::Conditional {
                test,
                consequent,
                alternate,
            } => {
                self.compile_expr(test);
                let else_jump = self.emit(Op::JumpIfFalse(0));
                self.compile_expr(consequent);
                let end_jump = self.emit(Op::Jump(0));
                self.patch_jump(else_jump);
                self.compile_expr(alternate);
                self.patch_jump(end_jump);
            }
            Expr::Sequence(exprs) => {
                for (i, e) in exprs.iter().enumerate() {
                    self.compile_expr(e);
                    if i + 1 < exprs.len() {
                        self.emit(Op::Pop);
                    }
                }
            }
            Expr::FunctionExpr {
                name,
                params,
                body,
                is_async,
                is_generator,
                source,
            } => {
                self.pending_source = source.clone();
                if name.is_some() {
                    self.compile_function_named_expr_gen(
                        name.as_ref(),
                        params,
                        body,
                        *is_async,
                        *is_generator,
                    );
                } else {
                    self.compile_function_gen(
                        name.as_ref(),
                        params,
                        body,
                        *is_async,
                        *is_generator,
                    );
                }
            }
            Expr::Arrow {
                params,
                body,
                is_async,
                source,
            } => match body {
                ArrowBody::Block(stmts) => {
                    self.pending_source = source.clone();
                    self.compile_arrow(params, stmts, *is_async);
                }
                ArrowBody::Expr(expr) => {
                    let return_stmt = Stmt::Return(Some(expr.as_ref().clone()));
                    self.pending_source = source.clone();
                    self.compile_arrow(params, &[return_stmt], *is_async);
                }
            },
            Expr::Spread(inner) => {
                self.compile_expr(inner);
                self.emit(Op::Spread);
            }
            Expr::Typeof(inner) => {
                // typeof on an unresolvable global must return "undefined", not throw.
                if let Expr::Ident(name) = inner.as_ref() {
                    if self.with_depth > 0 && !self.declared_inside_with(name) {
                        let ci = self.add_const(Constant::String(name.to_string().into()));
                        let hint = self.local_hint(name);
                        self.emit(Op::LoadNameSafe(ci, hint));
                    } else {
                        match self.resolve_name(name) {
                            NameLookup::Local(slot) => self.load_local_checked(slot),
                            NameLookup::Upvalue(idx) => {
                                self.emit(Op::LoadUpvalue(idx));
                            }
                            NameLookup::Global => {
                                let ci = self.add_const(Constant::String(name.to_string().into()));
                                self.emit(Op::LoadGlobalSafe(ci));
                            }
                        }
                    }
                } else {
                    self.compile_expr(inner);
                }
                self.emit(Op::Typeof);
            }
            Expr::Void(inner) => {
                self.compile_expr(inner);
                self.emit(Op::Void);
            }
            Expr::Delete(inner) => {
                match inner.as_ref() {
                    chain if Self::is_optional_chain(chain) => self.compile_chain_delete(chain),
                    Expr::Member {
                        object, property, ..
                    } => {
                        self.compile_expr(object);
                        let ci = self.add_const(Constant::String(property.clone().into()));
                        self.emit(Op::LoadConst(ci));
                        self.emit(Op::Delete);
                    }
                    Expr::Index { object, index } => {
                        self.compile_expr(object);
                        self.compile_expr(index);
                        self.emit(Op::Delete);
                    }
                    Expr::Ident(ref name) if self.is_strict => {
                        // ES2023 §13.5.1.1: delete of plain identifier in strict mode is SyntaxError.
                        self.emit_throw_syntax_error(&alloc::format!(
                            "Delete of an unqualified identifier '{}' in strict mode",
                            name
                        ));
                    }
                    Expr::Ident(ref name) if self.with_depth > 0 && !self.declared_inside_with(name) => {
                        // Inside `with`: delete from with-scope or global scope.
                        let ci = self.add_const(Constant::String(name.clone().into()));
                        self.emit(Op::DeleteName(ci));
                    }
                    Expr::Ident(name) => {
                        if !matches!(self.resolve_name(name), NameLookup::Global) {
                            self.emit(Op::LoadFalse);
                        } else {
                            let ci = self.add_const(Constant::String(name.clone().into()));
                            self.emit(Op::DeleteName(ci));
                        }
                    }
                    _ => {
                        self.emit(Op::LoadTrue);
                    }
                }
            }
            Expr::Yield(val) => {
                if let Some(v) = val {
                    self.compile_expr(v);
                } else {
                    self.emit(Op::LoadUndefined);
                }
                self.emit_generator_await();
                self.emit(Op::Yield);
                self.emit_return_point();
            }
            Expr::YieldDelegate(inner) => {
                self.compile_expr(inner);
                self.emit(Op::YieldDelegate);
                self.emit_return_point();
            }
            Expr::Await(inner) => {
                self.compile_expr(inner);
                self.emit(Op::Await);
            }
            Expr::ClassExpr {
                name,
                super_class,
                body,
                source,
            } => {
                self.pending_source = source.clone();
                self.compile_class(name.as_ref(), super_class.as_deref(), body, name.is_some());
            }
            // Handled above, as is any chain that contains one of these.
            Expr::OptionalChain { .. } | Expr::OptionalIndex { .. } | Expr::OptionalCall { .. } => {}
            Expr::TaggedTemplate { tag, texts, expressions } => {
                // tag`str0${expr1}str1${expr2}str2`
                // → tag(["str0", "str1", "str2"], expr1, expr2)
                // A method tag retains the receiver, just like a method call.
                let method = match tag.as_ref() {
                    Expr::Member { object, property, .. } => {
                        self.compile_expr(object);
                        self.emit(Op::Dup);
                        let key = self.add_const(Constant::String(property.clone().into()));
                        self.emit(Op::GetPropNamed(key));
                        true
                    }
                    Expr::Index { object, index } => {
                        self.compile_expr(object);
                        self.emit(Op::Dup);
                        self.compile_expr(index);
                        self.emit(Op::GetProp);
                        true
                    }
                    _ => {
                        self.compile_expr(tag);
                        false
                    }
                };

                // Compile each literal site to its own frozen array. Repeated
                // calls must produce the same identity for template caches.
                let texts = texts.iter().map(|(text, raw)| (text.clone().into(), raw.clone().into())).collect();
                let site = self.add_const(Constant::Template(Rc::new(texts)));
                self.emit(Op::LoadConst(site));

                // Compile each expression as additional arguments
                let argc = 1 + expressions.len(); // strings array + each expression value
                for inner in expressions {
                    self.compile_expr(inner);
                }

                self.emit(if method { Op::CallMethod(argc as u8) } else { Op::Call(argc as u8) });
            }
            Expr::RegExp { pattern, flags } => {
                let pi = self.add_const(Constant::String(pattern.clone().into()));
                let fi = self.add_const(Constant::String(flags.clone().into()));
                self.emit(Op::NewRegExp(pi, fi));
            }
            Expr::NewTarget => {
                self.emit(Op::NewTarget);
            }
        }
    }

    /// Returns true if any argument in a call expression is a spread (`...expr`).
    pub(super) fn args_have_spread(args: &[Expr]) -> bool {
        args.iter().any(|a| matches!(a, Expr::Spread(_)))
    }

    /// Compile a list of call arguments into an Array on the stack,
    /// correctly handling spread elements (`...expr`).
    pub(super) fn compile_args_as_array(&mut self, args: &[Expr]) {
        // Spread/ArrayPush use pop-modify-push semantics: no Dup needed.
        self.emit(Op::NewArray(0));
        for arg in args {
            if let Expr::Spread(inner) = arg {
                self.compile_expr(inner);
                self.emit(Op::Spread);
            } else {
                self.compile_expr(arg);
                self.emit(Op::ArrayPush);
            }
        }
    }
}
