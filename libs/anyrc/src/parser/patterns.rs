//! Parse patterns for bindings and match arms. Closure parameters disable
//! top-level alternatives because the next pipe closes the parameter list.
use super::*;

impl<'a> Parser<'a> {
    pub(super) fn parse_pattern(&mut self) -> Pattern {
        self.parse_pattern_with_or(true)
    }

    pub(super) fn parse_pattern_no_or(&mut self) -> Pattern {
        self.parse_pattern_with_or(false)
    }

    pub(super) fn parse_pattern_with_or(&mut self, allow_or: bool) -> Pattern {
        let start = self.current().span;
        let mut patterns = vec![self.parse_pattern_atom(allow_or)];
        if allow_or {
            while self.eat_exact(&TokenKind::Pipe) {
                patterns.push(self.parse_pattern_atom(true));
            }
        }
        if patterns.len() == 1 {
            patterns.pop().unwrap()
        } else {
            Pattern::Or(patterns, self.span_from(start))
        }
    }

    fn parse_pattern_atom(&mut self, allow_or: bool) -> Pattern {
        let start = self.current().span;

        if self.at_exact(&TokenKind::Hash) {
            let _attrs = self.parse_attrs();
            return self.parse_pattern_atom(allow_or);
        }

        // Wildcard _
        // We need to check for _ which is an identifier with text "_"
        if self.at_ident() {
            let sym = match &self.current().kind {
                TokenKind::Ident(s) => *s,
                _ => unreachable!(),
            };
            let name = self.interner.resolve(sym);
            if name == "_" {
                self.bump();
                return Pattern::Wildcard(self.span_from(start));
            }
        }

        if self.at_exact(&TokenKind::DotDot) {
            self.bump();
            return Pattern::Rest(self.span_from(start));
        }

        if self.at_ident() && self.peek_kind() == &TokenKind::Not {
            let macro_name = match self.current().kind {
                TokenKind::Ident(sym) => sym,
                _ => unreachable!(),
            };
            if self.interner.resolve(macro_name) == "stringify" {
                self.bump();
                self.expect_exact(&TokenKind::Not);
                let args = self.parse_macro_args();
                return Pattern::Literal(
                    Literal::String(self.stringify_token_trees(&args)),
                    self.span_from(start),
                );
            }
        }

        // &pat, &mut pat
        if self.at_exact(&TokenKind::Amp) {
            self.bump();
            let mutability = if self.eat_exact(&TokenKind::Kw(Keyword::Mut)) {
                Mutability::Mut
            } else {
                Mutability::Immutable
            };
            let pat = self.parse_pattern_with_or(allow_or);
            return Pattern::Ref(Box::new(pat), mutability, self.span_from(start));
        }

        // ref pat, ref mut pat
        if self.at_kw(Keyword::Ref) {
            self.bump();
            let mutability = if self.eat_exact(&TokenKind::Kw(Keyword::Mut)) {
                Mutability::Mut
            } else {
                Mutability::Immutable
            };
            let pat = self.parse_pattern_with_or(allow_or);
            return Pattern::RefBinding(Box::new(pat), mutability, self.span_from(start));
        }

        // `&&pat` is tokenized as `AndAnd`, but in pattern position it means
        // nested immutable reference patterns such as `|&&value|`.
        if self.at_exact(&TokenKind::AndAnd) {
            self.bump();
            let inner = self.parse_pattern_with_or(allow_or);
            let inner_ref = Pattern::Ref(
                Box::new(inner),
                Mutability::Immutable,
                self.span_from(start),
            );
            return Pattern::Ref(
                Box::new(inner_ref),
                Mutability::Immutable,
                self.span_from(start),
            );
        }

        // The sign is a separate token. Keep the two's complement value
        // used by integer patterns when lowered to a signed MIR constant.
        if self.at_exact(&TokenKind::Minus) && matches!(self.peek_kind(), TokenKind::IntLit(..)) {
            self.bump();
            if let TokenKind::IntLit(value, _) = self.bump().kind {
                return Pattern::Literal(Literal::Int(value.wrapping_neg()), self.span_from(start));
            }
        }

        // Literal patterns
        match &self.current().kind {
            TokenKind::IntLit(_, _) => {
                if let TokenKind::IntLit(v, _) = self.bump().kind {
                    // Check for range pattern: 0..9 or 0..=9
                    if self.at_exact(&TokenKind::DotDot) || self.at_exact(&TokenKind::DotDotEq) {
                        let inclusive = self.at_exact(&TokenKind::DotDotEq);
                        self.bump();
                        if !inclusive && self.at_exact(&TokenKind::FatArrow) {
                            let span = self.span_from(start);
                            return Pattern::Range(Some(Box::new(Expr::Lit(Literal::Int(v), span))), None, false, span);
                        }
                        if let TokenKind::IntLit(hi, _) = self.bump().kind {
                            return Pattern::Range(
                                Some(Box::new(Expr::Lit(Literal::Int(v), self.span_from(start)))),
                                Some(Box::new(Expr::Lit(Literal::Int(hi), self.span_from(start)))),
                                inclusive,
                                self.span_from(start),
                            );
                        }
                    }
                    return Pattern::Literal(Literal::Int(v), self.span_from(start));
                }
            }
            TokenKind::StringLit(_) => {
                if let TokenKind::StringLit(s) = self.bump().kind {
                    return Pattern::Literal(Literal::String(s), self.span_from(start));
                }
            }
            TokenKind::CharLit(_) => {
                if let TokenKind::CharLit(c) = self.bump().kind {
                    if self.at_exact(&TokenKind::DotDot) || self.at_exact(&TokenKind::DotDotEq) {
                        let inclusive = self.at_exact(&TokenKind::DotDotEq);
                        self.bump();
                        if !inclusive && self.at_exact(&TokenKind::FatArrow) {
                            let span = self.span_from(start);
                            return Pattern::Range(Some(Box::new(Expr::Lit(Literal::Char(c), span))), None, false, span);
                        }
                        if let TokenKind::CharLit(hi) = self.bump().kind {
                            return Pattern::Range(
                                Some(Box::new(Expr::Lit(Literal::Char(c), self.span_from(start)))),
                                Some(Box::new(Expr::Lit(
                                    Literal::Char(hi),
                                    self.span_from(start),
                                ))),
                                inclusive,
                                self.span_from(start),
                            );
                        }
                    }
                    return Pattern::Literal(Literal::Char(c), self.span_from(start));
                }
            }
            TokenKind::ByteStringLit(_) => {
                if let TokenKind::ByteStringLit(v) = self.bump().kind {
                    return Pattern::Literal(Literal::ByteString(v), self.span_from(start));
                }
            }
            TokenKind::Kw(Keyword::True) => {
                self.bump();
                return Pattern::Literal(Literal::Bool(true), self.span_from(start));
            }
            TokenKind::Kw(Keyword::False) => {
                self.bump();
                return Pattern::Literal(Literal::Bool(false), self.span_from(start));
            }
            _ => {}
        }

        // Negative literal pattern: -42
        if self.at_exact(&TokenKind::Minus) {
            self.bump();
            if let TokenKind::IntLit(v, _) = self.bump().kind {
                // Store as literal; the negation is implicit
                return Pattern::Literal(Literal::Int(v), self.span_from(start));
            }
        }

        // Tuple pattern: (a, b)
        if self.at_exact(&TokenKind::LParen) {
            self.bump();
            let mut pats = Vec::new();
            while !self.at_exact(&TokenKind::RParen) && !self.at_exact(&TokenKind::Eof) {
                pats.push(self.parse_pattern_with_or(allow_or));
                if !self.eat_exact(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect_exact(&TokenKind::RParen);
            return Pattern::Tuple(pats, self.span_from(start));
        }

        // Slice/array pattern: [a, b, ..]
        if self.at_exact(&TokenKind::LBracket) {
            self.bump();
            let mut pats = Vec::new();
            while !self.at_exact(&TokenKind::RBracket) && !self.at_exact(&TokenKind::Eof) {
                pats.push(self.parse_pattern_with_or(allow_or));
                if !self.eat_exact(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect_exact(&TokenKind::RBracket);
            return Pattern::Slice(pats, self.span_from(start));
        }

        // mut ident
        if self.at_kw(Keyword::Mut) {
            self.bump();
            let name = self.expect_ident();
            return Pattern::Ident(name, Mutability::Mut, None, self.span_from(start));
        }

        // Ident pattern (possibly path, tuple struct, struct pattern)
        if self.at_ident()
            || self.at_kw(Keyword::SelfValue)
            || self.at_kw(Keyword::SelfType)
            || self.at_kw(Keyword::Super)
            || self.at_kw(Keyword::Crate)
        {
            let first = self.expect_ident_or_self();

            // Path pattern
            if self.at_exact(&TokenKind::ColonColon) {
                let mut segments = vec![PathSegment {
                    ident: first,
                    args: None,
                }];
                while self.eat_exact(&TokenKind::ColonColon) {
                    let seg = self.expect_ident_or_self();
                    segments.push(PathSegment {
                        ident: seg,
                        args: None,
                    });
                }
                let path = Path {
                    segments,
                    span: self.span_from(start),
                };
                // Tuple struct pattern
                if self.at_exact(&TokenKind::LParen) {
                    self.bump();
                    let mut pats = Vec::new();
                    while !self.at_exact(&TokenKind::RParen) && !self.at_exact(&TokenKind::Eof) {
                        pats.push(self.parse_pattern_with_or(allow_or));
                        if !self.eat_exact(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect_exact(&TokenKind::RParen);
                    return Pattern::TupleStruct(path, pats, self.span_from(start));
                }
                // Struct pattern
                if self.at_exact(&TokenKind::LBrace) {
                    return self.parse_struct_pattern(path, start, allow_or);
                }
                return Pattern::Path(path);
            }

            // Tuple struct with single-segment path
            if self.at_exact(&TokenKind::LParen) {
                let path = Path {
                    segments: vec![PathSegment {
                        ident: first,
                        args: None,
                    }],
                    span: self.span_from(start),
                };
                self.bump();
                let mut pats = Vec::new();
                while !self.at_exact(&TokenKind::RParen) && !self.at_exact(&TokenKind::Eof) {
                    pats.push(self.parse_pattern_with_or(allow_or));
                    if !self.eat_exact(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect_exact(&TokenKind::RParen);
                return Pattern::TupleStruct(path, pats, self.span_from(start));
            }

            // Struct pattern with single-segment path
            if self.at_exact(&TokenKind::LBrace) {
                let path = Path {
                    segments: vec![PathSegment {
                        ident: first,
                        args: None,
                    }],
                    span: self.span_from(start),
                };
                return self.parse_struct_pattern(path, start, allow_or);
            }

            // @ binding
            let sub_pat = if self.eat_exact(&TokenKind::At) {
                Some(Box::new(self.parse_pattern_with_or(allow_or)))
            } else {
                None
            };

            return Pattern::Ident(first, Mutability::Immutable, sub_pat, self.span_from(start));
        }

        panic!(
            "unexpected token in pattern: {:?} at {:?}; near {}",
            self.current().kind,
            self.current().span,
            self.token_window()
        );
    }
}
