//! Break, continue and return, and what they leave behind.
use super::*;

impl Compiler {
    /// `continue` of the current loop goes behind its body, which ends here.
    pub(super) fn place_continue(&mut self) {
        for jump in core::mem::take(&mut self.jump_scope().continues) {
            self.patch_jump(jump);
        }
    }

    /// `break` of the current loop or switch goes to `target`.
    pub(super) fn leave_jump_scope(&mut self, target: usize) {
        for jump in self.scope_mut().jump_scopes.pop().unwrap().breaks {
            self.patch_jump_to_pos(jump, target);
        }
    }

    pub(super) fn emit_break(&mut self, label: Option<&str>) {
        let scope = self.scope();
        let entry = label.and_then(|name| scope.label_stack.iter().rposition(|e| e.name == name));
        if let Some(entry) = entry.filter(|&entry| !scope.label_stack[entry].is_iteration) {
            let LabelEntry { try_depth, jump_depth, .. } = scope.label_stack[entry];
            self.emit_cleanup(try_depth, jump_depth);
            let jump = self.emit(Op::Jump(0));
            self.scope_mut().label_stack[entry].breaks.push(jump);
            return;
        }
        let depth = match entry {
            Some(entry) => scope.label_stack[entry].jump_depth,
            None if scope.jump_scopes.is_empty() => return,
            None => scope.jump_scopes.len() - 1,
        };
        self.emit_cleanup(scope.jump_scopes[depth].try_depth, depth + 1);
        let jump = self.emit(Op::Jump(0));
        self.scope_mut().jump_scopes[depth].breaks.push(jump);
    }

    pub(super) fn emit_continue(&mut self, label: Option<&str>) {
        let scope = self.scope();
        let depth = label
            .and_then(|name| scope.label_stack.iter().rev().find(|e| e.is_iteration && e.name == name))
            .map(|entry| entry.jump_depth)
            .or_else(|| scope.jump_scopes.iter().rposition(|jump| jump.is_loop));
        let Some(depth) = depth else { return };
        self.emit_cleanup(scope.jump_scopes[depth].try_depth, depth + 1);
        match self.scope().jump_scopes[depth].continue_target {
            Some(target) => {
                let back = target as i32 - self.offset() as i32 - 1;
                self.emit(Op::Jump(back));
            }
            None => {
                let jump = self.emit(Op::Jump(0));
                self.scope_mut().jump_scopes[depth].continues.push(jump);
            }
        }
    }

    pub(super) fn enter_jump_scope(&mut self, is_loop: bool, held: Held, continue_target: Option<usize>) {
        let scope = self.scope_mut();
        scope.jump_scopes.push(JumpScope {
            try_depth: scope.pending_finallies.len(),
            is_loop,
            held,
            breaks: Vec::new(),
            continues: Vec::new(),
            continue_target,
        });
    }

    /// Leave the function with the value on top of the stack.
    pub(super) fn emit_return(&mut self) {
        let closes = |jump: &JumpScope| matches!(jump.held, Held::Iterator | Held::AsyncIterator);
        if self.scope().jump_scopes.iter().any(closes) {
            // The iterators lie below the value.
            let slot = self.scope_mut().add_local(String::new());
            self.emit(Op::StoreLocal(slot));
            self.emit(Op::Pop);
            self.emit_cleanup(0, 0);
            self.emit(Op::LoadLocal(slot));
            self.scope_mut().pop_local();
        } else {
            let depth = self.scope().jump_scopes.len();
            self.emit_cleanup(0, depth);
        }
        self.emit(Op::Return);
    }

    /// `return(value)` of a suspended generator continues behind the jump
    /// and leaves the function like a return statement would.
    pub(super) fn emit_return_point(&mut self) {
        let skip = self.emit(Op::Jump(0));
        self.emit_generator_await();
        self.emit_return();
        self.patch_jump(skip);
    }

    /// Leave all protected regions and loops beyond the given depths,
    /// innermost first.
    pub(super) fn emit_cleanup(&mut self, try_depth: usize, jump_depth: usize) {
        // Remove one level at a time so that an overriding return or jump in
        // a finally body still unwinds outer blocks and never meets itself.
        let (mut frames, mut jumps) = (Vec::new(), Vec::new());
        loop {
            let scope = self.scope_mut();
            let depth = scope.pending_finallies.len();
            if scope.jump_scopes.len() > jump_depth
                && scope.jump_scopes.last().is_some_and(|jump| jump.try_depth >= depth)
            {
                let jump = scope.jump_scopes.pop().unwrap();
                self.emit_release(jump.held);
                jumps.push(jump);
                continue;
            }
            if depth <= try_depth {
                break;
            }
            let frame = scope.pending_finallies.pop().unwrap();
            self.emit(Op::TryEnd);
            match &frame {
                Cleanup::Finally(body, _) if body.is_empty() => {}
                Cleanup::Finally(body, outer) => {
                    let scope = self.scope_mut();
                    let left = *outer..scope.locals.len();
                    scope.left_blocks.push(left);
                    self.compile_statement_block(body);
                    self.scope_mut().left_blocks.pop();
                }
                Cleanup::LeaveWith => {
                    self.emit(Op::LeaveWith);
                }
            }
            frames.push(frame);
        }
        let scope = self.scope_mut();
        scope.pending_finallies.extend(frames.into_iter().rev());
        scope.jump_scopes.extend(jumps.into_iter().rev());
    }

    pub(super) fn emit_release(&mut self, held: Held) {
        match held {
            Held::Nothing => return,
            Held::Value => {}
            Held::Iterator => {
                self.emit(Op::IteratorClose);
            }
            Held::AsyncIterator => {
                self.emit(Op::AsyncIteration(AsyncStep::Close));
                self.emit(Op::Await);
                self.emit(Op::Pop);
            }
        }
        self.emit(Op::Pop);
    }
}
