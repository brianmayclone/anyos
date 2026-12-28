//! try, catch and finally.
use super::*;

impl Compiler {
    pub(super) fn begin_try_handler(&mut self, cleanup: Vec<Stmt>) -> usize {
        let outer = self.scope().locals.len();
        self.scope_mut().pending_finallies.push(Cleanup::Finally(cleanup, outer));
        self.emit(Op::TryCatch(0, 0))
    }

    pub(super) fn end_try_handler(&mut self, handler: usize) -> usize {
        self.scope_mut().pending_finallies.pop();
        self.emit(Op::TryEnd);
        // Exceptional entry already popped this handler in the VM. Jump
        // over the exception-only code on the normal path.
        let skip = self.emit(Op::Jump(0));
        let offset = self.offset() as i32 - handler as i32 - 1;
        if let Op::TryCatch(ref mut catch, _) = self.scope_mut().chunk.code[handler] {
            *catch = offset;
        }
        // The caller patches the skip once its exception path is complete.
        skip
    }

    pub(super) fn compile_try(
        &mut self,
        block: &[Stmt],
        catch: &Option<CatchClause>,
        finally: &Option<Vec<Stmt>>,
        completion: bool,
    ) {
        self.begin_scope();
        let result = completion.then(|| self.scope_mut().add_local(String::new()));
        // Reserve the cleanup completion slot outside both nested scopes.
        // Its normal and exceptional stores must never overwrite a local
        // retained by an escaped closure from the try or catch block.
        // Next to it is noted whether there is one.
        let error = finally.as_ref().map(|_| {
            let scope = self.scope_mut();
            (scope.add_local(String::new()), scope.add_local(String::new()))
        });
        // Nest the catch region inside the finally region. Throws in the
        // catch still run finally, and finally can override the completion.
        let cleanup = finally.as_ref().map(|fin| self.begin_try_handler(fin.clone()));
        let handler = catch.as_ref().map(|_| self.begin_try_handler(Vec::new()));
        self.compile_try_body(block, None, result);
        if let (Some(handler), Some(cc)) = (handler, catch) {
            let skip = self.end_try_handler(handler);
            self.compile_try_body(&cc.body, Some(cc), result);
            self.patch_jump(skip);
        }

        if let (Some(handler), Some(fin), Some((error, failed))) = (cleanup, finally, error) {
            self.emit(Op::LoadFalse);
            self.emit(Op::StoreLocal(failed));
            self.emit(Op::Pop);
            let skip = self.end_try_handler(handler);
            self.emit(Op::StoreLocal(error));
            self.emit(Op::Pop);
            self.emit(Op::LoadTrue);
            self.emit(Op::StoreLocal(failed));
            self.emit(Op::Pop);
            self.patch_jump(skip);

            // Share the normal and exceptional cleanup code, even when
            // finally contains nested try statements.
            self.compile_statement_block(fin);
            self.emit(Op::LoadLocal(failed));
            let ok = self.emit(Op::JumpIfFalse(0));
            self.emit(Op::LoadLocal(error));
            self.emit(Op::Throw);
            self.patch_jump(ok);
        }
        if let Some(slot) = result {
            self.emit(Op::LoadLocal(slot));
        }
        self.end_scope();
    }

    pub(super) fn compile_try_body(&mut self, body: &[Stmt], catch: Option<&CatchClause>, result: Option<u16>) {
        self.begin_scope();
        if let Some(cc) = catch {
            if let Some(ref param) = cc.param {
                self.compile_pattern_binding(param);
            } else {
                self.emit(Op::Pop);
            }
        }
        self.instantiate_block(body.iter());
        if let Some(slot) = result {
            self.compile_stmt_list_completion(body);
            self.emit(Op::StoreLocal(slot));
            self.emit(Op::Pop);
        } else {
            for stmt in body {
                self.compile_stmt(stmt);
            }
        }
        self.end_scope();
    }
}
