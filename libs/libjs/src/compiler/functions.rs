//! Functions, also those that wait for their first call.
use super::*;

impl Compiler {
    pub(super) fn compile_function(
        &mut self,
        name: Option<&String>,
        params: &[Param],
        body: &[Stmt],
        is_async: bool,
    ) {
        self.compile_function_full(name, params, body, is_async, false, false);
    }

    pub(super) fn compile_function_gen(
        &mut self,
        name: Option<&String>,
        params: &[Param],
        body: &[Stmt],
        is_async: bool,
        is_generator: bool,
    ) {
        self.compile_function_full(name, params, body, is_async, false, is_generator);
    }

    pub(super) fn compile_function_named_expr(
        &mut self,
        name: Option<&String>,
        params: &[Param],
        body: &[Stmt],
        is_async: bool,
    ) {
        self.compile_function_full(name, params, body, is_async, true, false);
    }

    pub(super) fn compile_function_named_expr_gen(
        &mut self,
        name: Option<&String>,
        params: &[Param],
        body: &[Stmt],
        is_async: bool,
        is_generator: bool,
    ) {
        self.compile_function_full(name, params, body, is_async, true, is_generator);
    }

    pub(super) fn compile_function_full(
        &mut self,
        name: Option<&String>,
        params: &[Param],
        body: &[Stmt],
        is_async: bool,
        named_expr: bool,
        is_generator: bool,
    ) {
        self.compile_function_impl(
            name,
            params,
            body,
            is_async,
            named_expr,
            is_generator,
            false,
        );
    }

    pub(super) fn compile_arrow(&mut self, params: &[Param], body: &[Stmt], is_async: bool) {
        self.compile_function_impl(None, params, body, is_async, false, false, true);
    }

    /// Names a function declares at the top of its body.
    pub(crate) fn collect_function_names(body: &[Stmt], out: &mut impl NameSink) {
        // Strict rules, as they hoist fewer functions out of blocks.
        Self::collect_var_names(body, out, false, true);
        for stmt in body {
            match stmt {
                Stmt::VarDecl { kind: VarKind::Let | VarKind::Const, decls } => {
                    decls.iter().for_each(|decl| Self::collect_pattern_names(&decl.name, out));
                }
                Stmt::ClassDecl { name, .. } => out.add(name),
                _ => {}
            }
        }
    }

    /// Leave a function for its first call. It captures its surroundings now.
    pub(super) fn postpone_function(&mut self, mut chunk: Chunk, named_expr: bool) {
        self.scopes.push(Scope::new());
        let current = self.scopes.len() - 1;
        let source = chunk.source.clone();
        for name in source.outline().iter().flat_map(|outline| &outline.free) {
            self.resolve_upvalue_in_scope(current, name);
            if name == "super" {
                self.capture_super(current);
            }
        }
        let upvalues = self.scopes.pop().unwrap().upvalues;
        Self::describe_upvalues(&mut chunk, &upvalues);
        chunk.pending = Some(Rc::new(Pending {
            named_expr,
            is_strict: self.is_strict,
            super_base: self.super_base,
            compiled: Default::default(),
        }));
        let ci = self.add_const(Constant::Function(Rc::new(chunk)));
        self.emit(Op::Closure(ci));
    }

    /// Compile a function that waited for its first call.
    pub(crate) fn compile_pending(chunk: &Chunk, pending: &Pending) -> Rc<Chunk> {
        let (params, body) = crate::parser::Parser::function(&chunk.source);
        let mut compiler = Compiler::new();
        compiler.is_strict = pending.is_strict;
        compiler.super_base = pending.super_base;
        compiler.scopes.push(Scope::new());
        compiler.outer = Some(Self::captured_names(chunk));
        let name = chunk.name.as_ref().map(|name| String::from(name.as_str()));
        compiler.compile_function_impl(
            name.as_ref(), &params, &body, chunk.is_async, pending.named_expr, chunk.is_generator, chunk.is_arrow,
        );
        let function = compiler.scopes.pop().unwrap().chunk.constants.into_iter().rev().find_map(|constant| match constant {
            Constant::Function(function) => Some(function),
            _ => None,
        });
        let mut function = function.unwrap_or_else(|| Rc::new(Chunk::new()));
        if let Some(chunk_mut) = Rc::get_mut(&mut function) {
            chunk_mut.source = chunk.source.clone();
        }
        function
    }

    /// What `describe_upvalues` wrote.
    pub(super) fn captured_names(chunk: &Chunk) -> Vec<UpvalueDesc> {
        (0..chunk.upvalues.len()).map(|at| UpvalueDesc {
            name: chunk.upvalue_names[at].clone(),
            is_local: chunk.upvalues[at].is_local,
            index: chunk.upvalues[at].index,
            mutable: chunk.upvalue_mutable[at],
            starts_tdz: chunk.upvalue_starts_tdz[at],
        }).collect()
    }

    pub(super) fn describe_upvalues(chunk: &mut Chunk, upvalues: &[UpvalueDesc]) {
        chunk.upvalue_names = upvalues.iter().map(|uv| uv.name.clone()).collect();
        chunk.upvalue_mutable = upvalues.iter().map(|uv| uv.mutable).collect();
        chunk.upvalue_starts_tdz = upvalues.iter().map(|uv| uv.starts_tdz).collect();
        chunk.upvalues = upvalues.iter().map(|uv| UpvalueRef { is_local: uv.is_local, index: uv.index }).collect();
    }

    pub(super) fn compile_function_impl(
        &mut self,
        name: Option<&String>,
        params: &[Param],
        body: &[Stmt],
        is_async: bool,
        named_expr: bool,
        is_generator: bool,
        is_arrow: bool,
    ) {
        // Only the constructor and arrow functions in it can call `super()`.
        let own = self.fields_of_next.take();
        let around = self.fields.clone();
        if !is_arrow {
            self.fields = own;
        }
        self.compile_function_body(name, params, body, is_async, named_expr, is_generator, is_arrow);
        self.fields = around;
    }

    pub(super) fn compile_function_body(
        &mut self,
        name: Option<&String>,
        params: &[Param],
        body: &[Stmt],
        is_async: bool,
        named_expr: bool,
        is_generator: bool,
        is_arrow: bool,
    ) {
        let source = core::mem::take(&mut self.pending_source);
        let postponed = source.outline().is_some() && self.fields.is_none() && self.with_depth == 0 && !self.eager && !Self::mentions_eval(&source);
        // Detect strict mode early (before param validation) — check if body
        // starts with "use strict" directive (ES2023 §10.2.1 step 4).
        let fn_strict = self.is_strict
            || matches!(
                body.first(),
                Some(Stmt::Expr(Expr::String(ref s))) if s == "use strict"
            );

        // ES2023 §14.1.2 Static Semantics: Early Errors — strict mode param checks.
        // These are Early Errors: the script must fail at parse/compile time.
        if fn_strict {
            let mut seen_params: Vec<String> = Vec::new();
            for param in params {
                let names = Self::collect_param_names(&param.pattern);
                for pname in &names {
                    if seen_params.contains(pname) {
                        // Emit throw in the OUTER scope (Early Error).
                        let msg = alloc::format!(
                            "Duplicate parameter name '{}' not allowed in strict mode",
                            pname
                        );
                        self.emit_throw_syntax_error(&msg);
                        // Still need to push something on the stack for the Closure slot.
                        self.emit(Op::LoadUndefined);
                        return;
                    }
                    if pname == "eval" || pname == "arguments" {
                        let msg = alloc::format!(
                            "'{}' cannot be used as a parameter name in strict mode",
                            pname
                        );
                        self.emit_throw_syntax_error(&msg);
                        self.emit(Op::LoadUndefined);
                        return;
                    }
                    seen_params.push(pname.clone());
                }
            }
        }

        // Save and reset binding_is_global — inside a function body,
        // all bindings (params, var decls, destructuring) must be local,
        // not global.  Without this, destructuring params like ([e,t,n,r])
        // in a top-level arrow would emit StoreGlobal instead of StoreLocal.
        let prev_binding_is_global = self.binding_is_global;
        self.binding_is_global = false;

        let mut func_scope = Scope::new();
        func_scope.chunk.name = name.cloned().map(Into::into);
        func_scope.chunk.is_generator = is_generator;
        func_scope.chunk.is_arrow = is_arrow;
        func_scope.chunk.is_async = is_async;
        func_scope.chunk.source = source;
        // ES2023 §10.2.8: function.length = number of params before the first
        // one with a default value, excluding rest parameters.
        let formal_length = params
            .iter()
            .take_while(|p| !p.is_rest && p.default.is_none())
            .count();
        func_scope.chunk.param_count = formal_length as u16;
        if postponed {
            func_scope.chunk.strict = fn_strict;
            self.postpone_function(func_scope.chunk, named_expr);
            self.binding_is_global = prev_binding_is_global;
            return;
        }
        if self.scopes.len() == 1 {
            func_scope.upvalues = self.outer.as_mut().map(core::mem::take).unwrap_or_default();
        }

        // Find the rest parameter (last param with is_rest=true), if any.
        let rest_param_idx = params.iter().position(|p| p.is_rest);

        // Add regular (non-rest) params as locals.
        // For destructuring params (Array/Object patterns), add a synthetic local
        // that receives the argument value; destructuring happens in the prologue.
        let mut destr_params: Vec<(u16, Pattern)> = Vec::new();
        for param in params {
            if param.is_rest {
                continue;
            }
            match &param.pattern {
                Pattern::Ident(ref n) => {
                    func_scope.add_local(n.clone());
                }
                pat @ (Pattern::Array(_) | Pattern::Object(_) | Pattern::Assign(_, _)) => {
                    let slot = func_scope.add_local(format!("__destr_{}", destr_params.len()).into());
                    destr_params.push((slot, pat.clone()));
                }
                _ => {
                    func_scope.add_local(format!("__destr_{}", destr_params.len()).into());
                }
            }
        }

        func_scope.chunk.parameter_slots = func_scope.chunk.local_count;

        // Reserve a local for the rest param (holds an array of trailing args).
        let rest_slot: Option<u16> = if let Some(ri) = rest_param_idx {
            let slot = match &params[ri].pattern {
                Pattern::Ident(n) => func_scope.add_local(n.clone()),
                // `(...[first, second])` takes the array apart in the prologue.
                pattern => {
                    let slot = func_scope.add_local("__destr_rest".into());
                    destr_params.push((slot, pattern.clone()));
                    slot
                }
            };
            Some(slot)
        } else {
            None
        };

        // Reserve a local for `arguments` (array of all call args). Arrow
        // functions see the one around them: no script can name their slot.
        let arguments_slot = func_scope.add_local(String::from(if is_arrow { "" } else { "arguments" }));

        let mut hoisted: Table<()> = Table::new();
        Self::collect_var_names(body, &mut hoisted, !fn_strict, true);

        // Reserve a local for the function's own name (named function
        // expressions). Everything declared inside goes before that name.
        let own_name = name.filter(|own| {
            named_expr && own.as_str() != "arguments" && !hoisted.contains_key(own.as_str())
                && !params.iter().any(|param| Self::collect_param_names(&param.pattern).contains(own))
                && !Self::declares_lexically(body, own)
        });
        let self_name_slot = own_name.map(|own| func_scope.add_local_with_flags(own.clone(), false, false));

        self.scopes.push(func_scope);

        // ── Function prologue ──

        let rest_start = rest_param_idx.unwrap_or(params.len()) as u16;
        self.emit(Op::LoadArgumentsObject);
        self.emit(Op::StoreLocal(arguments_slot));
        // StoreLocal peeks; we still have the array on stack — pop it.
        self.emit(Op::Pop);

        let after_arguments = self.scopes.last().unwrap().chunk.code.len();

        // 2. Build rest array from args[rest_start..] if there's a rest param.
        if let Some(slot) = rest_slot {
            self.emit(Op::LoadArgsArray(rest_start));
            self.emit(Op::StoreLocal(slot));
            self.emit(Op::Pop);
        }

        // 3. For named function expressions, store self-reference in the name local.
        if let Some(slot) = self_name_slot {
            self.emit(Op::LoadSelf);
            self.emit(Op::InitLocal(slot));
            self.emit(Op::Pop);
        }

        // 4. Compile default parameter values for regular params.
        for (i, param) in params.iter().filter(|p| !p.is_rest).enumerate() {
            if let Some(ref default) = param.default {
                self.emit(Op::LoadLocal(i as u16));
                self.emit(Op::LoadUndefined);
                self.emit(Op::StrictEq);
                let skip = self.emit(Op::JumpIfFalse(0));
                if let Pattern::Ident(ref pname) = param.pattern {
                    self.compile_expr_with_name(default, pname);
                } else {
                    self.compile_expr(default);
                }
                self.emit(Op::StoreLocal(i as u16));
                self.emit(Op::Pop);
                self.patch_jump(skip);
            }
        }

        // 5. Destructure non-ident params (array/object patterns).
        for (slot, pat) in &destr_params {
            self.emit(Op::LoadLocal(*slot));
            match pat {
                Pattern::Array(elements) => {
                    self.compile_array_destructure(elements);
                }
                Pattern::Object(props) => {
                    self.compile_object_destructure(props);
                }
                Pattern::Assign(inner, default) => {
                    // param with default: if undefined, use default
                    self.emit(Op::Dup);
                    self.emit(Op::LoadUndefined);
                    self.emit(Op::StrictEq);
                    let skip = self.emit(Op::JumpIfFalse(0));
                    self.emit(Op::Pop); // pop undefined value
                    if let Pattern::Ident(ref name) = **inner {
                        self.compile_expr_with_name(default, name);
                    } else {
                        self.compile_expr(default);
                    }
                    self.patch_jump(skip);
                    self.compile_pattern_binding(inner);
                }
                _ => {
                    self.emit(Op::Pop);
                }
            }
        }

        // Detect "use strict" at the beginning of function body
        let prev_strict = self.is_strict;
        if let Some(Stmt::Expr(Expr::String(ref s))) = body.first() {
            if s == "use strict" {
                self.is_strict = true;
            }
        }

        // ── Var hoisting (ES2023 §10.2.11) ──
        // Pre-scan the body for `var` declarations and register their names as
        // locals BEFORE compiling the body.  This ensures that nested functions
        // (which may reference these variables before the `var` statement is
        // reached) resolve them as upvalues instead of globals.
        // `let`/`const` are NOT hoisted this way (they use TDZ semantics).
        {
            for name in hoisted.keys() {
                // Only add if not already a local (e.g. param with the same name).
                if self.scope().resolve_local(name).is_none() {
                    self.scope_mut().add_local(name.as_str().into());
                }
            }
        }

        // ── Lexical name pre-allocation ──
        // Pre-allocate locals for top-level lexical bindings in this function
        // body. While `let`/`const`/`class` are NOT value-hoisted (TDZ semantics),
        // their NAMES must be registered before nested function/arrow/class
        // compilation so closures can capture them as upvalues.
        // Example: `Object.defineProperty(exports, "V", { get: () => Logger }); class Logger {}`
        // Without this, the getter closure resolves `Logger` as a global and
        // later returns `undefined`.
        // Only top-level declarations (not nested in blocks) are pre-allocated,
        // matching function declaration hoisting scope.
        for s in body.iter() {
            match s {
                Stmt::VarDecl { kind, decls } => {
                    if *kind == VarKind::Let || *kind == VarKind::Const {
                        for decl in decls {
                            let mut names: Vec<String> = Vec::new();
                            Self::collect_pattern_names(&decl.name, &mut names);
                            for name in names {
                                if self.scope().resolve_local(&name).is_none() {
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
                Stmt::ClassDecl { name, .. } => {
                    if self.scope().resolve_local(name).is_none() {
                        self.scope_mut()
                            .add_local_with_flags(name.clone(), true, true);
                    }
                }
                _ => {}
            }
        }

        // ── Function declaration value hoisting (ES2023 §10.2.11 step 28) ──
        // Function declarations are fully hoisted: both name AND value are
        // available from the start of the scope.  Compile them first so that
        // code appearing before the declaration can call the function.
        for s in body.iter() {
            if let Stmt::FunctionDecl {
                name,
                params,
                body: fn_body,
                is_async,
                is_generator,
                source,
            } = s
            {
                self.pending_source = source.clone();
                self.compile_function_gen(Some(name), params, fn_body, *is_async, *is_generator);
                // Store into the pre-allocated hoisted slot.
                let slot = self
                    .scope()
                    .resolve_local(name)
                    .unwrap_or_else(|| self.scope_mut().add_local(name.clone()));
                self.emit(Op::StoreLocal(slot));
                self.emit(Op::Pop);
            }
        }

        if is_generator {
            self.emit(Op::GeneratorStart);
        }

        for s in body {
            self.compile_stmt(s);
        }

        let fn_effective_strict = self.is_strict;

        // Restore strict mode state
        self.is_strict = prev_strict;

        // Return already wraps async results in a promise. An implicit
        // return must not create an extra await checkpoint.
        self.emit(Op::LoadUndefined);
        self.emit(Op::Return);

        let func_scope = self.scopes.pop().unwrap();
        let mut func_chunk = func_scope.chunk;
        func_chunk.strict = fn_effective_strict;
        func_chunk.captured_locals = func_scope.captured;
        // A call usually needs only the formal parameter slots. Skip building
        // the arguments object and retaining an extra copy of every argument
        // when no instruction or closure can observe it. Keep offsets intact
        // for branches, exception handlers and source locations.
        let unobserved = after_arguments == 3
            && (is_arrow || !func_chunk.captured_locals[arguments_slot as usize]
            && !func_chunk.code[after_arguments..].iter().any(|op| match op {
                Op::LoadLocal(s) | Op::LoadUpdateLocal { slot: s, .. }
                | Op::StoreLocal(s) | Op::InitLocal(s)
                | Op::CloneLocal(s) | Op::ResetLocal(s) => *s == arguments_slot,
                Op::EnterWith | Op::LoadArgumentsObject => true,
                _ => false,
            })
            && !func_chunk.constants.iter().any(|c| {
                matches!(c, Constant::String(name) if name == "eval" || name == "arguments")
            }));
        if unobserved && !is_generator && rest_slot.is_none() {
            func_chunk.call_entry = after_arguments;
        } else if unobserved {
            // Only the rest array reads the arguments: nothing sees the object.
            func_chunk.code[0] = Op::LoadUndefined;
        }
        func_chunk.local_mutable = func_scope.locals.iter().map(|l| l.mutable).collect();
        func_chunk.local_starts_tdz = func_scope.locals.iter().map(|l| l.starts_tdz).collect();
        func_chunk.special_locals = Some(
            (0..func_chunk.local_count)
                .filter(|&at| {
                    func_chunk.captured_locals.get(at as usize) == Some(&true)
                        || func_chunk.local_starts_tdz.get(at as usize) == Some(&true)
                })
                .collect(),
        );
        func_chunk.local_names = func_scope.locals.iter().map(|l| l.name.clone()).collect();
        // Copy upvalue descriptors into the chunk so the VM knows how to capture them.
        Self::describe_upvalues(&mut func_chunk, &func_scope.upvalues);
        let ci = self.add_const(Constant::Function(Rc::new(func_chunk)));
        self.emit(Op::Closure(ci));

        // Restore binding_is_global to the value before entering this function.
        self.binding_is_global = prev_binding_is_global;
    }

    /// Mark the last compiled function (most recent Constant::Function) as a class constructor.
    pub(super) fn mark_last_function_as_class_constructor(&mut self) {
        let consts = &mut self.scope_mut().chunk.constants;
        for c in consts.iter_mut().rev() {
            if let Constant::Function(ref mut chunk) = c {
                let chunk = Rc::make_mut(chunk);
                chunk.is_class_constructor = true;
                chunk.strict = true; // Class bodies are always strict
                break;
            }
        }
    }
}
