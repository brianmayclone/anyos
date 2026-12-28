//! Functions and their parameters.
use super::*;

impl Parser {
    pub(super) fn function_start(&mut self, first: usize, is_async: bool, is_generator: bool) -> FunctionStart {
        let refs = self.references.list.len();
        let outer = core::mem::replace(&mut self.within, Within { is_async, is_generator });
        FunctionStart { outer, no_in: self.no_in.take(), first, params: self.pos, refs, body_refs: refs }
    }

    pub(super) fn function_params(&mut self, start: &mut FunctionStart) -> Vec<Param> {
        let params = self.parse_params();
        start.body_refs = self.references.list.len();
        params
    }

    /// Source of the function just parsed, with an outline if it need not be
    /// compiled before its first call.
    pub(super) fn function_source(&mut self, start: FunctionStart, name: Option<&str>, params: &[Param], body: &[Stmt], is_arrow: bool) -> SourceText {
        let within = core::mem::replace(&mut self.within, start.outer);
        self.no_in = start.no_in;
        self.references.leave(start.refs, start.body_refs, name, params, body, is_arrow);
        let Some(source) = &self.source else { return SourceText::default() };
        if self.pos - start.params < OUTLINE_TOKENS || self.debug_script.is_some() || self.called_at_once(start.first) {
            return self.source_since(start.first);
        }
        let (from, to) = (self.tokens[start.params].span, self.tokens[self.pos - 1].span);
        let free = self.references.list[start.refs..].iter().map(|&id| self.references.names[id as usize].clone());
        SourceText::new(source, self.tokens[start.first].span.start, to.end, Some(crate::ast::Outline {
            start: from.start,
            end: to.end,
            line: from.line,
            is_arrow,
            allow_super: self.allow_super,
            within,
            module_url: self.module_url.clone(),
            free: free.collect(),
            privates: self.privates.clone(),
        }))
    }

    /// Whether the function expression at `first` looks like `(function…)()`
    /// or `!function…()`, rather than an argument.
    pub(super) fn called_at_once(&self, first: usize) -> bool {
        let before = |back: usize| first.checked_sub(back).map(|at| &self.tokens[at].kind);
        match before(1) {
            Some(TokenKind::Bang | TokenKind::Plus | TokenKind::Minus | TokenKind::Tilde | TokenKind::Void) => true,
            Some(TokenKind::LParen) => !matches!(before(2), Some(TokenKind::Ident(_) | TokenKind::RParen | TokenKind::RBracket)),
            _ => false,
        }
    }

    pub(super) fn parse_function_decl(&mut self, is_async: bool) -> Stmt {
        let first = self.pos.saturating_sub(is_async as usize);
        self.expect(&TokenKind::Function);
        let is_generator = self.eat(&TokenKind::Star);
        let name = self.ident_str();
        let mut start = self.function_start(first, is_async, is_generator);
        let params = self.function_params(&mut start);
        let body = self.parse_function_block_body();
        let source = self.function_source(start, None, &params, &body, false);
        Stmt::FunctionDecl {
            name,
            params,
            body,
            is_async,
            is_generator,
            source,
        }
    }

    pub(super) fn parse_params(&mut self) -> Vec<Param> {
        self.expect(&TokenKind::LParen);
        let mut params = Vec::new();
        while !matches!(self.peek(), TokenKind::RParen | TokenKind::Eof) {
            // Rest parameter
            if self.eat(&TokenKind::DotDotDot) {
                let pattern = self.parse_binding_pattern();
                params.push(Param {
                    pattern,
                    default: None,
                    is_rest: true,
                });
                break;
            }
            let pattern = self.parse_binding_pattern();
            let default = if self.eat(&TokenKind::Eq) {
                Some(self.parse_assignment_expr())
            } else {
                None
            };
            params.push(Param {
                pattern,
                default,
                is_rest: false,
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen);
        params.shrink_to_fit();
        params
    }

    pub(super) fn is_arrow_function(&self) -> bool {
        // Simple ident => ...
        if matches!(self.peek(), TokenKind::Ident(_)) && matches!(self.peek2(), TokenKind::Arrow) {
            return true;
        }
        // (params) => ... — scan ahead for matching paren then arrow
        if matches!(self.peek(), TokenKind::LParen) {
            let mut depth = 0;
            let mut i = self.pos;
            while i < self.tokens.len() {
                match &self.tokens[i].kind {
                    TokenKind::LParen => depth += 1,
                    TokenKind::RParen => {
                        depth -= 1;
                        if depth == 0 {
                            // Check if next is =>
                            if i + 1 < self.tokens.len()
                                && matches!(self.tokens[i + 1].kind, TokenKind::Arrow)
                            {
                                return true;
                            }
                            break;
                        }
                    }
                    TokenKind::Eof => break,
                    _ => {}
                }
                i += 1;
            }
        }
        false
    }

    /// Check if current position is `async (params) => ...` or `async ident => ...`.
    pub(super) fn is_async_arrow_function(&self) -> bool {
        if !matches!(self.peek(), TokenKind::Async) {
            return false;
        }
        let next = if self.pos + 1 < self.tokens.len() {
            &self.tokens[self.pos + 1].kind
        } else {
            return false;
        };
        // async ident => ...
        if matches!(next, TokenKind::Ident(_)) {
            if self.pos + 2 < self.tokens.len()
                && matches!(self.tokens[self.pos + 2].kind, TokenKind::Arrow)
            {
                return true;
            }
        }
        // async (params) => ...
        if matches!(next, TokenKind::LParen) {
            let mut depth = 0;
            let mut i = self.pos + 1;
            while i < self.tokens.len() {
                match &self.tokens[i].kind {
                    TokenKind::LParen => depth += 1,
                    TokenKind::RParen => {
                        depth -= 1;
                        if depth == 0 {
                            if i + 1 < self.tokens.len()
                                && matches!(self.tokens[i + 1].kind, TokenKind::Arrow)
                            {
                                return true;
                            }
                            break;
                        }
                    }
                    TokenKind::Eof => break,
                    _ => {}
                }
                i += 1;
            }
        }
        false
    }

    pub(super) fn parse_arrow_function(&mut self, is_async: bool) -> Expr {
        let mut start = self.function_start(self.pos.saturating_sub(is_async as usize), is_async, false);
        let params = if matches!(self.peek(), TokenKind::Ident(_))
            && matches!(self.peek2(), TokenKind::Arrow)
        {
            let name = self.ident_str();
            vec![Param {
                pattern: Pattern::Ident(name),
                default: None,
                is_rest: false,
            }]
        } else {
            self.parse_params()
        };

        if self.on_new_line() {
            self.unexpected();
        }
        self.expect(&TokenKind::Arrow);
        start.body_refs = self.references.list.len();

        let body = if matches!(self.peek(), TokenKind::LBrace) {
            self.expect(&TokenKind::LBrace);
            let stmts = self.parse_block_body();
            self.expect(&TokenKind::RBrace);
            ArrowBody::Block(stmts)
        } else {
            ArrowBody::Expr(Box::new(self.parse_assignment_expr()))
        };

        let statements: &[Stmt] = match &body {
            ArrowBody::Block(statements) => statements,
            ArrowBody::Expr(_) => &[],
        };
        let source = self.function_source(start, None, &params, statements, true);
        Expr::Arrow {
            params,
            body,
            is_async,
            source,
        }
    }

    pub(super) fn parse_function_expr(&mut self, is_async: bool) -> Expr {
        let first = self.pos.saturating_sub(is_async as usize);
        self.expect(&TokenKind::Function);
        let function_pos = self.pos.saturating_sub(1);
        let is_generator = self.eat(&TokenKind::Star);
        let name = if matches!(self.peek(), TokenKind::Ident(_)) || self.is_contextual_keyword(self.peek()) {
            Some(self.ident_str())
        } else {
            None
        };
        let mut start = self.function_start(first, is_async, is_generator);
        let params = self.function_params(&mut start);
        let body = self.parse_function_expr_block_body(function_pos);
        let source = self.function_source(start, name.as_deref(), &params, &body, false);
        #[cfg(feature = "host")]
        if std::env::var_os("LIBJS_DEBUG_PARSER_FUNCTION_END").is_some()
            && (body.len() > 100 || params.len() == 1)
        {
            eprintln!(
                "[libjs-parser] function_expr params={} body_stmts={} next={:?} next2={:?}",
                params.len(),
                body.len(),
                self.peek(),
                self.peek2()
            );
        }
        Expr::FunctionExpr {
            name,
            params,
            body,
            is_async,
            is_generator,
            source,
        }
    }
}
