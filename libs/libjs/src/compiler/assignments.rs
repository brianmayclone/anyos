//! Assignments and updates.
use super::*;

impl Compiler {
    /// Check if an assignment operator is a logical assignment (&&=, ||=, ??=).
    pub(super) fn is_logical_assign(op: &AssignOp) -> bool {
        matches!(
            op,
            AssignOp::AndAssign | AssignOp::OrAssign | AssignOp::NullishAssign
        )
    }

    /// Emit the short-circuit jump for a logical assignment.
    /// For &&=: skip RHS if current value is falsy.
    /// For ||=: skip RHS if current value is truthy.
    /// For ??=: skip RHS if current value is NOT nullish.
    /// Returns (skip_label, needs_invert):
    ///   - For &&= and ||=: simple jump, needs_invert=false
    ///   - For ??=: jump if nullish to eval_rhs, then Jump(skip) for non-nullish
    pub(super) fn emit_logical_skip(&mut self, op: &AssignOp) -> usize {
        match op {
            AssignOp::AndAssign => self.emit(Op::JumpIfFalse(0)),
            AssignOp::OrAssign => self.emit(Op::JumpIfTrue(0)),
            AssignOp::NullishAssign => {
                // JumpIfNullish jumps when IS nullish → need to invert:
                // if nullish → fall through to eval RHS
                // if NOT nullish → skip RHS
                let eval_rhs = self.emit(Op::JumpIfNullish(0));
                let skip = self.emit(Op::Jump(0)); // not nullish → skip
                self.patch_jump(eval_rhs);
                skip
            }
            _ => unreachable!(),
        }
    }

    pub(super) fn compile_assignment(&mut self, op: &AssignOp, left: &Expr, right: &Expr) {
        if self.compile_super_assignment(op, left, right) {
            return;
        }
        match left {
            Expr::Index { object, index } if *op == AssignOp::Define => {
                self.compile_expr(object);
                self.compile_expr(index);
                self.compile_expr(right);
                self.emit(Op::DefineField);
            }
            Expr::Ident(name) => {
                let name = name.clone();
                if self.is_strict && Self::is_strict_poisoned_ident(&name) {
                    self.emit_throw_syntax_error(&alloc::format!(
                        "Assignment to '{}' is not allowed in strict mode",
                        name
                    ));
                    return;
                }
                if Self::is_logical_assign(op) {
                    // x &&= expr / x ||= expr / x ??= expr
                    // The VM's JumpIfFalse/JumpIfTrue POP the tested value, so for &&=/||=
                    // we must duplicate first to preserve the old result on the short-circuit path.
                    self.emit_load_name(&name); // [old_val]
                    if matches!(op, AssignOp::AndAssign | AssignOp::OrAssign) {
                        self.emit(Op::Dup); // [old_val, old_val]
                    }
                    let skip = self.emit_logical_skip(op); // [old_val] — jumps if should skip RHS
                    self.emit(Op::Pop); // [] — discard old_val
                    self.compile_expr_with_name(right, &name); // [new_val]
                    self.emit_store_name(&name); // [new_val]
                    self.patch_jump(skip);
                    // At skip: [old_val] still on stack as result
                } else if *op != AssignOp::Assign {
                    self.emit_load_name(&name);
                    self.compile_expr(right);
                    self.emit_compound_op(op);
                    self.emit_store_name(&name);
                } else {
                    self.compile_expr_with_name(right, &name);
                    self.emit_store_name(&name);
                }
            }
            Expr::Member {
                object, property, ..
            } => {
                if Self::is_logical_assign(op) {
                    // obj.prop &&= expr / ||= / ??= expr
                    // Evaluate the receiver exactly once, then keep it in a
                    // temporary while the old value controls short-circuiting.
                    let obj_slot = self.scope_mut().add_local(String::from("__logical_obj__"));
                    self.compile_expr(object);
                    self.emit(Op::StoreLocal(obj_slot));
                    self.emit(Op::Pop);
                    self.emit(Op::LoadLocal(obj_slot));
                    let ci = self.add_const(Constant::String(property.clone().into()));
                    self.emit(Op::GetPropNamed(ci)); // [old_val]
                    if matches!(op, AssignOp::AndAssign | AssignOp::OrAssign) {
                        self.emit(Op::Dup); // preserve old_val for the short-circuit result
                    }
                    let skip = self.emit_logical_skip(op);
                    self.emit(Op::Pop); // discard old_val before evaluating RHS
                    self.emit(Op::LoadLocal(obj_slot));
                    self.compile_expr(right); // [obj, new_val]
                    let ci2 = self.add_const(Constant::String(property.clone().into()));
                    self.emit(Op::SetPropNamed(ci2)); // [new_val]
                    let done = self.emit(Op::Jump(0));
                    self.patch_jump(skip);
                    // Short-circuited path already has [old_val] as the expression result.
                    self.patch_jump(done);
                } else if *op != AssignOp::Assign {
                    self.compile_expr(object);
                    self.emit(Op::Dup);
                    let ci = self.add_const(Constant::String(property.clone().into()));
                    self.emit(Op::GetPropNamed(ci));
                    self.compile_expr(right);
                    self.emit_compound_op(op);
                    let ci2 = self.add_const(Constant::String(property.clone().into()));
                    self.emit(Op::SetPropNamed(ci2));
                } else {
                    self.compile_expr(object);
                    self.compile_expr(right);
                    let ci = self.add_const(Constant::String(property.clone().into()));
                    self.emit(Op::SetPropNamed(ci));
                }
            }
            Expr::Index { object, index } => {
                if Self::is_logical_assign(op) {
                    let obj_slot = self.scope_mut().add_local(String::from("__logical_obj__"));
                    let key_slot = self.scope_mut().add_local(String::from("__logical_key__"));

                    self.compile_expr(object);
                    self.emit(Op::StoreLocal(obj_slot));
                    self.emit(Op::Pop);
                    self.compile_expr(index);
                    self.emit(Op::StoreLocal(key_slot));
                    self.emit(Op::Pop);

                    self.emit(Op::LoadLocal(obj_slot));
                    self.emit(Op::LoadLocal(key_slot));
                    self.emit(Op::GetProp);
                    if matches!(op, AssignOp::AndAssign | AssignOp::OrAssign) {
                        self.emit(Op::Dup);
                    }
                    let skip = self.emit_logical_skip(op);
                    self.emit(Op::Pop);
                    self.emit(Op::LoadLocal(obj_slot));
                    self.emit(Op::LoadLocal(key_slot));
                    self.compile_expr(right);
                    self.emit(Op::SetProp);
                    let done = self.emit(Op::Jump(0));
                    self.patch_jump(skip);
                    self.patch_jump(done);
                } else if *op != AssignOp::Assign {
                    let obj_slot = self.scope_mut().add_local(String::from("__compound_obj__"));
                    let key_slot = self.scope_mut().add_local(String::from("__compound_key__"));
                    let val_slot = self.scope_mut().add_local(String::from("__compound_val__"));

                    self.compile_expr(object);
                    self.emit(Op::StoreLocal(obj_slot));
                    self.emit(Op::Pop);
                    self.compile_expr(index);
                    self.emit(Op::StoreLocal(key_slot));
                    self.emit(Op::Pop);

                    self.emit(Op::LoadLocal(obj_slot));
                    self.emit(Op::LoadLocal(key_slot));
                    self.emit(Op::GetProp);
                    self.compile_expr(right);
                    self.emit_compound_op(op);
                    self.emit(Op::StoreLocal(val_slot));
                    self.emit(Op::Pop);
                    self.emit(Op::LoadLocal(obj_slot));
                    self.emit(Op::LoadLocal(key_slot));
                    self.emit(Op::LoadLocal(val_slot));
                    self.emit(Op::SetProp);
                } else {
                    self.compile_expr(object);
                    self.compile_expr(index);
                    self.compile_expr(right);
                    self.emit(Op::SetProp);
                }
            }
            Expr::Array(elements) if *op == AssignOp::Assign => {
                // Array destructuring assignment: [x, y, z] = expr
                // ES2023: must use iterator protocol (Symbol.iterator)
                self.compile_expr(right);
                self.emit(Op::Dup); // keep RHS value as result of the assignment expression
                self.emit(Op::GetIterator); // convert to iterator
                                            // Stack: [..., rhs_value, iterator]
                let has_rest = matches!(elements.last(), Some(Some(Expr::Spread(_))));
                let done_slot = self
                    .scope_mut()
                    .add_local(String::from("__assign_iter_done__"));
                self.emit(Op::LoadFalse);
                self.emit(Op::StoreLocal(done_slot));
                self.emit(Op::Pop);
                for elem in elements.iter() {
                    match elem {
                        None => {
                            // Elision: [,] — advance iterator without binding
                            self.emit(Op::IterNext);
                            self.emit(Op::Dup);
                            self.emit(Op::Not);
                            self.emit(Op::StoreLocal(done_slot));
                            self.emit(Op::Pop);
                            self.emit(Op::Pop); // pop has_more
                            self.emit(Op::Pop); // pop value
                        }
                        Some(expr) => {
                            match expr {
                                Expr::Spread(inner) => {
                                    // Rest element: [...x] — collect remaining into array
                                    let result_arr =
                                        self.scope_mut().add_local(String::from("__dstr_rest__"));
                                    self.emit(Op::NewArray(0));
                                    self.emit(Op::StoreLocal(result_arr));
                                    self.emit(Op::Pop);
                                    let loop_top = self.offset();
                                    self.emit(Op::IterNext); // value, has_more
                                    let exit = self.emit(Op::JumpIfFalse(0));
                                    // has_more=true: push value into array
                                    let tmp =
                                        self.scope_mut().add_local(String::from("__dstr_tmp__"));
                                    self.emit(Op::StoreLocal(tmp));
                                    self.emit(Op::Pop);
                                    self.emit(Op::LoadLocal(result_arr));
                                    self.emit(Op::LoadLocal(tmp));
                                    self.emit(Op::ArrayPush);
                                    self.emit(Op::Pop);
                                    self.emit(Op::Jump(loop_top as i32 - self.offset() as i32 - 1));
                                    self.patch_jump(exit);
                                    self.emit(Op::Pop); // pop value (undefined when done)
                                    self.emit(Op::LoadTrue);
                                    self.emit(Op::StoreLocal(done_slot));
                                    self.emit(Op::Pop);
                                    self.emit(Op::LoadLocal(result_arr));
                                    self.compile_assign_target(inner);
                                }
                                Expr::Assign {
                                    op: AssignOp::Assign,
                                    left,
                                    right: default,
                                } => {
                                    // Element with default: [x = default] = arr
                                    self.emit(Op::IterNext); // value, has_more
                                    self.emit(Op::Dup);
                                    self.emit(Op::Not);
                                    self.emit(Op::StoreLocal(done_slot));
                                    self.emit(Op::Pop);
                                    self.emit(Op::Pop); // pop has_more
                                                        // If undefined, use default
                                    self.emit(Op::Dup);
                                    self.emit(Op::LoadUndefined);
                                    self.emit(Op::StrictEq);
                                    let skip = self.emit(Op::JumpIfFalse(0));
                                    self.emit(Op::Pop);
                                    if let Some(name) = Self::assign_target_inferred_name(left) {
                                        self.compile_expr_with_name(default, &name);
                                    } else {
                                        self.compile_expr(default);
                                    }
                                    self.patch_jump(skip);
                                    self.compile_assign_target(left);
                                }
                                _ => {
                                    self.emit(Op::IterNext); // value, has_more
                                    self.emit(Op::Dup);
                                    self.emit(Op::Not);
                                    self.emit(Op::StoreLocal(done_slot));
                                    self.emit(Op::Pop);
                                    self.emit(Op::Pop); // pop has_more
                                    self.compile_assign_target(expr);
                                }
                            }
                        }
                    }
                }
                if !has_rest {
                    self.emit(Op::LoadLocal(done_slot));
                    let skip_close = self.emit(Op::JumpIfTrue(0));
                    self.emit(Op::IteratorClose);
                    self.patch_jump(skip_close);
                }
                self.emit(Op::Pop); // pop the iterator
                                    // Stack: [..., rhs_value] — original RHS is the result
            }
            Expr::Object(props) if *op == AssignOp::Assign => {
                self.compile_expr(right);
                self.emit(Op::Dup); // keep RHS value as result
                self.compile_object_assign_pattern(props);
                self.emit(Op::Pop); // pop dup'd object, leave RHS as result
            }
            _ => {
                // ES2023 §13.15.1: Invalid assignment target — emit SyntaxError.
                self.emit_throw_syntax_error(&alloc::format!(
                    "Invalid left-hand side in assignment: {}",
                    crate::ast::expr_summary(left, 0)
                ));
            }
        }
    }

    /// Compile an assignment target (for destructuring assignment).
    /// The value to assign is on top of the stack. This method pops it and stores it.
    pub(super) fn compile_assign_target(&mut self, target: &Expr) {
        if matches!(target, Expr::Member { object, .. } | Expr::Index { object, .. }
            if matches!(object.as_ref(), Expr::Ident(name) if name == "super"))
        {
            let slot = self.scope_mut().add_local(String::from("__assign_tmp__"));
            self.emit(Op::StoreLocal(slot));
            self.emit(Op::Pop);
            self.emit_super_reference(target);
            self.emit(Op::LoadLocal(slot));
            self.emit(Op::SetSuperProp);
            self.emit(Op::Pop);
            return;
        }
        match target {
            Expr::Ident(name) => {
                self.emit_store_name(name);
                self.emit(Op::Pop); // emit_store_name leaves value on stack
            }
            Expr::Member {
                object, property, ..
            } => {
                // obj.prop = value — Stack: [value]
                // Save value to temp, compile object, load value, SetPropNamed
                let tmp = self.scope_mut().add_local(String::from("__assign_tmp__"));
                self.emit(Op::StoreLocal(tmp)); // save value
                self.emit(Op::Pop); // StoreLocal peeks, pop value
                self.compile_expr(object); // [obj]
                self.emit(Op::LoadLocal(tmp)); // [obj, value]
                let ci = self.add_const(Constant::String(property.clone().into()));
                self.emit(Op::SetPropNamed(ci)); // [value]
                self.emit(Op::Pop); // pop result
            }
            Expr::Index { object, index } => {
                // obj[key] = value — Stack: [value]
                let tmp = self.scope_mut().add_local(String::from("__assign_tmp__"));
                self.emit(Op::StoreLocal(tmp));
                self.emit(Op::Pop);
                self.compile_expr(object); // [obj]
                self.compile_expr(index); // [obj, key]
                self.emit(Op::LoadLocal(tmp)); // [obj, key, value]
                self.emit(Op::SetProp); // [value]
                self.emit(Op::Pop);
            }
            Expr::Array(elements) => {
                // Nested array destructuring: [[a, b]] = [[1, 2]]
                // Use iterator protocol. IterNext peeks the iterator without popping.
                self.emit(Op::GetIterator);
                let has_rest = matches!(elements.last(), Some(Some(Expr::Spread(_))));
                let done_slot = self
                    .scope_mut()
                    .add_local(String::from("__assign_nested_iter_done__"));
                self.emit(Op::LoadFalse);
                self.emit(Op::StoreLocal(done_slot));
                self.emit(Op::Pop);
                for elem in elements.iter() {
                    match elem {
                        None => {
                            self.emit(Op::IterNext);
                            self.emit(Op::Dup);
                            self.emit(Op::Not);
                            self.emit(Op::StoreLocal(done_slot));
                            self.emit(Op::Pop);
                            self.emit(Op::Pop);
                            self.emit(Op::Pop);
                        }
                        Some(Expr::Spread(inner)) => {
                            let result_arr =
                                self.scope_mut().add_local(String::from("__dstr_rest__"));
                            self.emit(Op::NewArray(0));
                            self.emit(Op::StoreLocal(result_arr));
                            self.emit(Op::Pop);
                            let loop_top = self.offset();
                            self.emit(Op::IterNext);
                            let exit = self.emit(Op::JumpIfFalse(0));
                            let tmp = self.scope_mut().add_local(String::from("__dstr_tmp__"));
                            self.emit(Op::StoreLocal(tmp));
                            self.emit(Op::Pop);
                            self.emit(Op::LoadLocal(result_arr));
                            self.emit(Op::LoadLocal(tmp));
                            self.emit(Op::ArrayPush);
                            self.emit(Op::Pop);
                            self.emit(Op::Jump(loop_top as i32 - self.offset() as i32 - 1));
                            self.patch_jump(exit);
                            self.emit(Op::Pop);
                            self.emit(Op::LoadTrue);
                            self.emit(Op::StoreLocal(done_slot));
                            self.emit(Op::Pop);
                            self.emit(Op::LoadLocal(result_arr));
                            self.compile_assign_target(inner);
                        }
                        Some(Expr::Assign {
                            op: AssignOp::Assign,
                            left,
                            right: default,
                        }) => {
                            self.emit(Op::IterNext);
                            self.emit(Op::Dup);
                            self.emit(Op::Not);
                            self.emit(Op::StoreLocal(done_slot));
                            self.emit(Op::Pop);
                            self.emit(Op::Pop);
                            self.emit(Op::Dup);
                            self.emit(Op::LoadUndefined);
                            self.emit(Op::StrictEq);
                            let skip = self.emit(Op::JumpIfFalse(0));
                            self.emit(Op::Pop);
                            if let Some(name) = Self::assign_target_inferred_name(left) {
                                self.compile_expr_with_name(default, &name);
                            } else {
                                self.compile_expr(default);
                            }
                            self.patch_jump(skip);
                            self.compile_assign_target(left);
                        }
                        Some(e) => {
                            self.emit(Op::IterNext);
                            self.emit(Op::Dup);
                            self.emit(Op::Not);
                            self.emit(Op::StoreLocal(done_slot));
                            self.emit(Op::Pop);
                            self.emit(Op::Pop);
                            self.compile_assign_target(e);
                        }
                    }
                }
                if !has_rest {
                    self.emit(Op::LoadLocal(done_slot));
                    let skip_close = self.emit(Op::JumpIfTrue(0));
                    self.emit(Op::IteratorClose);
                    self.patch_jump(skip_close);
                }
                self.emit(Op::Pop); // pop iterator
            }
            Expr::Object(props) => {
                self.compile_object_assign_pattern(props);
                self.emit(Op::Pop);
            }
            _ => {
                self.emit(Op::Pop); // discard value for unsupported targets
            }
        }
    }

    pub(super) fn emit_compound_op(&mut self, op: &AssignOp) {
        match op {
            AssignOp::AddAssign => {
                self.emit(Op::Add);
            }
            AssignOp::SubAssign => {
                self.emit(Op::Sub);
            }
            AssignOp::MulAssign => {
                self.emit(Op::Mul);
            }
            AssignOp::DivAssign => {
                self.emit(Op::Div);
            }
            AssignOp::ModAssign => {
                self.emit(Op::Mod);
            }
            AssignOp::ExpAssign => {
                self.emit(Op::Exp);
            }
            AssignOp::BitAndAssign => {
                self.emit(Op::BitAnd);
            }
            AssignOp::BitOrAssign => {
                self.emit(Op::BitOr);
            }
            AssignOp::BitXorAssign => {
                self.emit(Op::BitXor);
            }
            AssignOp::ShlAssign => {
                self.emit(Op::Shl);
            }
            AssignOp::ShrAssign => {
                self.emit(Op::Shr);
            }
            AssignOp::UShrAssign => {
                self.emit(Op::UShr);
            }
            _ => {} // Logical assignments handled differently
        }
    }

    pub(super) fn compile_update(&mut self, op: &UpdateOp, argument: &Expr, prefix: bool) {
        if self.compile_super_update(op, argument, prefix) {
            return;
        }
        // Evaluate each reference and read its value exactly once. Preserve
        // the converted old value below the reference for postfix updates.
        let (store, reference_size) = match argument {
            Expr::Ident(name) => {
                if self.is_strict && Self::is_strict_poisoned_ident(name) {
                    self.emit_throw_syntax_error(&alloc::format!(
                        "Update of '{}' is not allowed in strict mode", name
                    ));
                    return;
                }
                let (load, store) = if self.with_depth > 0 && !self.declared_inside_with(name) {
                    let ci = self.add_const(Constant::String(name.clone().into()));
                    let hint = self.local_hint(name);
                    (Op::LoadName(ci, hint), Op::StoreName(ci, hint))
                } else {
                    match self.resolve_name(name) {
                        NameLookup::Local(slot) if self.ignores_store(&NameLookup::Local(slot)) => (Op::LoadLocal(slot), Op::Nop),
                        NameLookup::Upvalue(slot) if self.ignores_store(&NameLookup::Upvalue(slot)) => (Op::LoadUpvalue(slot), Op::Nop),
                        NameLookup::Local(slot) if {
                            let local = &self.scope().locals[slot as usize];
                            local.depth > 0 && local.starts_tdz && !(local.mutable && local.initialized)
                        } => {
                            self.load_local_checked(slot);
                            self.emit(Op::Update {
                                increment: matches!(op, UpdateOp::Inc),
                                postfix: (!prefix).then_some(0),
                            });
                            self.store_local_checked(slot);
                            if !prefix { self.emit(Op::Pop); }
                            return;
                        }
                        NameLookup::Local(slot) if self.scope().locals[slot as usize].mutable => (
                            Op::LoadUpdateLocal {
                                slot,
                                increment: matches!(op, UpdateOp::Inc),
                                postfix: !prefix,
                            },
                            Op::StoreLocal(slot),
                        ),
                        NameLookup::Local(slot) => (Op::LoadLocal(slot), Op::StoreLocal(slot)),
                        NameLookup::Upvalue(slot) => (Op::LoadUpvalue(slot), Op::StoreUpvalue(slot)),
                        NameLookup::Global => {
                            let ci = self.add_const(Constant::String(name.clone().into()));
                            (Op::LoadGlobal(ci), Op::StoreGlobal(ci))
                        }
                    }
                };
                self.emit(load);
                (store, 0)
            }
            Expr::Member { object, property, .. } => {
                self.compile_expr(object);
                self.emit(Op::Dup);
                let ci = self.add_const(Constant::String(property.clone().into()));
                self.emit(Op::GetPropNamed(ci));
                (Op::SetPropNamed(ci), 1)
            }
            Expr::Index { object, index } => {
                self.compile_expr(object);
                self.compile_expr(index);
                self.emit(Op::DupPair);
                self.emit(Op::GetProp);
                (Op::SetProp, 2)
            }
            _ => {
                self.emit_throw_syntax_error("Invalid update target");
                return;
            }
        };
        self.emit(Op::Update {
            increment: matches!(op, UpdateOp::Inc),
            postfix: (!prefix).then_some(reference_size),
        });
        self.emit(store);
        if !prefix { self.emit(Op::Pop); }
    }
}
