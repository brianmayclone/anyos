//! Compiles JavaScript AST into bytecode.

mod assignments;
mod chain;
mod classes;
mod completion;
mod direct_eval;
mod expressions;
mod functions;
mod handlers;
mod jumps;
#[cfg(all(test, feature = "host"))]
mod lazy_tests;
mod literals;
mod loops;
mod names;
mod patterns;
mod supers;
pub(crate) mod modules;
pub(crate) use direct_eval::CALL as DIRECT_EVAL;

use alloc::collections::BTreeMap;
use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use crate::name::Name as String;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use crate::ast::*;
use crate::bytecode::{AsyncStep, Chunk, Constant, Op, Pending, SuperBase, UpvalueRef};
use crate::table::Table;

/// Collects declared names once each, in source order. Bundles declare
/// thousands of variables in one function and need the indexed form.
pub(crate) trait NameSink {
    fn add(&mut self, name: &String);
}

impl NameSink for Vec<String> {
    fn add(&mut self, name: &String) {
        if !self.contains(name) {
            self.push(name.clone());
        }
    }
}

impl NameSink for Table<()> {
    fn add(&mut self, name: &String) {
        if !self.contains_key(name) {
            self.insert(name.clone().into(), ());
        }
    }
}

/// How a name was resolved during compilation.
enum NameLookup {
    Local(u16),
    Upvalue(u16),
    Global,
}

/// A key an object pattern has read, which its rest element leaves out.
enum TakenKey {
    Name(String),
    /// The local that holds the value of a computed key.
    Slot(u16),
}

impl TakenKey {
    fn slot(&self) -> Option<u16> {
        match self {
            Self::Name(_) => None,
            Self::Slot(slot) => Some(*slot),
        }
    }
}

/// Descriptor for a variable captured from an enclosing function scope.
struct UpvalueDesc {
    name: String,
    /// If true, captures from the enclosing function's local slot `index`.
    /// If false, captures from the enclosing function's upvalue slot `index`.
    is_local: bool,
    index: u16,
    mutable: bool,
    starts_tdz: bool,
}

/// A label around the current statement (ES2023 §14.13).
struct LabelEntry {
    name: String,
    try_depth: usize,
    /// Number of loops and switches around the labelled statement.
    jump_depth: usize,
    /// The label belongs to the loop at `jump_depth`, which then takes both
    /// `break label` and `continue label`.
    is_iteration: bool,
    /// Forward jumps of `break label` out of any other statement.
    breaks: Vec<usize>,
}

/// A loop or switch that `break` and `continue` refer to.
struct JumpScope {
    try_depth: usize,
    /// A switch only owns `break`.
    is_loop: bool,
    held: Held,
    /// Forward jumps to patch.
    breaks: Vec<usize>,
    continues: Vec<usize>,
    /// Where `continue` goes if that place comes before the body.
    continue_target: Option<usize>,
}

/// What a loop or switch keeps on the stack while its body runs.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Nothing,
    Value,
    Iterator,
    AsyncIterator,
}

/// Compiler state for a single scope/function.
struct Scope {
    chunk: Chunk,
    /// Hash of each pooled constant to its first index, so that a bundle's
    /// outer function does not scan tens of thousands of names per use.
    constants: BTreeMap<u64, u32>,
    locals: Vec<Local>,
    /// Hash of a name to its newest slot. Only kept for large functions,
    /// see INDEXED_LOCALS. Older slots follow through `Local::older`.
    names: BTreeMap<u64, u16>,
    /// Upvalues captured by this function from enclosing function scopes.
    upvalues: Vec<UpvalueDesc>,
    scope_depth: u32,
    /// Active exception handlers, innermost last. Catch handlers have
    /// no cleanup body but must still be removed on a jump.
    pending_finallies: Vec<Cleanup>,
    /// Loops and switches around the current statement, innermost last.
    jump_scopes: Vec<JumpScope>,
    /// Stack of active labels (ES2023 §14.13).  Pushed on entry to a
    /// `Labeled` statement, popped on exit.  `break label` / `continue label`
    /// search this stack to find the right jump target.
    label_stack: Vec<LabelEntry>,
    /// Per-local-slot flag: true when an inner closure captures this local.
    /// Built up during compilation as inner functions are encountered.
    captured: Vec<bool>,
    /// First slot declared inside the innermost `with` of this function.
    with_base: Option<usize>,
    /// Slots of the blocks a jump is leaving. The finally body compiled at
    /// the jump does not see them.
    left_blocks: Vec<core::ops::Range<usize>>,
}

/// What a jump out of a protected region has to do.
enum Cleanup {
    /// Run the finally body, empty for a plain catch. The number of bindings
    /// in scope at the try statement tells what the body can see.
    Finally(Vec<Stmt>, usize),
    LeaveWith,
}

struct Local {
    name: String,
    /// Next older slot whose name has the same hash.
    older: Option<u16>,
    reset_at_entry: bool,
    depth: u32,
    mutable: bool,
    starts_tdz: bool,
    /// Code compiled from here on runs after the initialization.
    initialized: bool,
    /// Declared in a switch, where a case can skip the declaration.
    skippable: bool,
}

/// Bundles declare thousands of names in one function and refer to them from
/// every nested one. Smaller functions are faster to scan.
const INDEXED_LOCALS: usize = 24;

impl Scope {
    fn new() -> Self {
        Scope {
            chunk: Chunk::new(),
            constants: BTreeMap::new(),
            locals: Vec::new(),
            names: BTreeMap::new(),
            upvalues: Vec::new(),
            scope_depth: 0,
            pending_finallies: Vec::new(),
            jump_scopes: Vec::new(),
            label_stack: Vec::new(),
            captured: Vec::new(),
            with_base: None,
            left_blocks: Vec::new(),
        }
    }

    fn find_local(&self, name: &str, accept: impl Fn(&Local) -> bool) -> Option<u16> {
        let visible = |slot: usize| !self.left_blocks.iter().any(|left| left.contains(&slot));
        if self.locals.len() < INDEXED_LOCALS {
            return (0..self.locals.len()).rev().find(|&slot| {
                let local = &self.locals[slot];
                local.name == name && accept(local) && visible(slot)
            }).map(|slot| slot as u16);
        }
        let mut next = self.names.get(&crate::bytecode::name_hash(name)).copied();
        while let Some(slot) = next {
            let local = &self.locals[slot as usize];
            if local.name == name && accept(local) && visible(slot as usize) {
                return Some(slot);
            }
            next = local.older;
        }
        None
    }

    fn index_local(&mut self, slot: u16) {
        let local = &mut self.locals[slot as usize];
        local.older = self.names.insert(crate::bytecode::name_hash(&local.name), slot);
    }

    fn pop_local(&mut self) {
        let indexed = self.locals.len() >= INDEXED_LOCALS;
        let Some(local) = self.locals.pop() else { return };
        if !indexed {
            return;
        }
        if self.locals.len() < INDEXED_LOCALS {
            self.names.clear();
            return;
        }
        let hash = crate::bytecode::name_hash(&local.name);
        match local.older {
            Some(slot) => self.names.insert(hash, slot),
            None => self.names.remove(&hash),
        };
    }

    fn resolve_local(&self, name: &str) -> Option<u16> {
        self.find_local(name, |_| true)
    }

    fn resolve_local_at_current_depth(&self, name: &str) -> Option<u16> {
        self.find_local(name, |local| local.depth == self.scope_depth)
    }

    fn add_local(&mut self, name: String) -> u16 {
        // A previous block may have captured the physical slot. Plain
        // bindings (notably catch parameters) need a fresh cell just as
        // lexical declarations do, even on an exceptional control path.
        let reused = self.captured.get(self.locals.len()) == Some(&true);
        let slot = self.add_local_with_flags(name, true, false);
        if reused {
            self.chunk.emit(Op::ResetLocal(slot));
        }
        slot
    }

    fn add_local_with_flags(&mut self, name: String, mutable: bool, starts_tdz: bool) -> u16 {
        let idx = self.locals.len() as u16;
        self.locals.push(Local {
            name,
            reset_at_entry: false,
            depth: self.scope_depth,
            mutable,
            starts_tdz,
            initialized: false,
            skippable: false,
            older: None,
        });
        if self.locals.len() == INDEXED_LOCALS {
            for slot in 0..=idx {
                self.index_local(slot);
            }
        } else if self.locals.len() > INDEXED_LOCALS {
            self.index_local(idx);
        }
        // Keep captured vec in sync with locals.
        while self.captured.len() <= idx as usize {
            self.captured.push(false);
        }
        if idx + 1 > self.chunk.local_count {
            self.chunk.local_count = idx + 1;
        }
        idx
    }
}

pub struct Compiler {
    scopes: Vec<Scope>,
    /// Set to `true` while compiling a top-level `var` binding so that
    /// `bind_ident` and `compile_pattern_binding` emit StoreGlobal instead
    /// of StoreLocal.  Mirrors JavaScript's var-hoisting-to-global behaviour.
    binding_is_global: bool,
    /// True if the current compilation is in strict mode (`"use strict"` directive).
    pub is_strict: bool,
    /// Classic browser scripts share top-level declarations through the global
    /// object across <script> tags. ES modules keep top-level names private to
    /// the module environment.
    top_level_bindings_global: bool,
    /// Nesting depth of `with` statements (>0 means we're inside a `with` block).
    with_depth: u32,
    /// Lexical home for super property reads, inherited by arrow functions.
    super_base: SuperBase,
    /// Fields that `super()` sets here, and those of the constructor that
    /// comes next.
    fields: Option<Rc<Stmt>>,
    fields_of_next: Option<Rc<Stmt>>,
    /// Source of the function or class compiled next.
    pending_source: SourceText,
    /// Names used so far. All functions share one copy of each.
    names: Table<()>,
    /// What a function compiled on its own takes from its surroundings.
    /// Its first scope then stands for all of them.
    outer: Option<Vec<UpvalueDesc>>,
    /// The variables around the text of a direct eval, until it is compiled.
    around: Option<Vec<UpvalueDesc>>,
    /// Compile every function at once.
    pub(crate) eager: bool,
}

impl Compiler {
    fn is_strict_poisoned_ident(name: &str) -> bool {
        name == "eval" || name == "arguments"
    }

    fn mangle_private_name(name: &str) -> String {
        alloc::format!("{}{name}", crate::value::PRIVATE_SLOT).into()
    }

    pub fn new() -> Self {
        Compiler {
            scopes: Vec::new(),
            is_strict: false,
            top_level_bindings_global: true,
            binding_is_global: false,
            with_depth: 0,
            super_base: SuperBase::Instance,
            fields: None,
            fields_of_next: None,
            pending_source: SourceText::default(),
            names: Table::new(),
            outer: None,
            around: None,
            eager: false,
        }
    }

    /// Returns true when we are at the outermost (global) function scope,
    /// i.e. not inside any compiled function body.
    fn is_global_scope(&self) -> bool {
        self.scopes.len() == 1
    }

    /// Extract the declared name(s) from a statement (for `export` declarations).
    fn jump_scope(&mut self) -> &mut JumpScope {
        self.scope_mut().jump_scopes.last_mut().unwrap()
    }

    /// Emit a variable binding for `name`.  If `self.binding_is_global` the
    /// variable is stored in the global environment (StoreGlobal); otherwise
    /// it is allocated as a stack local (StoreLocal).  Either way the value
    /// is popped from the stack afterwards.
    fn bind_ident(&mut self, name: &str) {
        if self.binding_is_global {
            self.emit_store_declared(name);
            self.emit(Op::Pop);
        } else {
            let slot = self.scope_mut().add_local(name.into());
            self.emit(Op::StoreLocal(slot));
            self.emit(Op::Pop);
        }
    }

    /// Like `bind_ident`, but reuses an existing local slot if available.
    /// Used for `var` declarations which may have been pre-allocated by
    /// var-hoisting.  `let`/`const` must NOT use this (they need fresh slots
    /// for block scoping and TDZ).
    fn bind_ident_var(&mut self, name: &str) {
        if self.binding_is_global {
            self.emit_store_declared(name);
            self.emit(Op::Pop);
        } else {
            if self.with_depth > 0 && !self.declared_inside_with(name) {
                let ci = self.add_const(Constant::String(name.to_string().into()));
                {
                    let hint = self.local_hint(name);
                    self.emit(Op::StoreName(ci, hint));
                }
                self.emit(Op::Pop);
                return;
            }
            let slot = self
                .scope()
                .resolve_local(name)
                .unwrap_or_else(|| self.scope_mut().add_local(name.into()));
            self.emit(Op::StoreLocal(slot));
            self.emit(Op::Pop);
        }
    }

    /// Compile a program into a top-level chunk.
    pub fn compile(&mut self, program: &Program) -> Chunk {
        self.compile_program(program, false)
    }

    /// Compile for eval(): the last expression statement's value is returned
    /// instead of being discarded (ES2023 §19.2.1.1 PerformEval).
    pub fn compile_eval(&mut self, program: &Program) -> Chunk {
        self.compile_program(program, true)
    }

    pub fn compile_module(&mut self, program: &Program) -> Chunk {
        let prev = (self.top_level_bindings_global, self.is_strict);
        self.top_level_bindings_global = false;
        self.is_strict = true;
        let mut chunk = self.compile_program(program, false);
        (self.top_level_bindings_global, self.is_strict) = prev;
        // Top-level await suspends the module like an async function.
        chunk.is_async = chunk.code.iter().any(|op| matches!(op, Op::Await));
        chunk
    }

    fn compile_program(&mut self, program: &Program, is_eval: bool) -> Chunk {
        self.scopes.push(Scope::new());
        if let Some(around) = &mut self.around {
            self.scopes[0].upvalues = core::mem::take(around);
        }

        // Detect "use strict" directive at the beginning of the program
        if let Some(Stmt::Expr(Expr::String(ref s))) = program.body.first() {
            if s == "use strict" {
                self.is_strict = true;
            }
        }

        // Collect all names declared at global scope (for strict-mode checks).
        {
            let mut globals: Table<()> = Table::new();
            Self::collect_var_names(&program.body, &mut globals, !self.is_strict, true);
            // Also add import/export names and built-in globals.
            for stmt in &program.body {
                match stmt {
                    Stmt::Import { specifiers, .. } => {
                        for spec in specifiers {
                            match spec {
                                crate::ast::ImportSpecifier::Default(name) => {
                                    globals.add(name);
                                }
                                crate::ast::ImportSpecifier::Named { local, .. } => {
                                    globals.add(local);
                                }
                                crate::ast::ImportSpecifier::Namespace(name) => {
                                    globals.add(name);
                                }
                            }
                        }
                    }
                    Stmt::VarDecl {
                        kind: crate::ast::VarKind::Let | crate::ast::VarKind::Const,
                        decls,
                    } => {
                        for decl in decls {
                            Self::collect_pattern_names(&decl.name, &mut globals);
                        }
                    }
                    Stmt::ClassDecl { name, .. } => {
                        globals.add(name);
                    }
                    _ => {}
                }
            }
            self.scope_mut().chunk.declared_globals = globals;
        }

        // ES2023 §10.4.1.1 — Pre-initialize hoisted `var` declarations.
        // Classic scripts place top-level vars on the global object. Modules
        // keep them in a private module scope.
        {
            let mut var_names: Table<()> = Table::new();
            Self::collect_var_names(&program.body, &mut var_names, !self.is_strict, true);
            for name in var_names.keys() {
                if self.top_level_bindings_global {
                    if self.around_eval(name.as_str()).is_some() {
                        continue;
                    }
                    let ci = self.add_const(Constant::String(name.clone()));
                    self.emit(Op::DeclareGlobal(ci));
                } else if self.scope().resolve_local(name).is_none() {
                    self.scope_mut().add_local(name.as_str().into());
                }
            }
        }

        if !self.top_level_bindings_global {
            self.predeclare_module_top_level_locals(&program.body);
        } else if self.around.is_some() {
            self.predeclare_eval_locals(&program.body);
        }

        // ES modules instantiate static imports before evaluating the rest of
        // the module body, regardless of where the import declaration appears
        // among top-level module items. Vite/Rollup bundles often emit helper
        // consts before import declarations; executing those imports in source
        // order leaves later bindings undefined during route bootstrap.
        if !self.top_level_bindings_global {
            self.link_module(program);
        }

        // ES2023 §10.2.1 — hoist function declarations: compile all top-level
        // FunctionDecl statements first so they are available before any other
        // code executes (function hoisting in the global scope).
        for stmt in &program.body {
            if let Stmt::FunctionDecl { .. } = stmt {
                self.compile_stmt(stmt);
            }
        }

        let mut eval_completion_slot: Option<u16> = None;
        if is_eval {
            let slot = self
                .scope_mut()
                .add_local(String::from("__eval_completion__"));
            self.emit(Op::LoadEmpty);
            self.emit(Op::StoreLocal(slot));
            self.emit(Op::Pop);
            eval_completion_slot = Some(slot);
        }

        let body_len = program.body.len();
        for (i, stmt) in program.body.iter().enumerate() {
            // Skip FunctionDecl — already compiled above.
            if let Stmt::FunctionDecl { .. } = stmt {
                continue;
            }
            if !self.top_level_bindings_global && matches!(stmt, Stmt::Import { .. } | Stmt::Export(_)) {
                continue;
            }

            // Set source line for this statement (for stack trace line_map).
            if let Some(&line) = program.stmt_lines.get(i) {
                self.scope_mut().chunk.current_line = line;
            }

            if let Some(slot) = eval_completion_slot {
                self.compile_stmt_completion(stmt);
                self.emit_update_completion(slot);
            } else {
                let _is_last = i == body_len - 1;
                self.compile_stmt(stmt);
            }
        }
        if let Some(slot) = eval_completion_slot {
            self.emit(Op::LoadLocal(slot));
            self.emit(Op::Dup);
            self.emit(Op::LoadEmpty);
            self.emit(Op::StrictEq);
            let has_value = self.emit(Op::JumpIfFalse(0));
            self.emit(Op::Pop);
            self.emit(Op::LoadUndefined);
            self.patch_jump(has_value);
            self.emit(Op::Return);
        } else {
            // Implicit return undefined
            self.emit(Op::LoadUndefined);
            self.emit(Op::Return);
        }
        let scope = self.scopes.pop().unwrap();
        let mut chunk = scope.chunk;
        chunk.strict = self.is_strict;
        chunk.captured_locals = scope.captured;
        chunk.local_mutable = scope.locals.iter().map(|l| l.mutable).collect();
        chunk.local_starts_tdz = scope.locals.iter().map(|l| l.starts_tdz).collect();
        chunk.local_names = scope.locals.iter().map(|l| l.name.clone()).collect();
        chunk.upvalue_names = scope.upvalues.iter().map(|uv| uv.name.clone()).collect();
        chunk.upvalue_mutable = scope.upvalues.iter().map(|uv| uv.mutable).collect();
        chunk.upvalue_starts_tdz = scope.upvalues.iter().map(|uv| uv.starts_tdz).collect();
        chunk
    }

    fn predeclare_module_top_level_locals(&mut self, body: &[Stmt]) {
        for stmt in body {
            match stmt {
                Stmt::Import { specifiers, .. } => {
                    for spec in specifiers {
                        let name = match spec {
                            ImportSpecifier::Default(local)
                            | ImportSpecifier::Named { local, .. }
                            | ImportSpecifier::Namespace(local) => local,
                        };
                        if self.scope().resolve_local(name).is_none() {
                            self.scope_mut().add_local_with_flags(name.clone(), false, true);
                        }
                    }
                }
                Stmt::VarDecl { kind, decls } => {
                    for decl in decls {
                        let mut names = Vec::new();
                        Self::collect_pattern_names(&decl.name, &mut names);
                        for name in names {
                            if self.scope().resolve_local(&name).is_none() {
                                self.scope_mut().add_local_with_flags(
                                    name,
                                    *kind != VarKind::Const,
                                    *kind != VarKind::Var,
                                );
                            }
                        }
                    }
                }
                Stmt::FunctionDecl { name, .. } => {
                    if self.scope().resolve_local(name).is_none() {
                        self.scope_mut().add_local(name.clone());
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
    }

    fn scope(&self) -> &Scope {
        self.scopes.last().unwrap()
    }

    fn scope_mut(&mut self) -> &mut Scope {
        self.scopes.last_mut().unwrap()
    }

    fn emit(&mut self, op: Op) -> usize {
        let scope = self.scope_mut();
        if let Op::InitLocal(slot) = op {
            let local = &mut scope.locals[slot as usize];
            local.initialized = !local.skippable;
        }
        scope.chunk.emit(op)
    }

    /// The chunk describes the bindings of the whole function to the engine.
    /// Slots of a block are shared, so their early uses are checked in code.
    fn load_local_checked(&mut self, slot: u16) {
        self.emit(Op::LoadLocal(slot));
        let local = &self.scope().locals[slot as usize];
        if local.depth > 0 && local.starts_tdz && !local.initialized {
            let name = Constant::String(local.name.clone().into());
            let name = self.add_const(name);
            self.emit(Op::CheckInitialized(name));
        }
    }

    fn store_local_checked(&mut self, slot: u16) {
        let local = &self.scope().locals[slot as usize];
        if local.depth > 0 && local.starts_tdz {
            let (constant, name) = (!local.mutable, Constant::String(local.name.clone().into()));
            if !local.initialized {
                self.load_local_checked(slot);
                self.emit(Op::Pop);
            }
            if constant {
                let name = self.add_const(name);
                self.emit(Op::ThrowConstant(name));
            }
        }
        self.emit(Op::StoreLocal(slot));
    }

    /// One shared copy of a name, so that lookups can compare addresses.
    fn intern(&mut self, name: crate::text::JsStr) -> crate::text::JsStr {
        if name.len() > 64 {
            return name;
        }
        if let Some((known, _)) = self.names.get_key_value(&name) {
            return known.clone();
        }
        self.names.insert_key(name.clone(), ());
        name
    }

    fn add_const(&mut self, mut c: Constant) -> u32 {
        let Some(hash) = c.pool_hash() else {
            return self.scope_mut().chunk.add_const(c);
        };
        if let Constant::String(name) = &mut c {
            *name = self.intern(core::mem::take(name));
        }
        let scope = self.scope_mut();
        match scope.constants.get(&hash) {
            Some(&index) if scope.chunk.constants[index as usize].eq_value(&c) => index,
            // Different constants with one hash only miss deduplication.
            Some(_) => scope.chunk.add_const(c),
            None => {
                let index = scope.chunk.add_const(c);
                scope.constants.insert(hash, index);
                index
            }
        }
    }

    fn offset(&self) -> usize {
        self.scope().chunk.offset()
    }

    fn patch_jump(&mut self, idx: usize) {
        self.scope_mut().chunk.patch_jump(idx);
    }

    fn patch_jump_to_pos(&mut self, idx: usize, pos: usize) {
        self.scope_mut().chunk.patch_jump_to_pos(idx, pos);
    }

    // ── Upvalue resolution ──

    // ── Statements ──

    /// BlockDeclarationInstantiation. Allocate every directly declared name
    /// before creating any closure, including lexical bindings referenced by
    /// a function declared later in the block. Each entry creates fresh cells.
    fn instantiate_block<'a>(&mut self, stmts: impl Iterator<Item = &'a Stmt> + Clone) {
        for stmt in stmts.clone() {
            let mut names = Vec::new();
            let mutable = match stmt {
                Stmt::FunctionDecl { name, .. } | Stmt::ClassDecl { name, .. } => {
                    names.push(name.clone());
                    true
                }
                Stmt::VarDecl { kind, decls } if *kind != VarKind::Var => {
                    for decl in decls {
                        Self::collect_pattern_names(&decl.name, &mut names);
                    }
                    *kind != VarKind::Const
                }
                _ => continue,
            };
            for name in names {
                if self.scope().resolve_local_at_current_depth(&name).is_none() {
                    let slot = self.scope_mut().add_local_with_flags(name, mutable, true);
                    self.scope_mut().locals[slot as usize].reset_at_entry = true;
                    self.emit(Op::ResetLocal(slot));
                }
            }
        }
        for stmt in stmts {
            if let Stmt::FunctionDecl {
                name,
                params,
                body,
                is_async,
                is_generator,
                source,
            } = stmt
            {
                if let Some(slot) = self.scope().resolve_local_at_current_depth(name) {
                    self.pending_source = source.clone();
                    self.compile_function_gen(Some(name), params, body, *is_async, *is_generator);
                    self.emit(Op::InitLocal(slot));
                    self.emit(Op::Pop);
                }
            }
        }
    }

    fn compile_statement_block(&mut self, stmts: &[Stmt]) {
        self.begin_scope();
        self.instantiate_block(stmts.iter());
        for stmt in stmts {
            self.compile_stmt(stmt);
        }
        self.end_scope();
    }

    fn compile_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Expr(expr) => {
                self.compile_expr(expr);
                self.emit(Op::Pop);
            }
            Stmt::VarDecl { kind, decls } => {
                // In a browser, top-level var/let/const all create bindings
                // visible to subsequent <script> tags.  We mirror this by
                // storing ALL top-level declarations as globals so that
                // separate eval() calls (one per <script>) share them.
                // HOWEVER: let/const inside a block scope must be local,
                // even in the global compilation scope (ES2023 §14.2.1).
                let is_var = *kind == VarKind::Var;
                let is_global = if is_var {
                    self.top_level_bindings_global && self.is_global_scope()
                } else {
                    // let/const are only global at the top-level (scope_depth == 0),
                    // not inside blocks (scope_depth > 0).
                    self.top_level_bindings_global
                        && self.is_global_scope()
                        && self.scope().scope_depth == 0
                        && self.around.is_none()
                };
                for decl in decls {
                    self.compile_var_decl(decl, is_global, is_var, *kind == VarKind::Const);
                }
            }
            Stmt::Block(stmts) => self.compile_statement_block(stmts),
            Stmt::Fields(stmts) => {
                let scope = self.scope_mut();
                let own = 0..scope.locals.len();
                scope.left_blocks.push(own);
                self.compile_statement_block(stmts);
                self.scope_mut().left_blocks.pop();
            }
            Stmt::If {
                condition,
                consequent,
                alternate,
            } => {
                self.compile_expr(condition);
                let else_jump = self.emit(Op::JumpIfFalse(0));
                self.compile_stmt(consequent);
                if let Some(alt) = alternate {
                    let end_jump = self.emit(Op::Jump(0));
                    self.patch_jump(else_jump);
                    self.compile_stmt(alt);
                    self.patch_jump(end_jump);
                } else {
                    self.patch_jump(else_jump);
                }
            }
            Stmt::While { condition, body } => {
                let loop_start = self.offset();
                self.enter_jump_scope(true, Held::Nothing, Some(loop_start));

                self.compile_expr(condition);
                let exit_jump = self.emit(Op::JumpIfFalse(0));
                self.compile_stmt(body);
                let back = loop_start as i32 - self.offset() as i32 - 1;
                self.emit(Op::Jump(back));
                self.patch_jump(exit_jump);

                let end = self.offset();
                self.leave_jump_scope(end);
            }
            Stmt::DoWhile { body, condition } => {
                let loop_start = self.offset();
                self.enter_jump_scope(true, Held::Nothing, None);

                self.compile_stmt(body);

                // `continue` checks the condition.
                self.place_continue();

                self.compile_expr(condition);
                let back = loop_start as i32 - self.offset() as i32 - 1;
                self.emit(Op::JumpIfTrue(back));

                let end = self.offset();
                self.leave_jump_scope(end);
            }
            Stmt::For {
                init,
                test,
                update,
                body,
            } => {
                self.begin_scope();
                // Track which locals are `let`/`const` from the for-init so we can
                // clone them each iteration (per-iteration let binding for closures).
                let mut let_slots: Vec<u16> = Vec::new();
                if let Some(init) = init {
                    match init.as_ref() {
                        ForInit::VarDecl { kind, decls } => {
                            let is_global = *kind == VarKind::Var && self.top_level_bindings_global && self.is_global_scope();
                            let for_is_var = *kind == VarKind::Var;
                            if *kind != VarKind::Var && !is_global {
                                // Record slot indices before and after to find new let/const bindings.
                                let before = self.scope().locals.len() as u16;
                                for d in decls {
                                    self.compile_var_decl(d, false, false, *kind == VarKind::Const);
                                }
                                let after = self.scope().locals.len() as u16;
                                for slot in before..after {
                                    let_slots.push(slot);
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

                self.compile_stmt(body);

                // `continue` runs the update.
                self.place_continue();

                // Clone let/const bindings AFTER body, BEFORE update so that each
                // iteration's closures capture a pre-increment snapshot of the variable.
                // The clone creates a fresh cell for the NEXT iteration; the update
                // modifies this fresh cell, leaving the captured (body-era) cell intact.
                for slot in &let_slots {
                    self.emit(Op::CloneLocal(*slot));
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
                self.end_scope();
            }
            Stmt::ForIn { left, right, body } => {
                self.compile_for_in_of(left, right, body, false, false);
            }
            Stmt::ForOf { left, right, body, is_await } => {
                self.compile_for_in_of(left, right, body, true, *is_await);
            }
            Stmt::Return(val) => {
                if let Some(v) = val {
                    self.compile_expr(v);
                    self.emit_generator_await();
                } else {
                    self.emit(Op::LoadUndefined);
                }
                self.emit_return();
            }
            Stmt::Break(label) => self.emit_break(label.as_deref()),
            Stmt::Continue(label) => self.emit_continue(label.as_deref()),
            Stmt::Switch {
                discriminant,
                cases,
            } => {
                self.compile_switch(discriminant, cases);
            }
            Stmt::Throw(expr) => {
                self.compile_expr(expr);
                self.emit(Op::Throw);
            }
            Stmt::Try {
                block,
                catch,
                finally,
            } => {
                self.compile_try(block, catch, finally, false);
            }
            Stmt::FunctionDecl {
                name,
                params,
                body,
                is_async,
                is_generator,
                source,
            } => {
                if let Some(slot) = self
                    .scope()
                    .resolve_local_at_current_depth(name)
                    .filter(|&slot| self.scope().locals[slot as usize].reset_at_entry)
                {
                    // In non-strict classic scripts a simple block declaration
                    // also updates its outer var when the declaration is reached.
                    if !self.is_strict && !*is_async && !*is_generator {
                        if self.is_global_scope() && self.top_level_bindings_global {
                            self.emit(Op::LoadLocal(slot));
                            self.emit_store_declared(name);
                            self.emit(Op::Pop);
                        } else if let Some(outer) = self.scope().locals.iter().position(|binding| {
                            binding.depth == 0 && !binding.starts_tdz && binding.name == *name
                        }) {
                            self.emit(Op::LoadLocal(slot));
                            self.emit(Op::StoreLocal(outer as u16));
                            self.emit(Op::Pop);
                        }
                    }
                } else if self.is_global_scope() && self.top_level_bindings_global {
                    // At the global scope function declarations are global bindings.
                    self.pending_source = source.clone();
                    self.compile_function_gen(Some(name), params, body, *is_async, *is_generator);
                    self.emit_store_declared(name);
                    self.emit(Op::Pop);
                } else if self.is_global_scope() {
                    self.pending_source = source.clone();
                    self.compile_function_gen(Some(name), params, body, *is_async, *is_generator);
                    let slot = self
                        .scope()
                        .resolve_local(name)
                        .unwrap_or_else(|| self.scope_mut().add_local(name.clone()));
                    self.emit(Op::StoreLocal(slot));
                    self.emit(Op::Pop);
                } else {
                    // In non-global scopes, function declarations are fully hoisted:
                    // the closure was already compiled and stored during the function
                    // value hoisting pass in compile_function_impl.  Emit a no-op here.
                    self.emit(Op::Nop);
                }
            }
            Stmt::ClassDecl {
                name,
                super_class,
                body,
                source,
            } => {
                self.pending_source = source.clone();
                self.compile_class(Some(name), super_class.as_deref(), body, true);
                if self.is_global_scope() && self.top_level_bindings_global && self.scope().scope_depth == 0 && self.around.is_none() {
                    let ci = self.add_const(Constant::String(name.clone().into()));
                    self.emit(Op::StoreGlobal(ci));
                    self.emit(Op::Pop);
                } else {
                    let slot = self
                        .scope()
                        .resolve_local(name)
                        .unwrap_or_else(|| self.scope_mut().add_local(name.clone()));
                    self.emit(Op::InitLocal(slot));
                    self.emit(Op::Pop);
                }
            }
            Stmt::Labeled { label, body } => {
                self.compile_labeled(label, body, false);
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
                self.compile_stmt(body);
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
            Stmt::DebugPoint(script, line) => {
                self.scope_mut().chunk.current_line = *line;
                self.emit(Op::Debugger(*script));
            }
            Stmt::Empty | Stmt::Debugger => {
                self.emit(Op::Nop);
            }
            Stmt::Import { specifiers, source } => {
                #[cfg(feature = "host")]
                if std::env::var_os("LIBJS_DEBUG_MODULES").is_some() {
                    std::eprintln!("[libjs-module] compile import {} {:?}", source, specifiers);
                }
                self.compile_import(specifiers, source);
            }
            Stmt::Export(decl) => self.compile_export(decl),
        }
    }

    fn compile_var_decl(
        &mut self,
        decl: &VarDeclarator,
        is_global_var: bool,
        is_var: bool,
        is_const: bool,
    ) {
        // A bare var declaration introduces a binding during hoisting.
        // Executing it again must preserve a prior assignment, including
        // through a closure captured before the declaration.
        if is_var && decl.init.is_none() && matches!(decl.name, Pattern::Ident(_)) {
            return;
        }
        let prev = self.binding_is_global;
        self.binding_is_global = is_global_var;
        match &decl.name {
            Pattern::Ident(name) => {
                // For let/const (non-var, non-global): ensure the local slot exists
                // BEFORE compiling the initializer.  This is essential so that the
                // variable name is visible during the initializer compilation — e.g.
                //   const r = function(x) { return r(x-1); };
                // Without this, the inner function can't capture `r` as an upvalue
                // because the local doesn't exist yet when the function expr is compiled.
                // (For `var`, hoisting already handles this in compile_function_impl.)
                // The slot may already exist if pre-allocated by function-level
                // let/const name scanning (for function declaration hoisting).
                let prealloc_slot = if !is_var && !is_global_var {
                    let slot = self
                        .scope()
                        .resolve_local_at_current_depth(name)
                        .unwrap_or_else(|| {
                            self.scope_mut()
                                .add_local_with_flags(name.clone(), !is_const, true)
                        });
                    Some(slot)
                } else {
                    None
                };
                if self.scope().scope_depth > 0 {
                    if let Some(slot) = prealloc_slot
                        .filter(|&slot| !self.scope().locals[slot as usize].reset_at_entry)
                    {
                        self.emit(Op::ResetLocal(slot));
                    }
                }
                if let Some(init) = &decl.init {
                    self.compile_expr_with_name(init, name);
                } else {
                    self.emit(Op::LoadUndefined);
                }
                if let Some(slot) = prealloc_slot {
                    // Local was pre-allocated; just store into it.
                    self.emit(Op::InitLocal(slot));
                    self.emit(Op::Pop);
                } else {
                    let name_clone = name.clone();
                    if is_var {
                        self.bind_ident_var(&name_clone);
                    } else {
                        self.bind_ident(&name_clone);
                    }
                }
            }
            Pattern::Array(_) | Pattern::Object(_) if !is_global_var => {
                // Hoisted closures already capture the lexical slots for
                // these names. Creating a second slot would leave the
                // captured one permanently uninitialized. Block bindings
                // still need their own slots before compiling defaults.
                if !is_var {
                    let mut names = Vec::new();
                    Self::collect_pattern_names(&decl.name, &mut names);
                    for name in names {
                        if self.scope().resolve_local_at_current_depth(&name).is_none() {
                            self.scope_mut().add_local_with_flags(name, !is_const, true);
                        }
                    }
                    self.reset_block_bindings(&decl.name);
                }
                if let Some(init) = &decl.init {
                    self.compile_expr(init);
                } else {
                    self.emit(Op::LoadUndefined);
                }
                self.compile_pattern_binding_existing(&decl.name);
            }
            Pattern::Array(elements) => {
                if let Some(init) = &decl.init {
                    self.compile_expr(init);
                } else {
                    self.emit(Op::LoadUndefined);
                }
                self.compile_array_destructure(elements);
            }
            Pattern::Object(props) => {
                if let Some(init) = &decl.init {
                    self.compile_expr(init);
                } else {
                    self.emit(Op::LoadUndefined);
                }
                self.compile_object_destructure(props);
            }
            Pattern::Assign(pat, def) => {
                if let Some(init) = &decl.init {
                    self.compile_expr(init);
                } else {
                    self.compile_expr(def);
                }
                self.compile_pattern_binding(pat);
            }
            Pattern::Rest(_) => {
                // Bare rest in var decl — just load undefined (degenerate case).
                self.emit(Op::LoadUndefined);
                self.emit(Op::Pop);
            }
        }
        self.binding_is_global = prev;
    }

    fn compile_switch(&mut self, discriminant: &Expr, cases: &[SwitchCase]) {
        self.compile_expr(discriminant);
        self.begin_scope();
        let first = self.scope().locals.len();
        self.instantiate_block(cases.iter().flat_map(|case| case.consequent.iter()));
        self.scope_mut().locals[first..].iter_mut().for_each(|local| {
            local.skippable = true;
            local.initialized = false;
        });
        self.enter_jump_scope(false, Held::Value, None);

        // First pass: emit Dup+compare+JumpIfTrue for each non-default case.
        // Collect the instruction index of each JumpIfTrue for later patching.
        let mut case_jumps: Vec<Option<usize>> = Vec::new(); // None for default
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

        // Emit the "no match" jump: goes to default body (if any) or past all bodies.
        let no_match_jump = self.emit(Op::Jump(0));

        // Second pass: emit bodies; patch each case's JumpIfTrue to its body start.
        let mut body_positions: Vec<usize> = Vec::new();
        for (i, case) in cases.iter().enumerate() {
            body_positions.push(self.offset());
            if let Some(j) = case_jumps[i] {
                self.patch_jump(j); // patch JumpIfTrue to this case's body
            }
            for s in &case.consequent {
                self.compile_stmt(s);
            }
        }

        // Patch the "no match" jump to the default body or past all bodies.
        if let Some(di) = default_idx {
            self.patch_jump_to_pos(no_match_jump, body_positions[di]);
        } else {
            self.patch_jump(no_match_jump);
        }

        let pop_pos = self.offset();
        self.emit(Op::Pop); // pop discriminant

        self.leave_jump_scope(pop_pos);
        self.end_scope();
    }

    /// Compile a labeled statement (ES2023 §14.13).
    ///
    /// `break label` jumps past the labeled statement.
    /// `continue label` is valid only when the labeled body is an iteration
    /// statement — it jumps to the loop's continue point.
    ///
    /// Implementation: push a LabelEntry onto the label stack, compile the body,
    /// then patch all break/continue jumps collected by the entry.
    fn compile_labeled(&mut self, label: &str, body: &Stmt, completion: bool) {
        let mut inner = body;
        while let Stmt::Labeled { body, .. } = inner {
            inner = body;
        }
        let is_iteration = matches!(
            inner,
            Stmt::While { .. }
                | Stmt::DoWhile { .. }
                | Stmt::For { .. }
                | Stmt::ForIn { .. }
                | Stmt::ForOf { .. }
        );
        let scope = self.scope_mut();
        scope.label_stack.push(LabelEntry {
            name: String::from(label),
            try_depth: scope.pending_finallies.len(),
            jump_depth: scope.jump_scopes.len(),
            is_iteration,
            breaks: Vec::new(),
        });
        if completion {
            self.compile_stmt_completion(body);
        } else {
            self.compile_stmt(body);
        }
        let breaks = self.scope_mut().label_stack.pop().unwrap().breaks;
        if breaks.is_empty() {
            return;
        }
        // A completed body has left its value on the stack.
        let done = completion.then(|| self.emit(Op::Jump(0)));
        for jump in breaks {
            self.patch_jump(jump);
        }
        if let Some(done) = done {
            self.emit(Op::LoadEmpty);
            self.patch_jump(done);
        }
    }

    // ── Expressions ──

    fn begin_scope(&mut self) {
        self.scope_mut().scope_depth += 1;
    }

    fn end_scope(&mut self) {
        let depth = self.scope().scope_depth;
        while self.scope().locals.last().map(|l| l.depth) == Some(depth) {
            self.scope_mut().pop_local();
        }
        self.scope_mut().scope_depth -= 1;
    }

    /// Emit bytecode that creates and throws a SyntaxError.
    fn emit_throw_syntax_error(&mut self, msg: &str) {
        // Build: throw new SyntaxError("<msg>")
        let se_idx = self.add_const(Constant::String(String::from("SyntaxError").into()));
        self.emit(Op::LoadGlobal(se_idx));
        let msg_idx = self.add_const(Constant::String(String::from(msg).into()));
        self.emit(Op::LoadConst(msg_idx));
        self.emit(Op::New(1));
        self.emit(Op::Throw);
    }
}

#[cfg(test)]
#[test]
fn closures_in_blocks_see_later_declarations() {
    let mut engine = crate::JsEngine::new();
    engine.eval(r#"(function () {
        let d = 'outer';
        const one = x => {
            try { const c = () => d; let d = x || 1; return c() } finally {}
        };
        const two = () => { for (const q of [2]) { const c = () => d; const [d] = [q]; return c() } };
        const three = v => { switch (v) { case 3: const c = () => d; let d = v; return c() } };
        const four = () => { if (d) { const c = () => new d().v; class d { v = 4 } return c() } };
        const early = () => { try { { const c = () => d; c(); let d = 1 } } catch (e) { return e.name } };
        const cells = [];
        for (let i = 0; i < 3; i++) { cells.push(() => d); let d = i }
        console.log(one(), two(), three(3), four(), early(), cells.map(c => c()).join(), d);
    })()"#);
    assert_eq!(engine.console_output(), ["1 2 3 4 ReferenceError 0,1,2 outer"]);
}

#[cfg(test)]
#[test]
fn class_names_do_not_reuse_captured_loop_variables() {
    let mut engine = crate::JsEngine::new();
    engine.eval(r#"(t => {
        const get = {};
        for (const t of [1, 2]) get[t] = () => t;
        class A {}
        class B extends A { self() { return B } }
        console.log(get[1](), get[2](), new B().self() === B);
    })()"#);
    assert_eq!(engine.console_output(), ["1 2 true"]);
}

#[cfg(test)]
#[test]
fn static_members_see_the_finished_class() {
    let mut engine = crate::JsEngine::new();
    engine.eval(r#"
        const has = (c, k) => typeof (Object.getOwnPropertyDescriptor(c.prototype, k) || {}).get, key = 'late';
        class Base { static base() { return 'base' } }
        const A = class extends Base {
            static { this.log = [has(this, 'x'), has(this, 'late')] }
            static one = this.log.length;
            static #hidden = this.one + 1;
            static [key + 1] = () => this.one;
            static two = super.base() + this.#hidden + A_(this);
            get x() { return 1 }
            get [key]() { return 2 }
            static make() { return 'made' }
        };
        function A_(c) { return c.make() }
        console.log([...A.log, A.one, A.late1(), A.two].join());
    "#);
    assert_eq!(engine.console_output(), ["function,function,2,2,base3made"]);
}
