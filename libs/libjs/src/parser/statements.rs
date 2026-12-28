//! Statements.
use super::*;

impl Parser {
    pub(super) fn parse_statement(&mut self) -> Option<Stmt> {
        self.depth += 1;
        if self.depth > MAX_PARSER_DEPTH {
            self.depth -= 1;
            self.syntax_error("Maximum nesting depth exceeded");
            return None;
        }
        let result = self.parse_statement_inner();
        self.depth -= 1;
        result
    }

    pub(super) fn parse_statement_inner(&mut self) -> Option<Stmt> {
        match self.peek() {
            TokenKind::Semicolon => {
                self.pos += 1;
                Some(Stmt::Empty)
            }
            TokenKind::LBrace => Some(self.parse_block_stmt()),
            TokenKind::Var | TokenKind::Let | TokenKind::Const => Some(self.parse_var_decl()),
            TokenKind::If => Some(self.parse_if()),
            TokenKind::While => Some(self.parse_while()),
            TokenKind::Do => Some(self.parse_do_while()),
            TokenKind::For => Some(self.parse_for()),
            TokenKind::Return => Some(self.parse_return()),
            TokenKind::Break => Some(self.parse_break()),
            TokenKind::Continue => Some(self.parse_continue()),
            TokenKind::Switch => Some(self.parse_switch()),
            TokenKind::Throw => Some(self.parse_throw()),
            TokenKind::Try => Some(self.parse_try()),
            TokenKind::Function => {
                if matches!(self.peek2(), TokenKind::Ident(_) | TokenKind::Star)
                    || self.is_contextual_keyword(self.peek2())
                {
                    Some(self.parse_function_decl(false))
                } else {
                    Some(self.parse_expr_stmt())
                }
            }
            TokenKind::Async => {
                if matches!(self.peek2(), TokenKind::Function) {
                    self.pos += 1; // skip async
                    Some(self.parse_function_decl(true))
                } else {
                    Some(self.parse_expr_stmt())
                }
            }
            TokenKind::Class => Some(self.parse_class_decl()),
            TokenKind::Debugger => {
                self.pos += 1;
                self.eat_semicolon();
                Some(Stmt::Debugger)
            }
            TokenKind::With => Some(self.parse_with()),
            // `import(...)` and `import.meta` are expressions.
            TokenKind::Import if !matches!(self.peek2(), TokenKind::LParen | TokenKind::Dot) => {
                Some(self.parse_import())
            }
            TokenKind::Export => Some(self.parse_export()),
            TokenKind::Eof => None,
            // Check for labeled statement
            TokenKind::Ident(_) => {
                if matches!(self.peek2(), TokenKind::Colon) {
                    let label = self.ident_str();
                    self.expect(&TokenKind::Colon);
                    let body = self.parse_statement().unwrap_or(Stmt::Empty);
                    Some(Stmt::Labeled {
                        label,
                        body: Box::new(body),
                    })
                } else {
                    Some(self.parse_expr_stmt())
                }
            }
            _ => Some(self.parse_expr_stmt()),
        }
    }

    pub(super) fn parse_block_stmt(&mut self) -> Stmt {
        let stmts = self.parse_braced_block_body();
        Stmt::Block(stmts)
    }

    pub(super) fn parse_var_decl(&mut self) -> Stmt {
        let kind = match self.peek() {
            TokenKind::Var => {
                self.pos += 1;
                VarKind::Var
            }
            TokenKind::Let => {
                self.pos += 1;
                VarKind::Let
            }
            TokenKind::Const => {
                self.pos += 1;
                VarKind::Const
            }
            _ => {
                self.pos += 1;
                VarKind::Var
            }
        };

        let mut decls = Vec::new();
        loop {
            let name = self.parse_binding_pattern();
            let init = if self.eat(&TokenKind::Eq) {
                Some(self.parse_assignment_expr())
            } else {
                None
            };
            decls.push(VarDeclarator { name, init });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.eat_semicolon();
        decls.shrink_to_fit();
        Stmt::VarDecl { kind, decls }
    }

    pub(super) fn parse_if(&mut self) -> Stmt {
        self.expect(&TokenKind::If);
        self.expect(&TokenKind::LParen);
        let condition = self.parse_expression();
        self.expect(&TokenKind::RParen);
        let consequent = Box::new(self.parse_statement().unwrap_or(Stmt::Empty));
        let alternate = if self.eat(&TokenKind::Else) {
            Some(Box::new(self.parse_statement().unwrap_or(Stmt::Empty)))
        } else {
            None
        };
        Stmt::If {
            condition,
            consequent,
            alternate,
        }
    }

    pub(super) fn parse_with(&mut self) -> Stmt {
        self.expect(&TokenKind::With);
        self.expect(&TokenKind::LParen);
        let object = self.parse_expression();
        self.expect(&TokenKind::RParen);
        let body = Box::new(self.parse_statement().unwrap_or(Stmt::Empty));
        Stmt::With { object, body }
    }

    pub(super) fn parse_while(&mut self) -> Stmt {
        self.expect(&TokenKind::While);
        self.expect(&TokenKind::LParen);
        let condition = self.parse_expression();
        self.expect(&TokenKind::RParen);
        let body = Box::new(self.parse_statement().unwrap_or(Stmt::Empty));
        Stmt::While { condition, body }
    }

    pub(super) fn parse_do_while(&mut self) -> Stmt {
        self.expect(&TokenKind::Do);
        let body = Box::new(self.parse_statement().unwrap_or(Stmt::Empty));
        self.expect(&TokenKind::While);
        self.expect(&TokenKind::LParen);
        let condition = self.parse_expression();
        self.expect(&TokenKind::RParen);
        // Here the semicolon may be left out before anything.
        self.eat(&TokenKind::Semicolon);
        Stmt::DoWhile { body, condition }
    }

    pub(super) fn parse_for(&mut self) -> Stmt {
        self.expect(&TokenKind::For);
        let is_await = self.eat(&TokenKind::Await);
        self.expect(&TokenKind::LParen);

        // Check for for-in / for-of
        let init = match self.peek() {
            TokenKind::Semicolon => None,
            TokenKind::Var | TokenKind::Let | TokenKind::Const => {
                let kind = match self.peek() {
                    TokenKind::Var => {
                        self.pos += 1;
                        VarKind::Var
                    }
                    TokenKind::Let => {
                        self.pos += 1;
                        VarKind::Let
                    }
                    TokenKind::Const => {
                        self.pos += 1;
                        VarKind::Const
                    }
                    _ => {
                        self.pos += 1;
                        VarKind::Var
                    }
                };
                let name = self.parse_binding_pattern();
                // Check for for-in / for-of
                if matches!(self.peek(), TokenKind::In) {
                    self.pos += 1;
                    let right = self.parse_expression();
                    self.expect(&TokenKind::RParen);
                    let body = Box::new(self.parse_statement().unwrap_or(Stmt::Empty));
                    return Stmt::ForIn {
                        left: Box::new(ForInit::VarDecl {
                            kind,
                            decls: vec![VarDeclarator { name, init: None }],
                        }),
                        right,
                        body,
                    };
                }
                if matches!(self.peek(), TokenKind::Of) {
                    self.pos += 1;
                    let right = self.parse_assignment_expr();
                    self.expect(&TokenKind::RParen);
                    let body = Box::new(self.parse_statement().unwrap_or(Stmt::Empty));
                    return Stmt::ForOf {
                        is_await,
                        left: Box::new(ForInit::VarDecl {
                            kind,
                            decls: vec![VarDeclarator { name, init: None }],
                        }),
                        right,
                        body,
                    };
                }
                // Use [~In] for var-init expressions per ES spec
                let outer = self.no_in.replace(self.pos);
                let init_val = if self.eat(&TokenKind::Eq) {
                    Some(self.parse_assignment_expr())
                } else {
                    None
                };
                let mut decls = vec![VarDeclarator {
                    name,
                    init: init_val,
                }];
                while self.eat(&TokenKind::Comma) {
                    let n = self.parse_binding_pattern();
                    let i = if self.eat(&TokenKind::Eq) {
                        Some(self.parse_assignment_expr())
                    } else {
                        None
                    };
                    decls.push(VarDeclarator { name: n, init: i });
                }
                self.no_in = outer;
                Some(Box::new(ForInit::VarDecl { kind, decls }))
            }
            _ => {
                // Parse with [~In] to prevent `in` being consumed as a
                // binary operator — this is required by the ES spec so that
                // `for(x in obj)` is correctly recognised as for-in.
                let outer = self.no_in.replace(self.pos);
                let expr = self.parse_expression();
                self.no_in = outer;
                // Check for for-in / for-of
                if matches!(self.peek(), TokenKind::In) {
                    self.pos += 1;
                    let right = self.parse_expression();
                    self.expect(&TokenKind::RParen);
                    let body = Box::new(self.parse_statement().unwrap_or(Stmt::Empty));
                    return Stmt::ForIn {
                        left: Box::new(ForInit::Expr(expr)),
                        right,
                        body,
                    };
                }
                if matches!(self.peek(), TokenKind::Of) {
                    self.pos += 1;
                    let right = self.parse_assignment_expr();
                    self.expect(&TokenKind::RParen);
                    let body = Box::new(self.parse_statement().unwrap_or(Stmt::Empty));
                    return Stmt::ForOf {
                        is_await,
                        left: Box::new(ForInit::Expr(expr)),
                        right,
                        body,
                    };
                }
                Some(Box::new(ForInit::Expr(expr)))
            }
        };

        self.expect(&TokenKind::Semicolon);
        let test = if !matches!(self.peek(), TokenKind::Semicolon) {
            Some(self.parse_expression())
        } else {
            None
        };
        self.expect(&TokenKind::Semicolon);
        let update = if !matches!(self.peek(), TokenKind::RParen) {
            Some(self.parse_expression())
        } else {
            None
        };
        self.expect(&TokenKind::RParen);
        let body = Box::new(self.parse_statement().unwrap_or(Stmt::Empty));
        Stmt::For {
            init,
            test: test.map(Box::new),
            update: update.map(Box::new),
            body,
        }
    }

    pub(super) fn parse_return(&mut self) -> Stmt {
        self.expect(&TokenKind::Return);
        let value = if matches!(
            self.peek(),
            TokenKind::Semicolon | TokenKind::RBrace | TokenKind::Eof
        ) || self.on_new_line() {
            None
        } else {
            Some(self.parse_expression())
        };
        self.eat_semicolon();
        Stmt::Return(value)
    }

    pub(super) fn parse_break(&mut self) -> Stmt {
        self.expect(&TokenKind::Break);
        // A label has to stand in the same line (ECMAScript, 12.10.1).
        let label = if let (TokenKind::Ident(s), false) = (self.peek().clone(), self.on_new_line()) {
            self.pos += 1;
            Some(s)
        } else {
            None
        };
        self.eat_semicolon();
        Stmt::Break(label)
    }

    pub(super) fn parse_continue(&mut self) -> Stmt {
        self.expect(&TokenKind::Continue);
        // A label has to stand in the same line (ECMAScript, 12.10.1).
        let label = if let (TokenKind::Ident(s), false) = (self.peek().clone(), self.on_new_line()) {
            self.pos += 1;
            Some(s)
        } else {
            None
        };
        self.eat_semicolon();
        Stmt::Continue(label)
    }

    pub(super) fn parse_switch(&mut self) -> Stmt {
        self.expect(&TokenKind::Switch);
        self.expect(&TokenKind::LParen);
        let discriminant = self.parse_expression();
        self.expect(&TokenKind::RParen);
        self.expect(&TokenKind::LBrace);

        let mut cases = Vec::new();
        while !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
            let test = if self.eat(&TokenKind::Case) {
                Some(self.parse_expression())
            } else {
                self.expect(&TokenKind::Default);
                None
            };
            self.expect(&TokenKind::Colon);
            let mut consequent = Vec::new();
            while !matches!(
                self.peek(),
                TokenKind::Case | TokenKind::Default | TokenKind::RBrace | TokenKind::Eof
            ) {
                if let Some(stmt) = self.parse_statement() {
                    consequent.push(stmt);
                }
            }
            cases.push(SwitchCase { test, consequent });
        }
        self.expect(&TokenKind::RBrace);
        Stmt::Switch {
            discriminant,
            cases,
        }
    }

    pub(super) fn parse_throw(&mut self) -> Stmt {
        self.expect(&TokenKind::Throw);
        if self.on_new_line() {
            self.syntax_error("Illegal newline after throw");
        }
        let argument = self.parse_expression();
        self.eat_semicolon();
        Stmt::Throw(argument)
    }

    pub(super) fn parse_try(&mut self) -> Stmt {
        self.expect(&TokenKind::Try);
        let block = self.parse_try_block_body();

        let catch = if self.eat(&TokenKind::Catch) {
            let param = if self.eat(&TokenKind::LParen) {
                let p = self.parse_binding_pattern();
                self.expect(&TokenKind::RParen);
                Some(p)
            } else {
                None
            };
            let body = self.parse_try_block_body();
            Some(CatchClause { param, body })
        } else {
            None
        };

        let finally = if self.eat(&TokenKind::Finally) {
            let body = self.parse_try_block_body();
            Some(body)
        } else {
            None
        };

        Stmt::Try {
            block,
            catch,
            finally,
        }
    }

    pub(super) fn parse_expr_stmt(&mut self) -> Stmt {
        let expr = self.parse_expression();
        self.eat_semicolon();
        Stmt::Expr(expr)
    }
}
