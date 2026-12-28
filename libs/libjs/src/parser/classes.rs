//! Classes.
use super::*;

impl Parser {
    pub(super) fn parse_class_decl(&mut self) -> Stmt {
        let first = self.pos;
        self.expect(&TokenKind::Class);
        let name = self.ident_str();
        let super_class = if self.eat(&TokenKind::Extends) {
            Some(self.parse_assignment_expr())
        } else {
            None
        };
        let body = self.parse_class_body();
        Stmt::ClassDecl {
            name,
            super_class: super_class.map(Box::new),
            body,
            source: self.source_since(first),
        }
    }

    pub(super) fn parse_class_body(&mut self) -> Vec<ClassMember> {
        let around = self.enter_class();
        self.expect(&TokenKind::LBrace);
        let outer_super = self.saw_super;
        self.allow_super += 1;
        let mut members = Vec::new();
        while !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
            if self.eat(&TokenKind::Semicolon) {
                continue;
            }
            let is_static = if let TokenKind::Ident(s) = self.peek() {
                if s == "static" && !matches!(self.peek2(), TokenKind::LParen | TokenKind::Eq) {
                    self.pos += 1;
                    true
                } else {
                    false
                }
            } else {
                false
            };

            let first = self.pos;
            // Static block: static { ... } (ES2022)
            if is_static && matches!(self.peek(), TokenKind::LBrace) {
                self.pos += 1; // consume '{'
                let body = self.parse_block_body();
                self.expect(&TokenKind::RBrace);
                members.push(ClassMember {
                    key: PropKey::Ident(String::from("")),
                    kind: ClassMemberKind::StaticBlock { body },
                    is_static: true,
                    source: self.source_since(first),
                });
                continue;
            }

            // Private field/method: #name, * #name(), or #name = value
            // Check for generator star before private ident: `* #method()`
            let priv_is_generator = if matches!(self.peek(), TokenKind::Star)
                && matches!(self.peek2(), TokenKind::PrivateIdent(_))
            {
                self.pos += 1; // consume *
                true
            } else {
                false
            };
            if let TokenKind::PrivateIdent(ref name) = self.peek().clone() {
                let priv_name = self.privates.resolve(name);
                self.pos += 1;
                if matches!(self.peek(), TokenKind::LParen) {
                    // Private method: #method() { } or * #method() { }
                    let mut start = self.function_start(first, false, priv_is_generator);
                    let params = self.function_params(&mut start);
                    self.expect(&TokenKind::LBrace);
                    let body = self.parse_block_body();
                    self.expect(&TokenKind::RBrace);
                    let source = self.function_source(start, None, &params, &body, false);
                    members.push(ClassMember {
                        key: PropKey::Ident(priv_name),
                        kind: ClassMemberKind::Method {
                            params,
                            body,
                            is_generator: priv_is_generator,
                            is_async: false,
                        },
                        is_static,
                        source,
                    });
                } else {
                    // Private field: #name = value
                    let value = if self.eat(&TokenKind::Eq) {
                        Some(self.parse_assignment_expr())
                    } else {
                        None
                    };
                    self.eat_semicolon();
                    members.push(ClassMember {
                        key: PropKey::Ident(priv_name),
                        kind: ClassMemberKind::Property { value },
                        is_static,
                        source: self.source_since(first),
                    });
                }
                continue;
            }

            // Check for get/set accessor in class body (ES spec §14.3)
            let is_get = matches!(self.peek(), TokenKind::Ident(ref s) if s == "get");
            let is_set = matches!(self.peek(), TokenKind::Ident(ref s) if s == "set");
            if (is_get || is_set)
                && !matches!(
                    self.peek2(),
                    TokenKind::LParen | TokenKind::Eq | TokenKind::Semicolon | TokenKind::RBrace
                )
            {
                self.pos += 1; // skip 'get'/'set'
                let key = self.parse_prop_key();
                let start = self.function_start(first, false, false);
                if is_get {
                    self.expect(&TokenKind::LParen);
                    self.expect(&TokenKind::RParen);
                    self.expect(&TokenKind::LBrace);
                    let body = self.parse_block_body();
                    self.expect(&TokenKind::RBrace);
                    let source = self.function_source(start, None, &[], &body, false);
                    members.push(ClassMember {
                        key,
                        kind: ClassMemberKind::Getter { body },
                        is_static,
                        source,
                    });
                } else {
                    let params = self.parse_params();
                    self.expect(&TokenKind::LBrace);
                    let body = self.parse_block_body();
                    self.expect(&TokenKind::RBrace);
                    let source = self.function_source(start, None, &params, &body, false);
                    members.push(ClassMember {
                        key,
                        kind: ClassMemberKind::Setter { params, body },
                        is_static,
                        source,
                    });
                }
                continue;
            }

            // Check for async method: async name() { ... } or async * name() { ... }
            let is_async = if matches!(self.peek(), TokenKind::Async)
                && !matches!(
                    self.peek2(),
                    TokenKind::LParen
                        | TokenKind::Eq
                        | TokenKind::Semicolon
                        | TokenKind::Colon
                        | TokenKind::RBrace
                ) {
                self.pos += 1; // skip 'async'
                true
            } else {
                false
            };

            // Generator method: * name() { ... }
            let is_generator = self.eat(&TokenKind::Star);

            let key = self.parse_prop_key();

            if matches!(self.peek(), TokenKind::LParen) {
                // Method
                let mut start = self.function_start(first, is_async, is_generator);
                let params = self.function_params(&mut start);
                self.expect(&TokenKind::LBrace);
                let body = self.parse_block_body();
                self.expect(&TokenKind::RBrace);
                let source = self.function_source(start, None, &params, &body, false);

                let is_ctor = matches!(&key, PropKey::Ident(s) if s == "constructor") && !is_static;
                let kind = if is_ctor {
                    ClassMemberKind::Constructor { params, body }
                } else {
                    ClassMemberKind::Method {
                        params,
                        body,
                        is_generator,
                        is_async,
                    }
                };
                members.push(ClassMember {
                    key,
                    kind,
                    is_static,
                    source,
                });
            } else {
                // Property
                let value = if self.eat(&TokenKind::Eq) {
                    Some(self.parse_assignment_expr())
                } else {
                    None
                };
                self.eat_semicolon();
                members.push(ClassMember {
                    key,
                    kind: ClassMemberKind::Property { value },
                    is_static,
                    source: self.source_since(first),
                });
            }
        }
        self.expect(&TokenKind::RBrace);
        self.allow_super = self.allow_super.saturating_sub(1);
        self.saw_super = outer_super;
        self.privates = around;
        members
    }

    pub(super) fn parse_prop_key(&mut self) -> PropKey {
        match self.peek().clone() {
            TokenKind::Ident(s) => {
                self.pos += 1;
                PropKey::Ident(s)
            }
            TokenKind::PrivateIdent(s) => {
                self.pos += 1;
                PropKey::Ident(self.privates.resolve(&s))
            }
            TokenKind::String(s) => {
                self.pos += 1;
                PropKey::String(s)
            }
            TokenKind::Number(n) => {
                self.pos += 1;
                PropKey::Number(n)
            }
            TokenKind::LBracket => {
                self.pos += 1;
                let expr = self.parse_assignment_expr();
                self.expect(&TokenKind::RBracket);
                PropKey::Computed(Box::new(expr))
            }
            _ => {
                // Per ES spec §12.1.1, all keywords are valid as property names.
                let s = self.property_name();
                PropKey::Ident(s)
            }
        }
    }

    pub(super) fn parse_class_expr(&mut self) -> Expr {
        let first = self.pos;
        self.expect(&TokenKind::Class);
        let name = if let TokenKind::Ident(s) = self.peek().clone() {
            self.pos += 1;
            Some(s)
        } else {
            None
        };
        let super_class = if self.eat(&TokenKind::Extends) {
            Some(Box::new(self.parse_assignment_expr()))
        } else {
            None
        };
        let body = self.parse_class_body();
        Expr::ClassExpr {
            name,
            super_class,
            body,
            source: self.source_since(first),
        }
    }
}
