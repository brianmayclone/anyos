//! Bodies in braces, and where they end if the text is damaged.
use super::*;

impl Parser {
    pub(super) fn parse_braced_block_body(&mut self) -> Vec<Stmt> {
        self.expect(&TokenKind::LBrace);
        let open_pos = self.pos.saturating_sub(1);
        let close_pos = self.find_matching_rbrace(open_pos);
        let body = if let Some(close_pos) = close_pos {
            let body = self.parse_block_body_bounded(close_pos);
            self.pos = close_pos;
            body
        } else {
            self.parse_block_body()
        };
        self.expect(&TokenKind::RBrace);
        body
    }

    pub(super) fn parse_function_block_body(&mut self) -> Vec<Stmt> {
        self.expect(&TokenKind::LBrace);
        let open_pos = self.pos.saturating_sub(1);
        let close_pos = self
            .find_matching_rbrace(open_pos)
            .or_else(|| self.find_recoverable_function_rbrace(open_pos));
        let body = if let Some(close_pos) = close_pos {
            let body = self.parse_block_body_bounded(close_pos);
            self.pos = close_pos;
            body
        } else {
            self.parse_block_body()
        };
        self.expect(&TokenKind::RBrace);
        body
    }

    pub(super) fn parse_function_expr_block_body(&mut self, function_pos: usize) -> Vec<Stmt> {
        self.expect(&TokenKind::LBrace);
        let open_pos = self.pos.saturating_sub(1);
        let exact = self.find_matching_rbrace(open_pos);
        let parenthesized = function_pos > 0
            && matches!(
                self.tokens
                    .get(function_pos - 1)
                    .map(|t| &t.kind)
                    .unwrap_or(&TokenKind::Eof),
                TokenKind::LParen
            );
        let is_top_level_iife_shape = parenthesized && function_pos < 64;
        #[cfg(feature = "host")]
        if std::env::var_os("LIBJS_DEBUG_IIFE").is_some() && parenthesized {
            let exact_tail = exact.map(|idx| {
                (
                    idx,
                    self.tokens.get(idx + 1).map(|t| &t.kind),
                    self.tokens.get(idx + 2).map(|t| &t.kind),
                )
            });
            let recovered = self.find_recoverable_parenthesized_function_rbrace(open_pos);
            let recovered_tail = recovered.map(|idx| {
                (
                    idx,
                    self.tokens.get(idx + 1).map(|t| &t.kind),
                    self.tokens.get(idx + 2).map(|t| &t.kind),
                    self.tokens.get(idx + 3).map(|t| &t.kind),
                )
            });
            std::eprintln!(
                "[libjs-parser] iife? fn_pos={} open_pos={} top={} exact={:?} recovered={:?}",
                function_pos,
                open_pos,
                is_top_level_iife_shape,
                exact_tail,
                recovered_tail
            );
        }
        let close_pos = if is_top_level_iife_shape {
            exact.or_else(|| {
                self.find_recoverable_parenthesized_call_rbrace(open_pos)
                    .or_else(|| self.find_recoverable_parenthesized_function_rbrace(open_pos))
            })
        } else {
            exact.or_else(|| self.find_recoverable_function_rbrace(open_pos))
        };
        let body = if let Some(close_pos) = close_pos {
            let body = self.parse_block_body_bounded(close_pos);
            self.pos = close_pos;
            body
        } else {
            self.parse_block_body()
        };
        self.expect(&TokenKind::RBrace);
        body
    }

    pub(super) fn parse_try_block_body(&mut self) -> Vec<Stmt> {
        self.expect(&TokenKind::LBrace);
        let open_pos = self.pos.saturating_sub(1);
        let close_pos = self
            .find_matching_rbrace(open_pos)
            .or_else(|| self.find_recoverable_try_rbrace(open_pos));
        let body = if let Some(close_pos) = close_pos {
            let body = self.parse_block_body_bounded(close_pos);
            self.pos = close_pos;
            body
        } else {
            self.parse_block_body()
        };
        self.expect(&TokenKind::RBrace);
        body
    }

    // Instrument statement lists only when explicitly requested. Preserve
    // directive prologues and declaration hoisting, and never wrap statements
    // in synthetic scopes or rewrite the original script.
    pub(super) fn debug_point(&self, stmt: &Stmt, line: u32) -> Option<Stmt> {
        let script = self.debug_script?;
        match stmt {
            Stmt::FunctionDecl { .. } | Stmt::Empty | Stmt::Import { .. }
            | Stmt::Expr(Expr::String(_)) | Stmt::Block(_) => None,
            _ => Some(Stmt::DebugPoint(script, line)),
        }
    }

    pub(super) fn parse_block_body(&mut self) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        let entry_pos = self.pos;
        while !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
            let before = self.pos;
            if let Some(stmt) = self.parse_statement() {
                if self.debug_script.is_some() {
                    if let Some(point) = self.debug_point(&stmt, self.tokens[before].span.line) {
                        stmts.push(point);
                    }
                }
                stmts.push(stmt);
            }
            if self.pos == before {
                self.pos += 1;
            }
        }
        stmts.shrink_to_fit();
        stmts
    }

    pub(super) fn find_matching_rbrace(&self, open_pos: usize) -> Option<usize> {
        self.matching_rbrace.get(open_pos).filter(|&&close| close != 0).map(|&close| close as usize)
    }

    pub(super) fn find_recoverable_function_rbrace(&self, open_pos: usize) -> Option<usize> {
        let mut best = None;
        for i in open_pos.saturating_add(1)..self.tokens.len() {
            if !matches!(self.tokens[i].kind, TokenKind::RBrace) {
                continue;
            }
            let next = self
                .tokens
                .get(i + 1)
                .map(|t| &t.kind)
                .unwrap_or(&TokenKind::Eof);
            let next2 = self
                .tokens
                .get(i + 2)
                .map(|t| &t.kind)
                .unwrap_or(&TokenKind::Eof);
            let plausible_tail = matches!(
                next,
                TokenKind::RParen
                    | TokenKind::Semicolon
                    | TokenKind::Comma
                    | TokenKind::RBracket
                    | TokenKind::RBrace
                    | TokenKind::Dot
                    | TokenKind::QuestionDot
                    | TokenKind::Eof
            ) || (matches!(next, TokenKind::RParen)
                && matches!(
                    next2,
                    TokenKind::Dot | TokenKind::LParen | TokenKind::Semicolon | TokenKind::Comma
                ));
            if plausible_tail {
                best = Some(i);
            }
        }
        best
    }

    pub(super) fn find_recoverable_parenthesized_function_rbrace(&self, open_pos: usize) -> Option<usize> {
        let mut i = self.tokens.len();
        while i > open_pos.saturating_add(1) {
            i -= 1;
            if !matches!(self.tokens[i].kind, TokenKind::RBrace) {
                continue;
            }
            let next = self
                .tokens
                .get(i + 1)
                .map(|t| &t.kind)
                .unwrap_or(&TokenKind::Eof);
            let next2 = self
                .tokens
                .get(i + 2)
                .map(|t| &t.kind)
                .unwrap_or(&TokenKind::Eof);
            if matches!(next, TokenKind::RParen)
                && matches!(
                    next2,
                    TokenKind::Dot
                        | TokenKind::LParen
                        | TokenKind::Semicolon
                        | TokenKind::Comma
                        | TokenKind::RParen
                        | TokenKind::RBracket
                        | TokenKind::Eof
                )
            {
                return Some(i);
            }
        }
        None
    }

    pub(super) fn find_recoverable_parenthesized_call_rbrace(&self, open_pos: usize) -> Option<usize> {
        let mut i = self.tokens.len();
        while i > open_pos.saturating_add(1) {
            i -= 1;
            if !matches!(self.tokens[i].kind, TokenKind::RBrace) {
                continue;
            }
            let next = self
                .tokens
                .get(i + 1)
                .map(|t| &t.kind)
                .unwrap_or(&TokenKind::Eof);
            let next2 = self
                .tokens
                .get(i + 2)
                .map(|t| &t.kind)
                .unwrap_or(&TokenKind::Eof);
            let next3 = self
                .tokens
                .get(i + 3)
                .map(|t| &t.kind)
                .unwrap_or(&TokenKind::Eof);
            if matches!(next, TokenKind::RParen)
                && matches!(next2, TokenKind::Dot)
                && matches!(next3, TokenKind::Ident(name) if name == "call" || name == "apply")
            {
                return Some(i);
            }
        }
        None
    }

    pub(super) fn find_recoverable_try_rbrace(&self, open_pos: usize) -> Option<usize> {
        let mut best = None;
        for i in open_pos.saturating_add(1)..self.tokens.len() {
            if !matches!(self.tokens[i].kind, TokenKind::RBrace) {
                continue;
            }
            let next = self
                .tokens
                .get(i + 1)
                .map(|t| &t.kind)
                .unwrap_or(&TokenKind::Eof);
            if matches!(next, TokenKind::Catch | TokenKind::Finally) {
                best = Some(i);
            }
        }
        best
    }

    pub(super) fn parse_block_body_bounded(&mut self, close_pos: usize) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        while self.pos < close_pos && !matches!(self.peek(), TokenKind::Eof) {
            let before = self.pos;
            if let Some(stmt) = self.parse_statement() {
                if self.debug_script.is_some() {
                    if let Some(point) = self.debug_point(&stmt, self.tokens[before].span.line) {
                        stmts.push(point);
                    }
                }
                stmts.push(stmt);
            }
            if self.pos > close_pos {
                self.pos = close_pos;
                break;
            }
            if self.pos == before {
                self.pos += 1;
            }
        }
        stmts.shrink_to_fit();
        stmts
    }
}
