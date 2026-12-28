//! Statements whose value counts, as in the text of an eval.
use super::*;

impl Compiler {
    pub(super) fn emit_update_completion(&mut self, slot: u16) {
        self.emit(Op::Dup);
        self.emit(Op::LoadEmpty);
        self.emit(Op::StrictEq);
        let skip_store = self.emit(Op::JumpIfTrue(0));
        self.emit(Op::StoreLocal(slot));
        self.emit(Op::Pop);
        let done = self.emit(Op::Jump(0));
        self.patch_jump(skip_store);
        self.emit(Op::Pop);
        self.patch_jump(done);
    }

    pub(super) fn compile_stmt_list_completion(&mut self, stmts: &[Stmt]) {
        let slot = self.scope_mut().add_local(String::from("__completion__"));
        self.emit(Op::LoadEmpty);
        self.emit(Op::StoreLocal(slot));
        self.emit(Op::Pop);
        for stmt in stmts {
            self.compile_stmt_completion(stmt);
            self.emit_update_completion(slot);
        }
        self.emit(Op::LoadLocal(slot));
    }

    pub(super) fn compile_loop_body_completion(&mut self, slot: u16, body: &Stmt) {
        self.compile_stmt_completion(body);
        self.emit_update_completion(slot);
    }

    pub(super) fn compile_stmt_completion(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Expr(expr) => {
                self.compile_expr(expr);
            }
            Stmt::VarDecl { .. }
            | Stmt::FunctionDecl { .. }
            | Stmt::ClassDecl { .. }
            | Stmt::Import { .. }
            | Stmt::Export(_) => {
                self.compile_stmt(stmt);
                self.emit(Op::LoadEmpty);
            }
            Stmt::Block(stmts) => {
                self.begin_scope();
                self.instantiate_block(stmts.iter());
                self.compile_stmt_list_completion(stmts);
                self.end_scope();
            }
            Stmt::If {
                condition,
                consequent,
                alternate,
            } => {
                self.compile_expr(condition);
                let else_jump = self.emit(Op::JumpIfFalse(0));
                self.compile_stmt_completion(consequent);
                // Both paths leave exactly one value on the stack.
                let end_jump = self.emit(Op::Jump(0));
                self.patch_jump(else_jump);
                if let Some(alt) = alternate {
                    self.compile_stmt_completion(alt);
                } else {
                    self.emit(Op::LoadEmpty);
                }
                self.patch_jump(end_jump);
            }
            Stmt::While { condition, body } => {
                let slot = self
                    .scope_mut()
                    .add_local(String::from("__while_completion__"));
                self.emit(Op::LoadEmpty);
                self.emit(Op::StoreLocal(slot));
                self.emit(Op::Pop);
                let loop_start = self.offset();
                self.enter_jump_scope(true, Held::Nothing, Some(loop_start));

                self.compile_expr(condition);
                let exit_jump = self.emit(Op::JumpIfFalse(0));
                self.compile_loop_body_completion(slot, body);
                let back = loop_start as i32 - self.offset() as i32 - 1;
                self.emit(Op::Jump(back));
                self.patch_jump(exit_jump);

                let end = self.offset();
                self.leave_jump_scope(end);
                self.emit(Op::LoadLocal(slot));
            }
            Stmt::DoWhile { body, condition } => {
                let slot = self
                    .scope_mut()
                    .add_local(String::from("__do_completion__"));
                self.emit(Op::LoadEmpty);
                self.emit(Op::StoreLocal(slot));
                self.emit(Op::Pop);
                let loop_start = self.offset();
                self.enter_jump_scope(true, Held::Nothing, None);
                self.compile_loop_body_completion(slot, body);
                self.place_continue();
                self.compile_expr(condition);
                let back = loop_start as i32 - self.offset() as i32 - 1;
                self.emit(Op::JumpIfTrue(back));
                let end = self.offset();
                self.leave_jump_scope(end);
                self.emit(Op::LoadLocal(slot));
            }
            Stmt::For {
                init,
                test,
                update,
                body,
            } => {
                self.begin_scope();
                let slot = self
                    .scope_mut()
                    .add_local(String::from("__for_completion__"));
                self.emit(Op::LoadEmpty);
                self.emit(Op::StoreLocal(slot));
                self.emit(Op::Pop);
                let mut let_slots: Vec<u16> = Vec::new();
                if let Some(init) = init {
                    match init.as_ref() {
                        ForInit::VarDecl { kind, decls } => {
                            let is_global = *kind == VarKind::Var && self.top_level_bindings_global && self.is_global_scope();
                            let for_is_var = *kind == VarKind::Var;
                            if *kind != VarKind::Var && !is_global {
                                let before = self.scope().locals.len() as u16;
                                for d in decls {
                                    self.compile_var_decl(d, false, false, *kind == VarKind::Const);
                                }
                                let after = self.scope().locals.len() as u16;
                                for local_slot in before..after {
                                    let_slots.push(local_slot);
                                }
                            } else {
                                for d in decls {
                                    self.compile_var_decl(
                                        d,
                                        is_global,
                                        for_is_var,
                                        *kind == VarKind::Const,
                                    );
                                }
                            }
                        }
                        ForInit::Expr(e) => {
                            self.compile_expr(e);
                            self.emit(Op::Pop);
                        }
                    }
                }
                let loop_start = self.offset();
                self.enter_jump_scope(true, Held::Nothing, None);
                let exit_jump = if let Some(test) = test {
                    self.compile_expr(test);
                    Some(self.emit(Op::JumpIfFalse(0)))
                } else {
                    None
                };
                self.compile_loop_body_completion(slot, body);
                self.place_continue();
                for local_slot in &let_slots {
                    self.emit(Op::CloneLocal(*local_slot));
                }
                if let Some(update) = update {
                    self.compile_expr(update);
                    self.emit(Op::Pop);
                }
                let back = loop_start as i32 - self.offset() as i32 - 1;
                self.emit(Op::Jump(back));
                if let Some(ej) = exit_jump {
                    self.patch_jump(ej);
                }
                let end = self.offset();
                self.leave_jump_scope(end);
                self.emit(Op::LoadLocal(slot));
                self.end_scope();
            }
            Stmt::ForIn { left, right, body } => {
                self.compile_for_in_of_completion(left, right, body, false, false);
            }
            Stmt::ForOf { left, right, body, is_await } => {
                self.compile_for_in_of_completion(left, right, body, true, *is_await);
            }
            Stmt::Switch {
                discriminant,
                cases,
            } => {
                self.compile_switch_completion(discriminant, cases);
            }
            Stmt::Try {
                block,
                catch,
                finally,
            } => {
                self.compile_try(block, catch, finally, true);
            }
            Stmt::With { object, body } => {
                if self.is_strict {
                    self.emit_throw_syntax_error(
                        "Strict mode code may not include a with statement",
                    );
                    return;
                }
                self.compile_expr(object);
                self.emit(Op::EnterWith);
                self.with_depth += 1;
                let inner = self.scope().locals.len();
                let outer_with = self.scope_mut().with_base.replace(inner);
                let catch_slot = self.emit(Op::TryCatch(0, 0));
                self.scope_mut().pending_finallies.push(Cleanup::LeaveWith);
                self.compile_stmt_completion(body);
                self.scope_mut().pending_finallies.pop();
                self.emit(Op::TryEnd);
                self.emit(Op::LeaveWith);
                let end_jump = self.emit(Op::Jump(0));
                let catch_pos = self.offset();
                let catch_off = catch_pos as i32 - catch_slot as i32 - 1;
                if let Op::TryCatch(ref mut co, _) = self.scope_mut().chunk.code[catch_slot] {
                    *co = catch_off;
                }
                self.emit(Op::LeaveWith);
                self.emit(Op::Throw);
                self.patch_jump(end_jump);
                self.with_depth -= 1;
                self.scope_mut().with_base = outer_with;
            }
            Stmt::Labeled { label, body } => {
                self.compile_labeled(label, body, true);
            }
            _ => {
                self.compile_stmt(stmt);
                self.emit(Op::LoadEmpty);
            }
        }
    }

    pub(super) fn compile_for_in_of_completion(
        &mut self,
        left: &ForInit,
        right: &Expr,
        body: &Stmt,
        is_of: bool,
        is_await: bool,
    ) {
        self.begin_scope();
        let slot = self
            .scope_mut()
            .add_local(String::from("__for_in_of_completion__"));
        self.emit(Op::LoadEmpty);
        self.emit(Op::StoreLocal(slot));
        self.emit(Op::Pop);
        if let ForInit::VarDecl { kind, decls } = left {
            if *kind != VarKind::Var {
                for decl in decls {
                    let mut names = Vec::new();
                    Self::collect_pattern_names(&decl.name, &mut names);
                    for name in names {
                        if self.scope().resolve_local_at_current_depth(&name).is_none() {
                            self.scope_mut().add_local_with_flags(
                                name,
                                *kind != VarKind::Const,
                                true,
                            );
                        }
                    }
                }
            }
        }
        self.compile_expr(right);

        if is_await {
            self.emit(Op::AsyncIteration(AsyncStep::Start));
        } else if is_of {
            self.emit(Op::GetIterator);
        } else {
            // Enumeration itself produces no keys for null or undefined.
            // No temporary Array or user-visible Symbol.iterator lookup.
            self.emit(Op::GetForInIterator);
        }

        let loop_start = self.offset();
        let held = match (is_of, is_await) {
            (_, true) => Held::AsyncIterator,
            (true, _) => Held::Iterator,
            _ => Held::Value,
        };
        self.enter_jump_scope(true, held, Some(loop_start));
        self.emit_iteration(is_of, is_await);
        let exit_jump = self.emit(Op::JumpIfFalse(0));
        match left {
            ForInit::VarDecl { kind, decls } => {
                if let Some(decl) = decls.first() {
                    let is_global = *kind == VarKind::Var && self.top_level_bindings_global && self.is_global_scope();
                    let prev = self.binding_is_global;
                    self.binding_is_global = is_global;
                    if *kind != VarKind::Var {
                        self.reset_block_bindings(&decl.name);
                    }
                    match &decl.name {
                        Pattern::Ident(name) => {
                            let name_clone = name.clone();
                            if *kind == VarKind::Var {
                                self.bind_ident_var(&name_clone);
                            } else if let Some(slot) =
                                self.scope().resolve_local_at_current_depth(&name_clone)
                            {
                                self.emit(Op::InitLocal(slot));
                                self.emit(Op::Pop);
                            } else {
                                self.bind_ident(&name_clone);
                            }
                        }
                        Pattern::Array(elems) => {
                            if is_global {
                                self.compile_array_destructure(elems);
                            } else {
                                self.compile_array_destructure_into_existing(elems);
                            }
                        }
                        Pattern::Object(props) => {
                            if is_global {
                                self.compile_object_destructure(props);
                            } else {
                                self.compile_object_destructure_into_existing(props);
                            }
                        }
                        Pattern::Assign(inner, _) => {
                            if is_global {
                                self.compile_pattern_binding(inner);
                            } else {
                                self.compile_pattern_binding_existing(inner);
                            }
                        }
                        Pattern::Rest(inner) => {
                            if is_global {
                                self.compile_pattern_binding(inner);
                            } else {
                                self.compile_pattern_binding_existing(inner);
                            }
                        }
                    }
                    self.binding_is_global = prev;
                } else {
                    self.emit(Op::Pop);
                }
            }
            ForInit::Expr(Expr::Ident(name)) => {
                self.emit_store_name(name);
                self.emit(Op::Pop);
            }
            ForInit::Expr(expr) => {
                self.compile_assign_target(expr);
            }
            _ => {
                self.emit(Op::Pop);
            }
        }
        self.compile_loop_body_completion(slot, body);
        let back = loop_start as i32 - self.offset() as i32 - 1;
        self.emit(Op::Jump(back));
        self.patch_jump(exit_jump);
        self.emit(Op::Pop); // discard value returned alongside done=true
        let exhausted = self.emit(Op::Jump(0));
        // Only a break closes the iterator before dropping it.
        let break_close_pos = self.offset();
        self.emit_release(held);
        let end = self.emit(Op::Jump(0));
        self.patch_jump(exhausted);
        self.emit(Op::Pop);
        self.patch_jump(end);
        self.leave_jump_scope(break_close_pos);
        self.emit(Op::LoadLocal(slot));
        self.end_scope();
    }

    pub(super) fn compile_switch_completion(&mut self, discriminant: &Expr, cases: &[SwitchCase]) {
        let slot = self
            .scope_mut()
            .add_local(String::from("__switch_completion__"));
        self.emit(Op::LoadEmpty);
        self.emit(Op::StoreLocal(slot));
        self.emit(Op::Pop);
        self.compile_expr(discriminant);
        self.begin_scope();
        let first = self.scope().locals.len();
        self.instantiate_block(cases.iter().flat_map(|case| case.consequent.iter()));
        self.scope_mut().locals[first..].iter_mut().for_each(|local| {
            local.skippable = true;
            local.initialized = false;
        });
        self.enter_jump_scope(false, Held::Value, None);

        let mut case_jumps: Vec<Option<usize>> = Vec::new();
        let mut default_idx: Option<usize> = None;
        for (i, case) in cases.iter().enumerate() {
            if let Some(ref test) = case.test {
                self.emit(Op::Dup);
                self.compile_expr(test);
                self.emit(Op::StrictEq);
                let j = self.emit(Op::JumpIfTrue(0));
                case_jumps.push(Some(j));
            } else {
                default_idx = Some(i);
                case_jumps.push(None);
            }
        }
        let no_match_jump = self.emit(Op::Jump(0));
        let mut body_positions: Vec<usize> = Vec::new();
        for (i, case) in cases.iter().enumerate() {
            body_positions.push(self.offset());
            if let Some(j) = case_jumps[i] {
                self.patch_jump(j);
            }
            for s in &case.consequent {
                self.compile_stmt_completion(s);
                self.emit_update_completion(slot);
            }
        }
        if let Some(di) = default_idx {
            self.patch_jump_to_pos(no_match_jump, body_positions[di]);
        } else {
            self.patch_jump(no_match_jump);
        }
        let pop_pos = self.offset();
        self.emit(Op::Pop);
        self.leave_jump_scope(pop_pos);
        self.end_scope();
        self.emit(Op::LoadLocal(slot));
    }
}
