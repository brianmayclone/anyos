//! `eval(text)` called by its name sees the variables around the call
//! (ECMA-262, 19.2.1.1 PerformEval). The call passes a function that captures
//! all of them, and the text is compiled as if it stood inside that function.
use super::*;

/// Performs such a call: the callee, the function with the variables, and
/// the arguments.
pub(crate) const CALL: &str = "__evalInScope__";

impl Compiler {
    /// Whether the call `name(...)` may be a direct eval.
    pub(super) fn is_direct_eval(&self, name: &str) -> bool {
        name == "eval" && self.with_depth == 0
    }

    /// A function may need any variable around it if it calls eval, so it
    /// cannot wait for its first call.
    pub(super) fn mentions_eval(source: &SourceText) -> bool {
        source.outline().is_some_and(|outline| outline.free.iter().any(|name| name == "eval"))
    }

    pub(super) fn emit_direct_eval(&mut self, callee: &Expr, arguments: &[Expr]) {
        let ci = self.add_const(Constant::String(String::from(CALL).into()));
        self.emit(Op::LoadGlobal(ci));
        self.compile_expr(callee);
        self.emit_surroundings();
        for argument in arguments {
            self.compile_expr(argument);
        }
        self.emit(Op::Call(arguments.len() as u8 + 2));
    }

    /// Push an arrow function that captures every variable visible here.
    fn emit_surroundings(&mut self) {
        let mut names: Table<()> = Table::new();
        for scope in self.scopes.iter().rev() {
            for local in scope.locals.iter().filter(|local| !local.name.is_empty()) {
                names.add(&local.name);
            }
            for upvalue in &scope.upvalues {
                names.add(&upvalue.name);
            }
        }
        self.scopes.push(Scope::new());
        let current = self.scopes.len() - 1;
        for name in names.keys() {
            self.resolve_upvalue_in_scope(current, name);
        }
        let mut scope = self.scopes.pop().unwrap();
        scope.chunk.is_arrow = true;
        scope.chunk.strict = self.is_strict;
        scope.chunk.emit(Op::LoadUndefined);
        scope.chunk.emit(Op::Return);
        Self::describe_upvalues(&mut scope.chunk, &scope.upvalues);
        let ci = self.add_const(Constant::Function(Rc::new(scope.chunk)));
        self.emit(Op::Closure(ci));
    }

    /// Compile the text of a direct eval. `around` is the function that
    /// captured the variables, and the result reads them from its captures.
    pub(crate) fn compile_eval_within(&mut self, program: &Program, around: &Chunk) -> Chunk {
        self.is_strict = around.strict
            || matches!(program.body.first(), Some(Stmt::Expr(Expr::String(text))) if text == "use strict");
        // Strict code keeps even its `var` declarations to itself.
        self.top_level_bindings_global = !self.is_strict;
        self.around = Some(Self::captured_names(around));
        let mut chunk = self.compile_program(program, true);
        chunk.upvalues = around.upvalues.clone();
        chunk
    }

    /// The place of `name` among the variables around the text of an eval.
    pub(super) fn around_eval(&self, name: &str) -> Option<u16> {
        self.around.as_ref()?;
        self.scopes[0].upvalues.iter().position(|upvalue| upvalue.name == name).map(|at| at as u16)
    }

    /// `let`, `const` and `class` belong to the text alone.
    pub(super) fn predeclare_eval_locals(&mut self, body: &[Stmt]) {
        let mut names = Vec::new();
        for stmt in body {
            match stmt {
                Stmt::VarDecl { kind, decls } if *kind != VarKind::Var => for decl in decls {
                    let mut found: Vec<String> = Vec::new();
                    Self::collect_pattern_names(&decl.name, &mut found);
                    names.extend(found.into_iter().map(|name| (name, *kind != VarKind::Const)));
                },
                Stmt::ClassDecl { name, .. } => names.push((name.clone(), true)),
                _ => {}
            }
        }
        for (name, mutable) in names {
            if self.scope().resolve_local(&name).is_none() {
                self.scope_mut().add_local_with_flags(name, mutable, true);
            }
        }
    }

    /// Store a `var` or function of the outermost code.
    pub(super) fn emit_store_declared(&mut self, name: &str) {
        let op = match self.around_eval(name) {
            Some(at) => Op::StoreUpvalue(at),
            None => Op::StoreGlobal(self.add_const(Constant::String(String::from(name).into()))),
        };
        self.emit(op);
    }
}
