//! for-in and for-of.
use super::*;

impl Compiler {
    /// [..., iterator] → [..., iterator, value, has_more]
    pub(super) fn emit_iteration(&mut self, is_of: bool, is_await: bool) {
        if is_await {
            self.emit(Op::AsyncIteration(AsyncStep::Call));
            self.emit(Op::Await);
            self.emit(Op::AsyncIteration(AsyncStep::Read));
        } else {
            self.emit(if is_of { Op::IterNext } else { Op::ForInNext });
        }
    }

    /// Values an asynchronous generator yields or returns are awaited first.
    pub(super) fn emit_generator_await(&mut self) {
        let chunk = &self.scope().chunk;
        if chunk.is_async && chunk.is_generator {
            self.emit(Op::Await);
        }
    }

    pub(super) fn compile_for_in_of(&mut self, left: &ForInit, right: &Expr, body: &Stmt, is_of: bool, is_await: bool) {
        self.begin_scope();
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
        // Stack: [..., iterator, value, has_more_bool]
        let exit_jump = self.emit(Op::JumpIfFalse(0)); // done flag
                                                       // Stack: [..., iterator, value]

        // Bind the iteration value to the loop variable.
        // The current iteration value is on top of the stack.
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

        self.compile_stmt(body);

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
        self.end_scope();
    }
}
