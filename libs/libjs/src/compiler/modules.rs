//! Import and export bindings (ECMAScript, 16.2).
//!
//! An export is a getter over the exporting module's own binding. An import
//! shares the cell this getter captured, so both modules always see the same
//! value and reading an import costs no more than reading a local.
use super::*;

/// Name of the getters whose first captured cell is the exported binding.
pub(crate) const EXPORT_GETTER: &str = "\0export";

fn local_name(spec: &ImportSpecifier) -> &String {
    match spec {
        ImportSpecifier::Default(local)
        | ImportSpecifier::Named { local, .. }
        | ImportSpecifier::Namespace(local) => local,
    }
}

impl Compiler {
    /// Link a module before its body runs. Its own exports exist first, so
    /// a module of an import cycle already finds them.
    pub(super) fn link_module(&mut self, program: &Program) {
        let mut imported: Table<()> = Table::new();
        for stmt in &program.body {
            if let Stmt::Import { specifiers, .. } = stmt {
                specifiers.iter().for_each(|spec| imported.add(local_name(spec)));
            }
        }
        self.export_bindings(program, |name| !imported.contains_key(name));
        for (i, stmt) in program.body.iter().enumerate() {
            if matches!(stmt, Stmt::Import { .. } | Stmt::Export(ExportDecl::ReExport { .. })) {
                if let Some(&line) = program.stmt_lines.get(i) {
                    self.scope_mut().chunk.current_line = line;
                }
                self.compile_stmt(stmt);
            }
        }
        self.export_bindings(program, |name| imported.contains_key(name));
        if program.body.iter().any(|stmt| matches!(stmt, Stmt::Import { .. } | Stmt::Export(ExportDecl::ReExport { .. }))) {
            // Leaves the module here when an import has not finished. It
            // starts again later, and nothing of its body has run yet.
            self.load_named_global("__import_wait__");
            self.emit(Op::Call(0));
            self.emit(Op::Pop);
        }
    }

    fn export_bindings(&mut self, program: &Program, wanted: impl Fn(&str) -> bool) {
        for stmt in &program.body {
            let Stmt::Export(ExportDecl::Named(specifiers)) = stmt else { continue };
            for spec in specifiers.iter().filter(|spec| wanted(&spec.local)) {
                self.load_named_global("__exports__");
                let body = [Stmt::Return(Some(Expr::Ident(spec.local.clone())))];
                let name = String::from(EXPORT_GETTER);
                self.compile_function_impl(Some(&name), &[], &body, false, false, false, true);
                let exported = self.add_const(Constant::String(spec.exported.clone().into()));
                self.emit(Op::DefineExport(exported));
                self.emit(Op::Pop);
            }
        }
    }

    fn load_named_global(&mut self, name: &str) {
        let name = self.add_const(Constant::String(String::from(name).into()));
        self.emit(Op::LoadGlobal(name));
    }

    fn load_module(&mut self, source: &str) {
        self.load_named_global("__import__");
        let source = self.add_const(Constant::String(String::from(source).into()));
        self.emit(Op::LoadConst(source));
        self.emit(Op::Call(1));
    }

    pub(super) fn compile_import(&mut self, specifiers: &[ImportSpecifier], source: &str) {
        self.load_module(source);
        for spec in specifiers {
            let imported = match spec {
                ImportSpecifier::Default(_) => Some("default"),
                ImportSpecifier::Named { imported, .. } => Some(imported.as_str()),
                ImportSpecifier::Namespace(_) => None,
            }
            .map(|name| self.add_const(Constant::String(String::from(name).into())));
            let local = local_name(spec);
            if self.top_level_bindings_global {
                self.emit(Op::Dup);
                if let Some(name) = imported {
                    self.emit(Op::GetPropNamed(name));
                }
                let local = self.add_const(Constant::String(local.clone().into()));
                self.emit(Op::StoreGlobal(local));
                self.emit(Op::Pop);
                continue;
            }
            let slot = self
                .scope()
                .resolve_local(local)
                .unwrap_or_else(|| self.scope_mut().add_local(local.clone()));
            match imported {
                Some(name) => {
                    self.emit(Op::BindImport(slot, name));
                }
                None => {
                    self.emit(Op::Dup);
                    self.emit(Op::InitLocal(slot));
                    self.emit(Op::Pop);
                }
            }
        }
        self.emit(Op::Pop);
    }

    pub(super) fn compile_export(&mut self, decl: &ExportDecl) {
        match decl {
            // Bound by `link_module`. A classic script has no bindings to
            // share and copies the values.
            ExportDecl::Named(specifiers) if self.top_level_bindings_global => {
                for spec in specifiers {
                    self.load_named_global("__exports__");
                    self.emit_load_name(&spec.local);
                    let exported = self.add_const(Constant::String(spec.exported.clone().into()));
                    self.emit(Op::SetPropNamed(exported));
                    self.emit(Op::Pop);
                }
            }
            ExportDecl::Named(_) => {}
            ExportDecl::ReExport { specifiers, source } => {
                self.load_module(source);
                for spec in specifiers {
                    self.emit(Op::Dup);
                    self.load_named_global("__reexport__");
                    // [namespace, function] becomes a method call on the namespace.
                    for text in [&spec.local, &spec.exported] {
                        let text = self.add_const(Constant::String(text.clone().into()));
                        self.emit(Op::LoadConst(text));
                    }
                    self.emit(Op::CallMethod(2));
                    self.emit(Op::Pop);
                }
                self.emit(Op::Pop);
            }
        }
    }
}
