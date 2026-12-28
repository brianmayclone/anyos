//! import and export.
use super::*;

impl Parser {
    pub(super) fn parse_import(&mut self) -> Stmt {
        self.expect(&TokenKind::Import);
        let mut specifiers = Vec::new();

        // import 'module'  (side-effect only)
        if let TokenKind::String(ref s) = self.peek().clone() {
            let source = s.clone();
            self.pos += 1;
            self.eat_semicolon();
            return Stmt::Import { specifiers, source };
        }

        // import * as name from 'module'
        if self.eat(&TokenKind::Star) {
            self.expect(&TokenKind::As);
            let local = self.ident_str();
            specifiers.push(ImportSpecifier::Namespace(local));
        }
        // import { ... } from 'module'
        else if matches!(self.peek(), TokenKind::LBrace) {
            self.pos += 1;
            while !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
                let imported = self.ident_str();
                let local = if self.eat(&TokenKind::As) {
                    self.ident_str()
                } else {
                    imported.clone()
                };
                specifiers.push(ImportSpecifier::Named { imported, local });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(&TokenKind::RBrace);
        }
        // import name from 'module'  or  import name, { ... } from 'module'
        else if let TokenKind::Ident(_) = self.peek() {
            let default_name = self.ident_str();
            specifiers.push(ImportSpecifier::Default(default_name));
            // import name, { ... }
            if self.eat(&TokenKind::Comma) {
                if self.eat(&TokenKind::LBrace) {
                    while !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
                        let imported = self.ident_str();
                        let local = if self.eat(&TokenKind::As) {
                            self.ident_str()
                        } else {
                            imported.clone()
                        };
                        specifiers.push(ImportSpecifier::Named { imported, local });
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(&TokenKind::RBrace);
                } else if self.eat(&TokenKind::Star) {
                    self.expect(&TokenKind::As);
                    let local = self.ident_str();
                    specifiers.push(ImportSpecifier::Namespace(local));
                }
            }
        }

        // from 'module'
        self.expect(&TokenKind::From);
        let source = if let TokenKind::String(ref s) = self.peek().clone() {
            let src = s.clone();
            self.pos += 1;
            src
        } else {
            self.pos += 1;
            String::from("")
        };
        self.eat_semicolon();
        Stmt::Import { specifiers, source }
    }

    pub(super) fn parse_module_source(&mut self) -> String {
        let source = match self.peek() {
            TokenKind::String(source) => source.clone(),
            _ => {
                self.syntax_error("expected a module specifier");
                String::new()
            }
        };
        self.pos += 1;
        self.eat_semicolon();
        source
    }

    pub(super) fn export_name(&mut self, local: &str, exported: &str) {
        self.exports.push(ExportSpecifier { local: local.into(), exported: exported.into() });
    }

    /// The callee of `import(...)`, or all of `import.meta`. Both depend on
    /// the module they are written in, not on the one that is running.
    pub(super) fn parse_import_expr(&mut self) -> Expr {
        let of_module = |name: &str, url: &str| Expr::Call {
            callee: Box::new(Expr::Ident(name.into())),
            arguments: vec![Expr::String(url.into())],
        };
        if self.eat(&TokenKind::Dot) {
            if self.ident_str() != "meta" || self.module_url.is_none() {
                self.syntax_error("Cannot use 'import.meta' outside a module");
            }
            return of_module("__import_meta__", self.module_url.as_deref().unwrap_or(""));
        }
        match self.module_url.as_deref() {
            Some(url) if !url.is_empty() => of_module("__import_from__", url),
            _ => Expr::Ident("__dynamic_import__".into()),
        }
    }

    pub(super) fn parse_export(&mut self) -> Stmt {
        self.expect(&TokenKind::Export);
        if self.eat(&TokenKind::Default) {
            let is_async = matches!(self.peek(), TokenKind::Async) && matches!(self.peek2(), TokenKind::Function);
            // Skip `async`, `function` or `class`, and `*` to find a name.
            let mut look = self.pos + is_async as usize;
            let declared = match self.tokens.get(look).map(|t| &t.kind) {
                Some(TokenKind::Function) => {
                    look += 1;
                    if matches!(self.tokens.get(look).map(|t| &t.kind), Some(TokenKind::Star)) {
                        look += 1;
                    }
                    !matches!(self.tokens.get(look).map(|t| &t.kind), Some(TokenKind::LParen))
                }
                Some(TokenKind::Class) => !matches!(
                    self.tokens.get(look + 1).map(|t| &t.kind),
                    Some(TokenKind::LBrace | TokenKind::Extends)
                ),
                _ => false,
            };
            if declared {
                let decl = self.parse_exported_declaration();
                if let Stmt::FunctionDecl { name, .. } | Stmt::ClassDecl { name, .. } = &decl {
                    let name = name.clone();
                    self.export_name(&name, "default");
                }
                return decl;
            }
            let init = self.parse_assignment_expr();
            self.eat_semicolon();
            self.export_name("default", "default");
            return Stmt::VarDecl {
                kind: VarKind::Const,
                decls: vec![VarDeclarator { name: Pattern::Ident("default".into()), init: Some(init) }],
            };
        }
        if self.eat(&TokenKind::Star) {
            let exported = if self.eat(&TokenKind::As) { self.ident_str() } else { "*".into() };
            self.expect(&TokenKind::From);
            let source = self.parse_module_source();
            let specifiers = vec![ExportSpecifier { local: "*".into(), exported }];
            return Stmt::Export(ExportDecl::ReExport { specifiers, source });
        }
        if self.eat(&TokenKind::LBrace) {
            let mut specifiers = Vec::new();
            while !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
                let local = self.ident_str();
                let exported = if self.eat(&TokenKind::As) { self.ident_str() } else { local.clone() };
                specifiers.push(ExportSpecifier { local, exported });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(&TokenKind::RBrace);
            if self.eat(&TokenKind::From) {
                let source = self.parse_module_source();
                return Stmt::Export(ExportDecl::ReExport { specifiers, source });
            }
            self.eat_semicolon();
            self.exports.extend(specifiers);
            return Stmt::Empty;
        }
        let decl = self.parse_exported_declaration();
        let mut names = Vec::new();
        match &decl {
            Stmt::FunctionDecl { name, .. } | Stmt::ClassDecl { name, .. } => names.push(name.clone()),
            Stmt::VarDecl { decls, .. } => decls
                .iter()
                .for_each(|decl| crate::compiler::Compiler::collect_pattern_names(&decl.name, &mut names)),
            _ => {}
        }
        for name in names {
            self.export_name(&name, &name);
        }
        decl
    }

    pub(super) fn parse_exported_declaration(&mut self) -> Stmt {
        match self.peek() {
            TokenKind::Function => self.parse_function_decl(false),
            TokenKind::Async => {
                self.pos += 1;
                self.parse_function_decl(true)
            }
            TokenKind::Class => self.parse_class_decl(),
            TokenKind::Var | TokenKind::Let | TokenKind::Const => self.parse_var_decl(),
            _ => self.parse_expr_stmt(),
        }
    }
}
