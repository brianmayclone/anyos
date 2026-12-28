//! Where a name lives: in a local, around the function or in the global object.
use super::*;

impl Compiler {
    /// Walk outer function scopes starting at `scope_idx - 1` looking for `name`.
    /// Returns the upvalue index in `scopes[scope_idx]` if found, None otherwise.
    /// Does not look into `scopes[0]` (the top-level script scope) as a local
    /// capture target — its `var` bindings are globals, but `let`/`const` there
    /// can still be captured.
    /// Collect all `var`-declared names from a statement list (for hoisting).
    /// Recurses into blocks, if/else, for, while, switch, try/catch etc.
    /// Does NOT recurse into nested function bodies (they have their own scope).
    /// Whether `let`, `const` or `class` directly in this body declares it.
    pub(super) fn declares_lexically(body: &[Stmt], wanted: &String) -> bool {
        body.iter().any(|stmt| match stmt {
            Stmt::VarDecl { kind, decls } if *kind != VarKind::Var => {
                let mut names: Vec<String> = Vec::new();
                for decl in decls {
                    Self::collect_pattern_names(&decl.name, &mut names);
                }
                names.contains(wanted)
            }
            Stmt::ClassDecl { name, .. } => name == wanted,
            _ => false,
        })
    }

    pub(super) fn collect_var_names(stmts: &[Stmt], out: &mut impl NameSink, sloppy: bool, outer: bool) {
        for stmt in stmts {
            Self::collect_var_names_stmt(stmt, out, sloppy, outer);
        }
    }

    pub(super) fn collect_var_names_stmt(stmt: &Stmt, out: &mut impl NameSink, sloppy: bool, outer: bool) {
        match stmt {
            Stmt::VarDecl { kind, decls } if *kind == VarKind::Var => {
                for decl in decls {
                    Self::collect_pattern_names(&decl.name, out);
                }
            }
            // Function declarations are also hoisted (ES2023 §10.2.11 step 28).
            Stmt::FunctionDecl {
                name,
                is_async,
                is_generator,
                ..
            } if outer || (sloppy && !*is_async && !*is_generator) => {
                out.add(name);
            }
            Stmt::Block(stmts) => {
                Self::collect_var_names(stmts, out, sloppy, false);
            }
            Stmt::If {
                consequent,
                alternate,
                ..
            } => {
                Self::collect_var_names_stmt(consequent, out, sloppy, false);
                if let Some(alt) = alternate {
                    Self::collect_var_names_stmt(alt, out, sloppy, false);
                }
            }
            Stmt::While { body, .. } | Stmt::DoWhile { body, .. } => {
                Self::collect_var_names_stmt(body, out, sloppy, false);
            }
            Stmt::For { init, body, .. } => {
                if let Some(init) = init {
                    if let ForInit::VarDecl { kind, decls } = init.as_ref() {
                        if *kind == VarKind::Var {
                            for decl in decls {
                                Self::collect_pattern_names(&decl.name, out);
                            }
                        }
                    }
                }
                Self::collect_var_names_stmt(body, out, sloppy, false);
            }
            Stmt::ForIn { left, body, .. } | Stmt::ForOf { left, body, .. } => {
                if let ForInit::VarDecl { kind, decls } = left.as_ref() {
                    if *kind == VarKind::Var {
                        for decl in decls {
                            Self::collect_pattern_names(&decl.name, out);
                        }
                    }
                }
                Self::collect_var_names_stmt(body, out, sloppy, false);
            }
            Stmt::Switch { cases, .. } => {
                for case in cases {
                    Self::collect_var_names(&case.consequent, out, sloppy, false);
                }
            }
            Stmt::Try {
                block,
                catch,
                finally,
            } => {
                Self::collect_var_names(block, out, sloppy, false);
                if let Some(c) = catch {
                    Self::collect_var_names(&c.body, out, sloppy, false);
                }
                if let Some(f) = finally {
                    Self::collect_var_names(f, out, sloppy, false);
                }
            }
            Stmt::Labeled { body, .. } | Stmt::With { body, .. } => {
                Self::collect_var_names_stmt(body, out, sloppy, false);
            }
            // Function declarations are hoisted separately (already handled).
            // Do NOT recurse into function bodies.
            _ => {}
        }
    }

    pub(crate) fn collect_pattern_names(pattern: &Pattern, out: &mut impl NameSink) {
        match pattern {
            Pattern::Ident(name) => {
                out.add(name);
            }
            Pattern::Array(elements) => {
                for elem in elements {
                    if let Some(p) = elem {
                        Self::collect_pattern_names(p, out);
                    }
                }
            }
            Pattern::Object(props) => {
                for prop in props {
                    Self::collect_pattern_names(&prop.value, out);
                }
            }
            Pattern::Assign(inner, _) => {
                Self::collect_pattern_names(inner, out);
            }
            Pattern::Rest(inner) => {
                Self::collect_pattern_names(inner, out);
            }
        }
    }

    pub(super) fn resolve_upvalue_in_scope(&mut self, scope_idx: usize, name: &str) -> Option<u16> {
        if scope_idx == 0 {
            return self.around_eval(name); // nothing above global scope
        }
        if scope_idx == 1 && self.outer.is_some() {
            return self.scopes[1].upvalues.iter().position(|uv| uv.name == name).map(|at| at as u16);
        }
        // Try as a direct local in the immediately enclosing scope.
        if let Some(local_slot) = self.scopes[scope_idx - 1].resolve_local(name) {
            // Mark the local as captured in the enclosing scope so the VM
            // allocates it as a shared Rc<RefCell> cell instead of a plain JsValue.
            let outer = &mut self.scopes[scope_idx - 1];
            while outer.captured.len() <= local_slot as usize {
                outer.captured.push(false);
            }
            outer.captured[local_slot as usize] = true;
            let mutable = outer
                .locals
                .get(local_slot as usize)
                .map(|l| l.mutable)
                .unwrap_or(true);
            let starts_tdz = outer
                .locals
                .get(local_slot as usize)
                .map(|l| l.starts_tdz)
                .unwrap_or(false);
            return Some(self.add_upvalue(scope_idx, name, true, local_slot, mutable, starts_tdz));
        }
        // Recurse: try as an upvalue of the immediately enclosing scope.
        if let Some(outer_uv) = self.resolve_upvalue_in_scope(scope_idx - 1, name) {
            let mutable = self.scopes[scope_idx - 1]
                .upvalues
                .get(outer_uv as usize)
                .map(|uv| uv.mutable)
                .unwrap_or(true);
            let starts_tdz = self.scopes[scope_idx - 1]
                .upvalues
                .get(outer_uv as usize)
                .map(|uv| uv.starts_tdz)
                .unwrap_or(false);
            return Some(self.add_upvalue(scope_idx, name, false, outer_uv, mutable, starts_tdz));
        }
        None
    }

    /// Add (or deduplicate) an upvalue descriptor in `scopes[scope_idx]`.
    pub(super) fn add_upvalue(
        &mut self,
        scope_idx: usize,
        name: &str,
        is_local: bool,
        index: u16,
        mutable: bool,
        starts_tdz: bool,
    ) -> u16 {
        for (i, uv) in self.scopes[scope_idx].upvalues.iter().enumerate() {
            if uv.name == name {
                return i as u16;
            }
        }
        let idx = self.scopes[scope_idx].upvalues.len() as u16;
        self.scopes[scope_idx].upvalues.push(UpvalueDesc {
            name: String::from(name),
            is_local,
            index,
            mutable,
            starts_tdz,
        });
        idx
    }

    /// Resolve `name` from the current (innermost) scope, returning how to access it.
    pub(super) fn resolve_name(&mut self, name: &str) -> NameLookup {
        if let Some(slot) = self.scopes.last().unwrap().resolve_local(name) {
            return NameLookup::Local(slot);
        }
        let current = self.scopes.len() - 1;
        if current >= 1 || self.around.is_some() {
            if let Some(uv_idx) = self.resolve_upvalue_in_scope(current, name) {
                return NameLookup::Upvalue(uv_idx);
            }
        }
        NameLookup::Global
    }

    /// Resolve a name for a lookup at run time, so that closures capture it.
    pub(super) fn local_hint(&mut self, name: &str) -> u16 {
        match self.resolve_name(name) {
            NameLookup::Local(slot) => slot,
            _ => crate::bytecode::NO_LOCAL,
        }
    }

    /// Whether no `with` object stands between this code and the binding.
    /// Such a name never reads or writes the object.
    pub(super) fn declared_inside_with(&self, name: &str) -> bool {
        for scope in self.scopes.iter().rev() {
            if let Some(slot) = scope.resolve_local(name) {
                return slot as usize >= scope.with_base.unwrap_or(0);
            }
            if scope.with_base.is_some() {
                return false;
            }
        }
        false
    }

    /// Emit a load for `name` using the appropriate opcode.
    pub(super) fn emit_load_name(&mut self, name: &str) {
        if self.with_depth > 0 && !self.declared_inside_with(name) {
            // Even inside `with`, lexical resolution for locals/upvalues must
            // still be recorded so the runtime LoadName path can see captured
            // bindings after checking the object environment first.
            let hint = self.local_hint(name);
            let ci = self.add_const(Constant::String(name.to_string().into()));
            self.emit(Op::LoadName(ci, hint));
            return;
        }
        match self.resolve_name(name) {
            NameLookup::Local(slot) => self.load_local_checked(slot),
            NameLookup::Upvalue(idx) => {
                self.emit(Op::LoadUpvalue(idx));
            }
            NameLookup::Global => {
                let ci = self.add_const(Constant::String(name.to_string().into()));
                self.emit(Op::LoadGlobal(ci));
            }
        }
    }

    /// Store opcodes peek at the operand. The value is already the
    /// assignment result, including after a logical assignment.
    pub(super) fn emit_store_name(&mut self, name: &str) {
        // Resolve even under with: closures must capture the outer binding.
        let binding = self.resolve_name(name);
        let store = if self.with_depth > 0 && !self.declared_inside_with(name) {
            Op::StoreName(self.add_const(Constant::String(name.to_string().into())), self.local_hint(name))
        } else {
            if self.ignores_store(&binding) {
                return;
            }
            match binding {
                NameLookup::Local(slot) => return self.store_local_checked(slot),
                NameLookup::Upvalue(idx) => Op::StoreUpvalue(idx),
                NameLookup::Global => {
                    Op::StoreGlobal(self.add_const(Constant::String(name.to_string().into())))
                }
            }
        };
        self.emit(store);
    }

    /// Assigning to the own name of a function expression does nothing, except
    /// that strict code throws. Constants always throw. They are the only
    /// others that can not change, and wait for their declaration.
    /// https://tc39.es/ecma262/#sec-runtime-semantics-instantiateordinaryfunctionexpression
    pub(super) fn ignores_store(&self, binding: &NameLookup) -> bool {
        !self.is_strict && match *binding {
            NameLookup::Local(slot) => self.scope().locals.get(slot as usize).is_some_and(|it| !it.mutable && !it.starts_tdz),
            NameLookup::Upvalue(at) => self.scope().upvalues.get(at as usize).is_some_and(|it| !it.mutable && !it.starts_tdz),
            NameLookup::Global => false,
        }
    }
}
