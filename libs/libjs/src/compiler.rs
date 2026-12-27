//! Compiles JavaScript AST into bytecode.

mod chain;
mod direct_eval;
#[cfg(all(test, feature = "host"))]
mod lazy_tests;
mod literals;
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
use crate::lexer::Lexer;
use crate::parser::Parser;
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
    constants: BTreeMap<u64, u16>,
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
        alloc::format!("__private_slot_{}", name).into()
    }

    pub fn new() -> Self {
        Compiler {
            scopes: Vec::new(),
            is_strict: false,
            top_level_bindings_global: true,
            binding_is_global: false,
            with_depth: 0,
            super_base: SuperBase::Instance,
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

    /// `continue` of the current loop goes behind its body, which ends here.
    fn place_continue(&mut self) {
        for jump in core::mem::take(&mut self.jump_scope().continues) {
            self.patch_jump(jump);
        }
    }

    /// `break` of the current loop or switch goes to `target`.
    fn leave_jump_scope(&mut self, target: usize) {
        for jump in self.scope_mut().jump_scopes.pop().unwrap().breaks {
            self.patch_jump_to_pos(jump, target);
        }
    }

    fn emit_break(&mut self, label: Option<&str>) {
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

    fn emit_continue(&mut self, label: Option<&str>) {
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

    fn emit_update_completion(&mut self, slot: u16) {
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

    fn compile_stmt_list_completion(&mut self, stmts: &[Stmt]) {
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

    fn compile_loop_body_completion(&mut self, slot: u16, body: &Stmt) {
        self.compile_stmt_completion(body);
        self.emit_update_completion(slot);
    }

    fn compile_stmt_completion(&mut self, stmt: &Stmt) {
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

    fn add_const(&mut self, mut c: Constant) -> u16 {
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

    /// Walk outer function scopes starting at `scope_idx - 1` looking for `name`.
    /// Returns the upvalue index in `scopes[scope_idx]` if found, None otherwise.
    /// Does not look into `scopes[0]` (the top-level script scope) as a local
    /// capture target — its `var` bindings are globals, but `let`/`const` there
    /// can still be captured.
    /// Collect all `var`-declared names from a statement list (for hoisting).
    /// Recurses into blocks, if/else, for, while, switch, try/catch etc.
    /// Does NOT recurse into nested function bodies (they have their own scope).
    /// Whether `let`, `const` or `class` directly in this body declares it.
    fn declares_lexically(body: &[Stmt], wanted: &String) -> bool {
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

    fn collect_var_names(stmts: &[Stmt], out: &mut impl NameSink, sloppy: bool, outer: bool) {
        for stmt in stmts {
            Self::collect_var_names_stmt(stmt, out, sloppy, outer);
        }
    }

    fn collect_var_names_stmt(stmt: &Stmt, out: &mut impl NameSink, sloppy: bool, outer: bool) {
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

    fn resolve_upvalue_in_scope(&mut self, scope_idx: usize, name: &str) -> Option<u16> {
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
    fn add_upvalue(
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
    fn resolve_name(&mut self, name: &str) -> NameLookup {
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
    fn local_hint(&mut self, name: &str) -> u16 {
        match self.resolve_name(name) {
            NameLookup::Local(slot) => slot,
            _ => crate::bytecode::NO_LOCAL,
        }
    }

    /// Whether no `with` object stands between this code and the binding.
    /// Such a name never reads or writes the object.
    fn declared_inside_with(&self, name: &str) -> bool {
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
    fn emit_load_name(&mut self, name: &str) {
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

    fn enter_jump_scope(&mut self, is_loop: bool, held: Held, continue_target: Option<usize>) {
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
    fn emit_return(&mut self) {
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
    fn emit_return_point(&mut self) {
        let skip = self.emit(Op::Jump(0));
        self.emit_generator_await();
        self.emit_return();
        self.patch_jump(skip);
    }

    /// Leave all protected regions and loops beyond the given depths,
    /// innermost first.
    fn emit_cleanup(&mut self, try_depth: usize, jump_depth: usize) {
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

    fn emit_release(&mut self, held: Held) {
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

    /// Store opcodes peek at the operand. The value is already the
    /// assignment result, including after a logical assignment.
    fn emit_store_name(&mut self, name: &str) {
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
    fn ignores_store(&self, binding: &NameLookup) -> bool {
        !self.is_strict && match *binding {
            NameLookup::Local(slot) => self.scope().locals.get(slot as usize).is_some_and(|it| !it.mutable && !it.starts_tdz),
            NameLookup::Upvalue(at) => self.scope().upvalues.get(at as usize).is_some_and(|it| !it.mutable && !it.starts_tdz),
            NameLookup::Global => false,
        }
    }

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

    /// Re-entering a block needs fresh bindings before evaluating its
    /// initializers. An escaped closure must keep the previous iteration's
    /// cells even if the compiler later reuses the same physical slots.
    fn reset_block_bindings(&mut self, pattern: &Pattern) {
        if self.scope().scope_depth == 0 {
            return;
        }
        let mut names = Vec::new();
        Self::collect_pattern_names(pattern, &mut names);
        for name in names {
            if let Some(slot) = self
                .scope()
                .resolve_local_at_current_depth(&name)
                .filter(|&slot| !self.scope().locals[slot as usize].reset_at_entry)
            {
                self.emit(Op::ResetLocal(slot));
            }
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

    fn compile_array_destructure(&mut self, elements: &[Option<Pattern>]) {
        // Stack: [..., iterable]
        // Convert to iterator using GetIterator (calls Symbol.iterator).
        self.emit(Op::GetIterator);
        // Stack: [..., iterator]
        let has_rest = matches!(elements.last(), Some(Some(Pattern::Rest(_))));
        let done_slot = self
            .scope_mut()
            .add_local(String::from("__dstr_iter_done__"));
        self.emit(Op::LoadFalse);
        self.emit(Op::StoreLocal(done_slot));
        self.emit(Op::Pop);

        for elem in elements.iter() {
            match elem {
                None => {
                    // Elision: [,] — advance iterator without binding
                    self.emit(Op::IterNext); // [..., iter, value, has_more]
                    self.emit(Op::Dup); // [..., iter, value, has_more, has_more]
                    self.emit(Op::Not); // [..., iter, value, has_more, done]
                    self.emit(Op::StoreLocal(done_slot));
                    self.emit(Op::Pop); // [..., iter, value, has_more]
                    self.emit(Op::Pop); // [..., iter, value]
                    self.emit(Op::Pop); // [..., iter]
                }
                Some(Pattern::Rest(inner)) => {
                    self.emit(Op::IterCollectRest);
                    self.emit(Op::LoadTrue);
                    self.emit(Op::StoreLocal(done_slot));
                    self.emit(Op::Pop);
                    self.compile_pattern_binding(inner);
                }
                Some(pat) => {
                    // Normal element: get next value from iterator
                    self.emit(Op::IterNext); // [..., iter, value, has_more]
                    self.emit(Op::Dup); // [..., iter, value, has_more, has_more]
                    self.emit(Op::Not); // [..., iter, value, has_more, done]
                    self.emit(Op::StoreLocal(done_slot));
                    self.emit(Op::Pop); // [..., iter, value, has_more]
                    self.emit(Op::Pop); // [..., iter, value]  (drop has_more flag)
                    self.compile_pattern_binding(pat);
                    // Stack: [..., iter]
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
    }

    /// Stack: [source] -> [value]. A computed key goes to `slot` as well when
    /// a rest element has to leave it out later.
    fn compile_pattern_property_read(&mut self, prop: &ObjPatProp, slot: Option<u16>) {
        if let Some(key_expr) = &prop.computed {
            self.compile_computed_property_read(key_expr, slot);
        } else {
            self.compile_public_property_read(&prop.key);
        }
    }

    fn compile_computed_property_read(&mut self, key: &Expr, slot: Option<u16>) {
        self.compile_expr(key);
        if let Some(slot) = slot {
            self.emit(Op::ToPropertyKey);
            self.emit(Op::StoreLocal(slot));
        }
        self.emit(Op::GetProp);
    }

    fn compile_public_property_read(&mut self, name: &str) {
        let key = self.add_const(Constant::String(name.into()));
        // The named opcode reserves #names for class-private access.
        // Destructuring always reads a public key.
        if name.starts_with('#') {
            self.emit(Op::LoadConst(key));
            self.emit(Op::GetProp);
        } else {
            self.emit(Op::GetPropNamed(key));
        }
    }

    /// Stack: [source] -> [source, object with everything but `taken`].
    fn compile_object_rest(&mut self, taken: &[TakenKey]) {
        self.emit(Op::Dup);
        for key in taken {
            match key {
                TakenKey::Name(name) => {
                    let key = self.add_const(Constant::String(name.as_str().into()));
                    self.emit(Op::LoadConst(key));
                }
                TakenKey::Slot(slot) => {
                    self.emit(Op::LoadLocal(*slot));
                }
            }
        }
        self.emit(Op::ObjectRest(taken.len() as u16));
    }

    /// The keys an object pattern reads, if a rest element follows them.
    fn pattern_taken_keys(&mut self, props: &[ObjPatProp]) -> Vec<TakenKey> {
        if !props.iter().any(|prop| matches!(prop.value, Pattern::Rest(_))) {
            return Vec::new();
        }
        props
            .iter()
            .filter(|prop| !matches!(prop.value, Pattern::Rest(_)))
            .map(|prop| match prop.computed {
                Some(_) => TakenKey::Slot(self.scope_mut().add_local(String::from("__dstr_key__"))),
                None => TakenKey::Name(prop.key.clone()),
            })
            .collect()
    }

    /// Assign to the targets of an object pattern: `({a, [b]: c = 1, ...d} = source)`.
    /// The source stays on the stack.
    fn compile_object_assign_pattern(&mut self, props: &[ObjProp]) {
        self.emit(Op::Dup);
        self.emit(Op::RequireObjectCoercible);
        self.emit(Op::Pop);
        let is_rest = |prop: &ObjProp| matches!(&prop.key, PropKey::Ident(k) | PropKey::String(k) if k == "...");
        let rest = props.iter().find(|prop| is_rest(prop));
        let mut taken = Vec::new();
        for prop in props.iter().filter(|prop| !is_rest(prop)) {
            self.emit(Op::Dup);
            match &prop.key {
                PropKey::Computed(key) => {
                    let slot = rest.map(|_| self.scope_mut().add_local(String::from("__dstr_key__")));
                    self.compile_computed_property_read(key, slot);
                    taken.extend(slot.map(TakenKey::Slot));
                }
                PropKey::Ident(name) | PropKey::String(name) => {
                    self.compile_public_property_read(name);
                    taken.push(TakenKey::Name(name.clone()));
                }
                PropKey::Number(number) => {
                    let name = crate::JsValue::Number(*number).to_js_string();
                    self.compile_public_property_read(&name);
                    taken.push(TakenKey::Name(name.into()));
                }
            }
            let Expr::Assign { op: AssignOp::Assign, left, right: default } = &prop.value else {
                self.compile_assign_target(&prop.value);
                continue;
            };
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
        if let Some(rest) = rest {
            self.compile_object_rest(&taken);
            self.compile_assign_target(&rest.value);
        }
    }

    fn compile_object_destructure(&mut self, props: &[ObjPatProp]) {
        // RequireObjectCoercible: null and undefined have no properties.
        self.emit(Op::Dup);
        self.emit(Op::RequireObjectCoercible);
        self.emit(Op::Pop);
        let taken = self.pattern_taken_keys(props);
        let read = props.iter().filter(|prop| !matches!(prop.value, Pattern::Rest(_)));
        for (index, prop) in read.enumerate() {
            let slot = taken.get(index).and_then(TakenKey::slot);
            self.emit(Op::Dup);
            self.compile_pattern_property_read(prop, slot);
            self.compile_pattern_binding(&prop.value);
        }
        let rest = props.iter().find_map(|prop| match &prop.value {
            Pattern::Rest(inner) => Some(inner),
            _ => None,
        });
        if let Some(inner) = rest {
            self.compile_object_rest(&taken);
            self.compile_pattern_binding(inner);
        }
        self.emit(Op::Pop);
    }

    fn compile_pattern_binding(&mut self, pat: &Pattern) {
        match pat {
            Pattern::Ident(name) => {
                let name_clone = name.clone();
                self.bind_ident(&name_clone);
            }
            Pattern::Assign(inner, default) => {
                // If value is undefined, use default
                let idx = self.emit(Op::Dup);
                let _ = idx;
                self.emit(Op::LoadUndefined);
                self.emit(Op::StrictEq);
                let skip = self.emit(Op::JumpIfFalse(0));
                self.emit(Op::Pop); // pop undefined
                                    // ES2023 §14.1.20: infer function name from binding identifier
                if let Pattern::Ident(ref name) = **inner {
                    self.compile_expr_with_name(default, name);
                } else {
                    self.compile_expr(default);
                }
                self.patch_jump(skip);
                self.compile_pattern_binding(inner);
            }
            Pattern::Array(elems) => {
                self.compile_array_destructure(elems);
            }
            Pattern::Object(props) => {
                self.compile_object_destructure(props);
            }
            Pattern::Rest(inner) => {
                // A bare rest pattern (e.g. as a function parameter) — just bind the value.
                self.compile_pattern_binding(inner);
            }
        }
    }

    fn compile_pattern_binding_existing(&mut self, pat: &Pattern) {
        match pat {
            Pattern::Ident(name) => {
                if let Some(slot) = self.scope().resolve_local(name) {
                    self.emit(Op::InitLocal(slot));
                    self.emit(Op::Pop);
                } else {
                    self.bind_ident(name);
                }
            }
            Pattern::Assign(inner, default) => {
                self.emit(Op::Dup);
                self.emit(Op::LoadUndefined);
                self.emit(Op::StrictEq);
                let skip = self.emit(Op::JumpIfFalse(0));
                self.emit(Op::Pop);
                if let Pattern::Ident(ref name) = **inner {
                    self.compile_expr_with_name(default, name);
                } else {
                    self.compile_expr(default);
                }
                self.patch_jump(skip);
                self.compile_pattern_binding_existing(inner);
            }
            Pattern::Array(elems) => self.compile_array_destructure_into_existing(elems),
            Pattern::Object(props) => self.compile_object_destructure_into_existing(props),
            Pattern::Rest(inner) => self.compile_pattern_binding_existing(inner),
        }
    }

    fn compile_array_destructure_into_existing(&mut self, elements: &[Option<Pattern>]) {
        self.emit(Op::GetIterator);
        let has_rest = matches!(elements.last(), Some(Some(Pattern::Rest(_))));
        let done_slot = self
            .scope_mut()
            .add_local(String::from("__dstr_iter_done_existing__"));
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
                Some(Pattern::Rest(inner)) => {
                    self.emit(Op::IterCollectRest);
                    self.emit(Op::LoadTrue);
                    self.emit(Op::StoreLocal(done_slot));
                    self.emit(Op::Pop);
                    self.compile_pattern_binding_existing(inner);
                }
                Some(Pattern::Assign(inner, default)) => {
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
                    if let Pattern::Ident(ref name) = **inner {
                        self.compile_expr_with_name(default, name);
                    } else {
                        self.compile_expr(default);
                    }
                    self.patch_jump(skip);
                    self.compile_pattern_binding_existing(inner);
                }
                Some(pat) => {
                    self.emit(Op::IterNext);
                    self.emit(Op::Dup);
                    self.emit(Op::Not);
                    self.emit(Op::StoreLocal(done_slot));
                    self.emit(Op::Pop);
                    self.emit(Op::Pop);
                    self.compile_pattern_binding_existing(pat);
                }
            }
        }
        if !has_rest {
            self.emit(Op::LoadLocal(done_slot));
            let skip_close = self.emit(Op::JumpIfTrue(0));
            self.emit(Op::IteratorClose);
            self.patch_jump(skip_close);
        }
        self.emit(Op::Pop);
    }

    fn compile_object_destructure_into_existing(&mut self, props: &[ObjPatProp]) {
        // RequireObjectCoercible: null and undefined have no properties.
        self.emit(Op::Dup);
        self.emit(Op::RequireObjectCoercible);
        self.emit(Op::Pop);
        let taken = self.pattern_taken_keys(props);
        let read = props.iter().filter(|prop| !matches!(prop.value, Pattern::Rest(_)));
        for (index, prop) in read.enumerate() {
            let slot = taken.get(index).and_then(TakenKey::slot);
            self.emit(Op::Dup);
            self.compile_pattern_property_read(prop, slot);
            self.compile_pattern_binding_existing(&prop.value);
        }
        let rest = props.iter().find_map(|prop| match &prop.value {
            Pattern::Rest(inner) => Some(inner),
            _ => None,
        });
        if let Some(inner) = rest {
            self.compile_object_rest(&taken);
            self.compile_pattern_binding_existing(inner);
        }
        self.emit(Op::Pop);
    }

    fn assign_target_inferred_name(target: &Expr) -> Option<String> {
        match target {
            Expr::Ident(name) => Some(name.clone()),
            _ => None,
        }
    }

    /// [..., iterator] → [..., iterator, value, has_more]
    fn emit_iteration(&mut self, is_of: bool, is_await: bool) {
        if is_await {
            self.emit(Op::AsyncIteration(AsyncStep::Call));
            self.emit(Op::Await);
            self.emit(Op::AsyncIteration(AsyncStep::Read));
        } else {
            self.emit(if is_of { Op::IterNext } else { Op::ForInNext });
        }
    }

    /// Values an asynchronous generator yields or returns are awaited first.
    fn emit_generator_await(&mut self) {
        let chunk = &self.scope().chunk;
        if chunk.is_async && chunk.is_generator {
            self.emit(Op::Await);
        }
    }

    fn compile_for_in_of(&mut self, left: &ForInit, right: &Expr, body: &Stmt, is_of: bool, is_await: bool) {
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

    fn compile_for_in_of_completion(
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

    fn compile_switch_completion(&mut self, discriminant: &Expr, cases: &[SwitchCase]) {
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

    fn begin_try_handler(&mut self, cleanup: Vec<Stmt>) -> usize {
        let outer = self.scope().locals.len();
        self.scope_mut().pending_finallies.push(Cleanup::Finally(cleanup, outer));
        self.emit(Op::TryCatch(0, 0))
    }

    fn end_try_handler(&mut self, handler: usize) -> usize {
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

    fn compile_try(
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

    fn compile_try_body(&mut self, body: &[Stmt], catch: Option<&CatchClause>, result: Option<u16>) {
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

    /// Compile an expression, inferring a name for anonymous functions/arrows/classes.
    /// ES2023 §14.1.20 — function name inference from variable or property assignment.
    fn compile_expr_with_name(&mut self, expr: &Expr, inferred_name: &str) {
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

    fn compile_function(
        &mut self,
        name: Option<&String>,
        params: &[Param],
        body: &[Stmt],
        is_async: bool,
    ) {
        self.compile_function_full(name, params, body, is_async, false, false);
    }

    fn compile_function_gen(
        &mut self,
        name: Option<&String>,
        params: &[Param],
        body: &[Stmt],
        is_async: bool,
        is_generator: bool,
    ) {
        self.compile_function_full(name, params, body, is_async, false, is_generator);
    }

    fn compile_function_named_expr(
        &mut self,
        name: Option<&String>,
        params: &[Param],
        body: &[Stmt],
        is_async: bool,
    ) {
        self.compile_function_full(name, params, body, is_async, true, false);
    }

    fn compile_function_named_expr_gen(
        &mut self,
        name: Option<&String>,
        params: &[Param],
        body: &[Stmt],
        is_async: bool,
        is_generator: bool,
    ) {
        self.compile_function_full(name, params, body, is_async, true, is_generator);
    }

    fn compile_function_full(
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

    fn compile_arrow(&mut self, params: &[Param], body: &[Stmt], is_async: bool) {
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
    fn postpone_function(&mut self, mut chunk: Chunk, named_expr: bool) {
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
    fn captured_names(chunk: &Chunk) -> Vec<UpvalueDesc> {
        (0..chunk.upvalues.len()).map(|at| UpvalueDesc {
            name: chunk.upvalue_names[at].clone(),
            is_local: chunk.upvalues[at].is_local,
            index: chunk.upvalues[at].index,
            mutable: chunk.upvalue_mutable[at],
            starts_tdz: chunk.upvalue_starts_tdz[at],
        }).collect()
    }

    fn describe_upvalues(chunk: &mut Chunk, upvalues: &[UpvalueDesc]) {
        chunk.upvalue_names = upvalues.iter().map(|uv| uv.name.clone()).collect();
        chunk.upvalue_mutable = upvalues.iter().map(|uv| uv.mutable).collect();
        chunk.upvalue_starts_tdz = upvalues.iter().map(|uv| uv.starts_tdz).collect();
        chunk.upvalues = upvalues.iter().map(|uv| UpvalueRef { is_local: uv.is_local, index: uv.index }).collect();
    }

    fn compile_function_impl(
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
        let postponed = source.outline().is_some() && self.with_depth == 0 && !self.eager && !Self::mentions_eval(&source);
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
    fn mark_last_function_as_class_constructor(&mut self) {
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

    /// `this.<key> = <value>` for a class field.
    fn field_initializer(key: &PropKey, computed: Option<&String>, value: Expr) -> Stmt {
        let (op, index) = match key {
            PropKey::Ident(name) | PropKey::String(name) if name.starts_with('#') => {
                (AssignOp::Assign, Expr::String(Self::mangle_private_name(name)))
            }
            PropKey::Ident(name) | PropKey::String(name) => (AssignOp::Define, Expr::String(name.clone())),
            PropKey::Number(number) => (AssignOp::Define, Expr::Number(*number)),
            PropKey::Computed(_) => {
                let slot = computed.cloned().unwrap_or_else(|| String::from("__missing_class_key__"));
                (AssignOp::Define, Expr::Ident(slot))
            }
        };
        Stmt::Expr(Expr::Assign {
            op,
            left: Box::new(Expr::Index { object: Box::new(Expr::This), index: Box::new(index) }),
            right: Box::new(value),
        })
    }

    fn compile_class(
        &mut self,
        name: Option<&String>,
        super_class: Option<&Expr>,
        body: &[ClassMember],
        bind_class_name: bool,
    ) {
        let class_source = core::mem::take(&mut self.pending_source);
        // Each evaluation must capture fresh cells for its hidden bindings.
        // Another class, or unrelated code in a later block, may reuse the
        // physical slots once the class body has been evaluated.
        // A nested class must release its hidden super binding before
        // compiling the rest of the surrounding method.
        // A class declaration and a named class expression both have an
        // inner name binding. The constructor and static initializers must
        // capture that same binding before the outer declaration is assigned.
        // It is not yet usable in the heritage and in computed names.
        let class_name_slot = name.filter(|_| bind_class_name).map(|n| {
            self.begin_scope();
            let slot = self.scope_mut().add_local_with_flags(n.clone(), false, true);
            // An earlier block may have captured the same slot.
            self.emit(Op::ResetLocal(slot));
            slot
        });
        self.begin_scope();
        let mut class_bindings = Vec::new();
        // Step 0: If there's a super class, evaluate it and stash it in a local named
        // "$$super$$" so that constructor/method closures can capture it as an upvalue
        // and emit correct `super()` / `super.method()` calls.
        let super_local: Option<u16> = if let Some(super_expr) = super_class {
            self.compile_expr(super_expr); // → [SuperClass]
            let slot = self.scope_mut().add_local(String::from("$$super$$"));
            class_bindings.push(slot);
            self.emit(Op::ResetLocal(slot));
            self.emit(Op::StoreLocal(slot)); // peek — leaves [SuperClass] on stack
            self.emit(Op::Pop); // → []
            Some(slot)
        } else {
            if class_source.text().map_or(true, |text| text.contains("super")) {
                class_bindings.push(self.emit_no_parent());
            }
            None
        };

        // Step 1: Evaluate all computed member names once, in class element order.
        // These locals are then captured by the constructor / method definitions
        // so instance fields do not re-evaluate their computed key per instance.
        let mut computed_key_locals: Vec<Option<String>> = vec![None; body.len()];
        for (member_idx, member) in body.iter().enumerate() {
            if let PropKey::Computed(expr) = &member.key {
                self.compile_expr(expr);
                self.emit(Op::ToPropertyKey);
                let local_name = alloc::format!("__class_key_{}", member_idx);
                let slot = self.scope_mut().add_local(local_name.as_str().into());
                class_bindings.push(slot);
                self.emit(Op::ResetLocal(slot));
                self.emit(Op::StoreLocal(slot));
                self.emit(Op::Pop);
                computed_key_locals[member_idx] = Some(local_name.into());
            }
        }

        let enclosing_static = core::mem::replace(&mut self.super_base, SuperBase::Instance);
        // Step 2: Collect instance properties (public + private fields).
        // These need to be initialized in the constructor on `this`, NOT on prototype.
        let mut instance_inits: Vec<Stmt> = Vec::new();
        for (member_idx, member) in body.iter().enumerate() {
            if member.is_static {
                continue;
            }
            if let ClassMemberKind::Property { ref value } = member.kind {
                let value = value.clone().unwrap_or(Expr::Undefined);
                let key = computed_key_locals[member_idx].as_ref();
                instance_inits.push(Self::field_initializer(&member.key, key, value));
            }
        }
        if !instance_inits.is_empty() {
            instance_inits = vec![Stmt::Fields(instance_inits)];
        }

        // Step 3: compile the constructor (or a default one), with instance field
        // initializers prepended to the body.
        let ctor = body
            .iter()
            .find(|m| matches!(m.kind, ClassMemberKind::Constructor { .. }));
        self.pending_source = class_source;
        if let Some(ctor_member) = ctor {
            if let ClassMemberKind::Constructor {
                ref params,
                ref body,
            } = ctor_member.kind
            {
                let mut full_body = if super_class.is_some() {
                    Self::insert_instance_initializers_after_super(body, &instance_inits)
                } else {
                    let mut body_with_inits = instance_inits.clone();
                    body_with_inits.extend(body.iter().cloned());
                    body_with_inits
                };
                self.compile_function(name, params, &full_body, false);
                self.mark_last_function_as_class_constructor();
            }
        } else {
            if super_class.is_some() {
                let mut default_body = vec![Stmt::Expr(Expr::Call {
                    callee: Box::new(Expr::Ident(String::from("super"))),
                    arguments: vec![Expr::Spread(Box::new(Expr::Ident(String::from("args"))))],
                })];
                default_body.extend(instance_inits.iter().cloned());
                let params = vec![Param {
                    pattern: Pattern::Ident(String::from("args")),
                    default: None,
                    is_rest: true,
                }];
                self.compile_function(name, &params, &default_body, false);
            } else if instance_inits.is_empty() {
                self.compile_function(name, &[], &[], false);
            } else {
                self.compile_function(name, &[], &instance_inits, false);
            }
            self.mark_last_function_as_class_constructor();
        }
        // Stack: [..., Constructor]

        // Step 4: if there's a super class, set up the prototype chain.
        if let Some(super_slot) = super_local {
            // Store super class directly on the constructor function
            // Stack: [..., Constructor]
            self.emit(Op::Dup); // [..., Ctor, Ctor]
            self.emit(Op::LoadLocal(super_slot)); // [..., Ctor, Ctor, SuperClass]
            self.emit(Op::SetSuperClass); // [..., Ctor, Ctor]  (pops SuperClass, sets ctor.super_class)
            self.emit(Op::Pop); // [..., Ctor]

            // Set up prototype chain
            self.emit(Op::Dup);
            let proto_idx = self.add_const(Constant::String(String::from("prototype").into()));
            self.emit(Op::GetPropNamed(proto_idx)); // [..., Constructor, Constructor.prototype]
            self.emit(Op::LoadLocal(super_slot)); // [..., Constructor, Constructor.prototype, SuperClass]
            // `extends null` means a prototype without a prototype.
            let none = self.emit(Op::JumpIfNullish(0));
            let proto_idx2 = self.add_const(Constant::String(String::from("prototype").into()));
            self.emit(Op::GetPropNamed(proto_idx2)); // [..., Constructor, Constructor.prototype, SuperClass.prototype]
            self.patch_jump(none);
                                                     // Set Constructor.prototype.__proto__ = SuperClass.prototype
            let proto_key_idx = self.add_const(Constant::String(String::from("__proto__").into()));
            self.emit(Op::SetPropNamed(proto_key_idx)); // [..., Constructor, SuperClass.prototype]
            self.emit(Op::Pop); // [..., Constructor]
        }

        if let Some(slot) = class_name_slot {
            self.emit(Op::Dup);
            self.emit(Op::InitLocal(slot));
            self.emit(Op::Pop);
        }

        // Step 5: add instance methods and static members to Constructor/prototype.
        // Static fields and blocks run last, in order, once all methods exist.
        let runs = |member: &ClassMember| {
            member.is_static && matches!(member.kind, ClassMemberKind::Property { .. } | ClassMemberKind::StaticBlock { .. })
        };
        let members = body.iter().enumerate();
        for (member_idx, member) in members.clone().filter(|m| !runs(m.1)).chain(members.filter(|m| runs(m.1))) {
            if matches!(member.kind, ClassMemberKind::Constructor { .. }) {
                continue;
            }
            self.super_base = if member.is_static { SuperBase::Static } else { SuperBase::Instance };
            self.pending_source = member.source.clone();
            // Static blocks have independent variable scopes and execute
            // with the constructor as their receiver.
            if let ClassMemberKind::StaticBlock { ref body } = member.kind {
                self.emit(Op::Dup);
                self.compile_function(None, &[], body, false);
                self.emit(Op::CallMethod(0));
                self.emit(Op::Pop);
                continue;
            }
            // Skip non-static properties — they are initialized in the constructor.
            if !member.is_static {
                if let ClassMemberKind::Property { .. } = member.kind {
                    continue;
                }
            }
            // Resolve the member key: named keys get a string, computed keys
            // are evaluated at runtime via SetProp.
            let key_name = match &member.key {
                PropKey::Ident(s) | PropKey::String(s) => {
                    if s.starts_with('#') {
                        Some(Self::mangle_private_name(s))
                    } else {
                        Some(s.clone())
                    }
                }
                PropKey::Number(n) => {
                    let mut s = alloc::format!("{}", n);
                    // Strip trailing ".0" for integer numbers (e.g. 10.0 → "10")
                    if s.ends_with(".0") {
                        s.truncate(s.len() - 2);
                    }
                    Some(s.into())
                }
                PropKey::Computed(_) => None,
            };
            // Helper: for computed keys, push the computed key expression onto
            // the stack BEFORE pushing the value.  SetProp expects [obj, key, val].
            // For named keys, we push key after value via SetPropNamed(idx).
            let is_computed = matches!(member.key, PropKey::Computed(_));
            let fn_name = key_name.clone().unwrap_or_else(|| String::new());
            // What `name` says.
            let shown_name: String = match &member.key {
                PropKey::Ident(s) if s.starts_with('#') => crate::parser::privates::written(s).into(),
                _ => fn_name.clone(),
            };
            if member.is_static {
                // Static methods/properties/accessors: set directly on Constructor.
                match &member.kind {
                    ClassMemberKind::Method {
                        params,
                        body,
                        is_generator,
                        is_async,
                    } => {
                        self.emit(Op::Dup); // [Ctor, Ctor]
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        }
                        self.compile_function_gen(
                            Some(&shown_name),
                            params,
                            body,
                            *is_async,
                            *is_generator,
                        );
                        if is_computed {
                            self.emit(Op::SetProp);
                        } else {
                            let ki = self.add_const(Constant::String(fn_name.clone().into()));
                            self.emit(Op::DefineMethod(ki));
                        }
                        self.emit(Op::Pop);
                    }
                    ClassMemberKind::Property { value: Some(value) }
                        if !matches!(value, Expr::Number(_) | Expr::String(_) | Expr::Bool(_) | Expr::Null | Expr::Undefined) =>
                    {
                        // The class is `this` in the initializer.
                        let key = computed_key_locals[member_idx].as_ref();
                        let body = [Self::field_initializer(&member.key, key, value.clone())];
                        self.emit(Op::Dup);
                        self.compile_function(None, &[], &body, false);
                        self.emit(Op::CallMethod(0));
                        self.emit(Op::Pop);
                    }
                    ClassMemberKind::Property { value } => {
                        self.emit(Op::Dup);
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        } else {
                            self.compile_expr(&Expr::String(fn_name.clone()));
                        }
                        self.compile_expr(value.as_ref().unwrap_or(&Expr::Undefined));
                        let private = matches!(&member.key, PropKey::Ident(s) | PropKey::String(s) if s.starts_with('#'));
                        self.emit(if private { Op::SetProp } else { Op::DefineField });
                        self.emit(Op::Pop);
                    }
                    ClassMemberKind::Getter { body } => {
                        self.emit(Op::Dup);
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        }
                        let getter_name = alloc::format!("get {}", shown_name);
                        self.compile_function(Some(&getter_name.into()), &[], body, false);
                        if is_computed {
                            self.emit(Op::DefineGetterComputed);
                        } else if let Some(ref kn) = key_name {
                            let ki = self.add_const(Constant::String(kn.clone().into()));
                            self.emit(Op::DefineGetter(ki));
                        }
                        self.emit(Op::Pop);
                    }
                    ClassMemberKind::Setter { params, body } => {
                        self.emit(Op::Dup);
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        }
                        let setter_name = alloc::format!("set {}", shown_name);
                        self.compile_function(Some(&setter_name.into()), params, body, false);
                        if is_computed {
                            self.emit(Op::DefineSetterComputed);
                        } else if let Some(ref kn) = key_name {
                            let ki = self.add_const(Constant::String(kn.clone().into()));
                            self.emit(Op::DefineSetter(ki));
                        }
                        self.emit(Op::Pop);
                    }
                    _ => {}
                }
            } else {
                // Instance methods/accessors: set on Constructor.prototype.
                match &member.kind {
                    ClassMemberKind::Method {
                        params,
                        body,
                        is_generator,
                        is_async,
                    } => {
                        self.emit(Op::Dup);
                        let proto_idx = self.add_const(Constant::String(String::from("prototype").into()));
                        self.emit(Op::GetPropNamed(proto_idx));
                        // Stack: [..., Constructor, Constructor.prototype]
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        }
                        self.compile_function_gen(
                            Some(&shown_name),
                            params,
                            body,
                            *is_async,
                            *is_generator,
                        );
                        if is_computed {
                            self.emit(Op::SetProp); // TODO: non-enum for computed methods
                        } else {
                            let ki = self.add_const(Constant::String(fn_name.clone().into()));
                            self.emit(Op::DefineMethod(ki));
                        }
                        self.emit(Op::Pop);
                    }
                    ClassMemberKind::Getter { body } => {
                        self.emit(Op::Dup);
                        let proto_idx = self.add_const(Constant::String(String::from("prototype").into()));
                        self.emit(Op::GetPropNamed(proto_idx));
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        }
                        let getter_name = alloc::format!("get {}", shown_name);
                        self.compile_function(Some(&getter_name.into()), &[], body, false);
                        if is_computed {
                            self.emit(Op::DefineGetterComputed);
                        } else if let Some(ref kn) = key_name {
                            let ki = self.add_const(Constant::String(kn.clone().into()));
                            self.emit(Op::DefineGetter(ki));
                        }
                        self.emit(Op::Pop);
                    }
                    ClassMemberKind::Setter { params, body } => {
                        self.emit(Op::Dup);
                        let proto_idx = self.add_const(Constant::String(String::from("prototype").into()));
                        self.emit(Op::GetPropNamed(proto_idx));
                        if is_computed {
                            let slot_name = computed_key_locals[member_idx]
                                .clone()
                                .expect("computed class key missing");
                            self.compile_expr(&Expr::Ident(slot_name));
                        }
                        let setter_name = alloc::format!("set {}", shown_name);
                        self.compile_function(Some(&setter_name.into()), params, body, false);
                        if is_computed {
                            self.emit(Op::DefineSetterComputed);
                        } else if let Some(ref kn) = key_name {
                            let ki = self.add_const(Constant::String(kn.clone().into()));
                            self.emit(Op::DefineSetter(ki));
                        }
                        self.emit(Op::Pop);
                    }
                    _ => {}
                }
            }
        }
        // Stack: [..., Constructor]
        for slot in class_bindings {
            self.emit(Op::ResetLocal(slot));
        }
        self.end_scope();
        if let Some(slot) = class_name_slot {
            // A later declaration may reuse this local slot. Preserve the
            // captured binding for methods on this specific constructor.
            self.emit(Op::CloneLocal(slot));
            self.end_scope();
        }
        self.super_base = enclosing_static;
    }

    /// Check if an expression is a direct super() call.
    fn expr_is_super_call(expr: &Expr) -> bool {
        matches!(expr, Expr::Call { callee, .. } if matches!(callee.as_ref(), Expr::Ident(name) if name == "super"))
    }

    /// Check if an expression contains a super() call (at any nesting depth).
    fn expr_contains_super_call(expr: &Expr) -> bool {
        match expr {
            Expr::Call { callee, .. } => {
                matches!(callee.as_ref(), Expr::Ident(name) if name == "super")
            }
            // Comma expression / sequence: super(), this.init()
            Expr::Sequence(exprs) => exprs.iter().any(Self::expr_contains_super_call),
            Expr::Template { expressions, .. } => expressions.iter().any(Self::expr_contains_super_call),
            // Assignment: const x = super()  or  this.x = super()
            Expr::Assign { right, .. } => Self::expr_contains_super_call(right),
            // Binary op with comma: (super(), expr)
            Expr::Binary { left, right, .. } => {
                Self::expr_contains_super_call(left) || Self::expr_contains_super_call(right)
            }
            _ => false,
        }
    }

    fn is_top_level_super_call(stmt: &Stmt) -> bool {
        match stmt {
            // Direct: super(args);
            Stmt::Expr(expr) => Self::expr_contains_super_call(expr),
            // return super(...arguments);
            Stmt::Return(Some(expr)) => Self::expr_contains_super_call(expr),
            // const x = super();  /  let x = super();
            Stmt::VarDecl { decls, .. } => decls.iter().any(|d| {
                d.init
                    .as_ref()
                    .map_or(false, Self::expr_contains_super_call)
            }),
            _ => false,
        }
    }

    /// Check if an expression is a sequence (comma expr) with super() as first element.
    fn expr_is_sequence_with_super(expr: &Expr) -> bool {
        match expr {
            Expr::Sequence(exprs) => exprs.first().map_or(false, Self::expr_is_super_call),
            _ => false,
        }
    }

    /// Split a sequence expression at the super() call:
    /// `super(), a, b` → (super(), Sequence([a, b]))
    fn split_sequence_at_super(expr: &Expr) -> (Expr, Option<Expr>) {
        if let Expr::Sequence(exprs) = expr {
            let super_expr = exprs[0].clone();
            let rest: Vec<Expr> = exprs[1..].to_vec();
            let rest_expr = if rest.is_empty() {
                None
            } else if rest.len() == 1 {
                Some(rest.into_iter().next().unwrap())
            } else {
                Some(Expr::Sequence(rest))
            };
            (super_expr, rest_expr)
        } else {
            (expr.clone(), None)
        }
    }

    fn insert_instance_initializers_after_super(
        body: &[Stmt],
        instance_inits: &[Stmt],
    ) -> Vec<Stmt> {
        if instance_inits.is_empty() {
            return body.to_vec();
        }

        let mut full_body = Vec::with_capacity(body.len() + instance_inits.len());
        let mut inserted = false;
        for stmt in body.iter().cloned() {
            if !inserted && Self::is_top_level_super_call(&stmt) {
                match &stmt {
                    // `return super(...args);` → `super(...args); <inits>; return this;`
                    Stmt::Return(Some(expr)) if Self::expr_contains_super_call(expr) => {
                        full_body.push(Stmt::Expr(expr.clone()));
                        full_body.extend(instance_inits.iter().cloned());
                        full_body.push(Stmt::Return(Some(Expr::This)));
                    }
                    // `super(), rest;` — split sequence: `super(); <inits>; rest;`
                    Stmt::Expr(expr) if Self::expr_is_sequence_with_super(expr) => {
                        let (super_part, rest) = Self::split_sequence_at_super(expr);
                        full_body.push(Stmt::Expr(super_part));
                        full_body.extend(instance_inits.iter().cloned());
                        if let Some(rest_expr) = rest {
                            full_body.push(Stmt::Expr(rest_expr));
                        }
                    }
                    // Simple: `super(args);` → `super(args); <inits>;`
                    _ => {
                        full_body.push(stmt);
                        full_body.extend(instance_inits.iter().cloned());
                    }
                }
                inserted = true;
            } else {
                full_body.push(stmt);
            }
        }

        if !inserted {
            let mut fallback = instance_inits.to_vec();
            fallback.extend(body.iter().cloned());
            return fallback;
        }

        full_body
    }

    // ── Expressions ──

    fn compile_expr(&mut self, expr: &Expr) {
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
                    self.emit(Op::NewArray(elements.len() as u16));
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
                                let accessor_name = if prop.kind == PropKind::Get {
                                    alloc::format!("get [computed]")
                                } else {
                                    alloc::format!("set [computed]")
                                };
                                self.compile_expr_with_name(&prop.value, &accessor_name); // [obj, obj, key, fn]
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
                            self.compile_expr(&prop.value);
                            self.emit(Op::SetProp);
                            self.emit(Op::Pop);
                        }
                        PropKey::Computed(key) => {
                            // [obj] → [obj, obj] → [obj, obj, key] → [obj, obj, key, val] → [obj, val] → [obj]
                            self.emit(Op::Dup);
                            self.compile_expr(key);
                            self.emit(Op::ToPropertyKey);
                            self.compile_expr(&prop.value);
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

    /// Check if an assignment operator is a logical assignment (&&=, ||=, ??=).
    fn is_logical_assign(op: &AssignOp) -> bool {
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
    fn emit_logical_skip(&mut self, op: &AssignOp) -> usize {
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

    fn compile_assignment(&mut self, op: &AssignOp, left: &Expr, right: &Expr) {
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
    fn compile_assign_target(&mut self, target: &Expr) {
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

    fn emit_compound_op(&mut self, op: &AssignOp) {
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

    fn compile_update(&mut self, op: &UpdateOp, argument: &Expr, prefix: bool) {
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

    /// Returns true if any argument in a call expression is a spread (`...expr`).
    fn args_have_spread(args: &[Expr]) -> bool {
        args.iter().any(|a| matches!(a, Expr::Spread(_)))
    }

    /// Compile a list of call arguments into an Array on the stack,
    /// correctly handling spread elements (`...expr`).
    fn compile_args_as_array(&mut self, args: &[Expr]) {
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

    /// Collect all binding names from a parameter pattern.
    fn collect_param_names(pat: &Pattern) -> Vec<String> {
        let mut names = Vec::new();
        Self::collect_names_inner(pat, &mut names);
        names
    }

    fn collect_names_inner(pat: &Pattern, out: &mut Vec<String>) {
        match pat {
            Pattern::Ident(n) => out.push(n.clone()),
            Pattern::Array(elems) => {
                for e in elems.iter().flatten() {
                    Self::collect_names_inner(e, out);
                }
            }
            Pattern::Object(props) => {
                for prop in props {
                    Self::collect_names_inner(&prop.value, out);
                }
            }
            Pattern::Assign(inner, _) => Self::collect_names_inner(inner, out),
            Pattern::Rest(inner) => Self::collect_names_inner(inner, out),
        }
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
