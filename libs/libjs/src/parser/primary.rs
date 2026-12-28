//! Names, literals and brackets.
use super::*;

impl Parser {
    pub(super) fn parse_primary(&mut self) -> Expr {
        self.depth += 1;
        if self.depth > MAX_PARSER_DEPTH {
            self.depth -= 1;
            self.syntax_error("Maximum nesting depth exceeded");
            self.pos = self.tokens.len(); // skip to end
            return Expr::Undefined;
        }
        let result = self.parse_primary_inner();
        self.depth -= 1;
        result
    }

    pub(super) fn parse_primary_inner(&mut self) -> Expr {
        match self.peek().clone() {
            TokenKind::Number(n) => {
                self.pos += 1;
                Expr::Number(n)
            }
            TokenKind::BigInt(s) => {
                self.pos += 1;
                Expr::BigIntLit(s)
            }
            TokenKind::String(s) => {
                self.pos += 1;
                Expr::String(s)
            }
            TokenKind::Template(template) => {
                self.pos += 1;
                Expr::Template {
                    texts: template.texts.iter().map(|(text, _)| text.clone()).collect(),
                    expressions: self.parse_template_expressions(&template),
                }
            }
            TokenKind::RegExp(parts) => {
                self.pos += 1;
                let (pattern, flags) = *parts;
                Expr::RegExp { pattern, flags }
            }
            TokenKind::Bool(b) => {
                self.pos += 1;
                Expr::Bool(b)
            }
            TokenKind::Null => {
                self.pos += 1;
                Expr::Null
            }
            TokenKind::Undefined => {
                self.pos += 1;
                Expr::Undefined
            }
            TokenKind::This => {
                self.pos += 1;
                Expr::This
            }
            TokenKind::Ident(s) => {
                self.pos += 1;
                self.refer(&s);
                Expr::Ident(s)
            }
            TokenKind::As
            | TokenKind::From
            | TokenKind::Of
            | TokenKind::Await
            | TokenKind::Let
            | TokenKind::Import => {
                // These are contextual keywords in JavaScript. They are only
                // special in specific grammar positions (`import ... as ...`,
                // `for (... of ...)`, modules/async functions, lexical decls),
                // but minified bundles also use them as ordinary names.
                let name = self.ident_str();
                if name == "import" {
                    // In expression position, `import(specifier)` is the
                    // dynamic import operator. Static import declarations are
                    // parsed in statement position before we get here.
                    self.parse_import_expr()
                } else {
                    self.refer(&name);
                    Expr::Ident(name)
                }
            }
            TokenKind::LParen => {
                self.pos += 1;
                let expr = self.parse_expression();
                self.expect(&TokenKind::RParen);
                if matches!(self.peek(), TokenKind::Dot | TokenKind::LBracket)
                    && matches!(expr, Expr::OptionalChain { .. } | Expr::OptionalIndex { .. } | Expr::OptionalCall { .. }
                        | Expr::Member { .. } | Expr::Index { .. } | Expr::Call { .. })
                {
                    // Parentheses end an optional chain: (a?.b).c may throw.
                    return Expr::Sequence(vec![expr]);
                }
                expr
            }
            TokenKind::LBracket => self.parse_array_literal(),
            TokenKind::LBrace => self.parse_object_literal(),
            TokenKind::Function => self.parse_function_expr(false),
            TokenKind::Async => {
                if matches!(self.peek2(), TokenKind::Function) {
                    self.pos += 1;
                    self.parse_function_expr(true)
                } else {
                    self.pos += 1;
                    self.refer("async");
                    Expr::Ident(String::from("async"))
                }
            }
            TokenKind::Class => self.parse_class_expr(),
            TokenKind::Super => {
                self.pos += 1;
                if self.allow_super == 0 {
                    self.syntax_error(
                        "super is only valid inside class bodies or object literal methods",
                    );
                    Expr::Undefined
                } else {
                    self.saw_super = true;
                    self.refer("super");
                    Expr::Ident(String::from("super"))
                }
            }
            TokenKind::Yield if !self.within.is_generator => {
                let name = self.ident_str();
                self.refer(&name);
                Expr::Ident(name)
            }
            TokenKind::Yield => {
                self.pos += 1;
                if self.on_new_line() {
                    return Expr::Yield(None);
                }
                // yield* expr  (delegate)
                if self.eat(&TokenKind::Star) {
                    let arg = self.parse_assignment_expr();
                    Expr::YieldDelegate(Box::new(arg))
                } else if matches!(
                    self.peek(),
                    TokenKind::Semicolon
                        | TokenKind::RBrace
                        | TokenKind::RParen
                        | TokenKind::RBracket
                        | TokenKind::Comma
                        | TokenKind::Colon
                        | TokenKind::Eof
                ) {
                    Expr::Yield(None)
                } else {
                    let arg = self.parse_assignment_expr();
                    Expr::Yield(Some(Box::new(arg)))
                }
            }
            _ => {
                // Skip the token and go on to find the end.
                self.unexpected();
                self.pos += 1;
                Expr::Undefined
            }
        }
    }

    pub(super) fn parse_array_literal(&mut self) -> Expr {
        self.expect(&TokenKind::LBracket);
        let mut elements = Vec::new();
        while !matches!(self.peek(), TokenKind::RBracket | TokenKind::Eof) {
            if self.eat(&TokenKind::Comma) {
                elements.push(None);
                continue;
            }
            if self.eat(&TokenKind::DotDotDot) {
                let expr = self.parse_assignment_expr();
                elements.push(Some(Expr::Spread(Box::new(expr))));
            } else {
                elements.push(Some(self.parse_assignment_expr()));
            }
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBracket);
        elements.shrink_to_fit();
        Expr::Array(elements)
    }

    pub(super) fn parse_object_literal(&mut self) -> Expr {
        self.expect(&TokenKind::LBrace);
        let mut props = Vec::new();
        while !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
            if self.eat(&TokenKind::DotDotDot) {
                let expr = self.parse_assignment_expr();
                props.push(ObjProp {
                    key: PropKey::Ident(String::from("...")),
                    value: expr,
                    kind: PropKind::Init,
                    shorthand: false,
                    uses_super: false,
                });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                continue;
            }

            let first = self.pos;
            // Check for async method shorthand: { async foo() { } }
            // async is a modifier when followed by an identifier/keyword + '(' (not colon/comma)
            let is_async_method = matches!(self.peek(), TokenKind::Async)
                && !matches!(
                    self.peek2(),
                    TokenKind::Colon | TokenKind::Comma | TokenKind::RBrace | TokenKind::LParen
                );
            if is_async_method {
                self.pos += 1; // skip 'async'
                let is_generator = self.eat(&TokenKind::Star);
                let key = self.parse_prop_key();
                let mut start = self.function_start(first, true, is_generator);
                let params = self.function_params(&mut start);
                self.expect(&TokenKind::LBrace);
                let outer_super = core::mem::take(&mut self.saw_super);
                self.allow_super += 1;
                let body = self.parse_block_body();
                self.expect(&TokenKind::RBrace);
                let source = self.function_source(start, None, &params, &body, false);
                self.allow_super = self.allow_super.saturating_sub(1);
                let uses_super = core::mem::replace(&mut self.saw_super, outer_super);
                props.push(ObjProp {
                    key,
                    value: Expr::FunctionExpr {
                        name: None,
                        params,
                        body,
                        is_async: true,
                        is_generator,
                        source,
                    },
                    kind: PropKind::Method,
                    shorthand: false,
                    uses_super,
                });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                continue;
            }

            // Generator method shorthand: { *foo() { } }
            if matches!(self.peek(), TokenKind::Star) {
                self.pos += 1; // skip '*'
                let key = self.parse_prop_key();
                let mut start = self.function_start(first, false, true);
                let params = self.function_params(&mut start);
                self.expect(&TokenKind::LBrace);
                let outer_super = core::mem::take(&mut self.saw_super);
                self.allow_super += 1;
                let body = self.parse_block_body();
                self.expect(&TokenKind::RBrace);
                let source = self.function_source(start, None, &params, &body, false);
                self.allow_super = self.allow_super.saturating_sub(1);
                let uses_super = core::mem::replace(&mut self.saw_super, outer_super);
                props.push(ObjProp {
                    key,
                    value: Expr::FunctionExpr {
                        name: None,
                        params,
                        body,
                        is_async: false,
                        is_generator: true,
                        source,
                    },
                    kind: PropKind::Method,
                    shorthand: false,
                    uses_super,
                });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                continue;
            }

            // Check for get/set accessor
            let is_get = matches!(self.peek(), TokenKind::Ident(ref s) if s == "get");
            let is_set = matches!(self.peek(), TokenKind::Ident(ref s) if s == "set");
            if (is_get || is_set)
                && !matches!(
                    self.peek2(),
                    TokenKind::Colon | TokenKind::Comma | TokenKind::RBrace | TokenKind::LParen
                )
            {
                let accessor_kind = if is_get { PropKind::Get } else { PropKind::Set };
                self.pos += 1; // skip 'get' or 'set'
                let key = self.parse_prop_key();
                let mut start = self.function_start(first, false, false);
                let params = self.function_params(&mut start);
                self.expect(&TokenKind::LBrace);
                let outer_super = core::mem::take(&mut self.saw_super);
                self.allow_super += 1;
                let body = self.parse_block_body();
                self.expect(&TokenKind::RBrace);
                let source = self.function_source(start, None, &params, &body, false);
                self.allow_super = self.allow_super.saturating_sub(1);
                let uses_super = core::mem::replace(&mut self.saw_super, outer_super);
                props.push(ObjProp {
                    key,
                    value: Expr::FunctionExpr {
                        name: None,
                        params,
                        body,
                        is_async: false,
                        is_generator: false,
                        source,
                    },
                    kind: accessor_kind,
                    shorthand: false,
                    uses_super,
                });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                continue;
            }

            let key = self.parse_prop_key();

            // Shorthand property: { x } → { x: x }
            // CoverInitializedName: { x = default } → { x: x = default }
            if matches!(
                self.peek(),
                TokenKind::Comma | TokenKind::RBrace | TokenKind::Eq
            ) {
                if let PropKey::Ident(ref name) = key {
                    self.refer(name);
                    let value = if self.eat(&TokenKind::Eq) {
                        // { x = default } — shorthand with default (destructuring pattern)
                        let default = self.parse_assignment_expr();
                        Expr::Assign {
                            op: AssignOp::Assign,
                            left: Box::new(Expr::Ident(name.clone())),
                            right: Box::new(default),
                        }
                    } else {
                        Expr::Ident(name.clone())
                    };
                    props.push(ObjProp {
                        key: key.clone(),
                        value,
                        kind: PropKind::Init,
                        shorthand: true,
                    uses_super: false,
                    });
                    self.eat(&TokenKind::Comma);
                    continue;
                }
            }

            // Method shorthand: { foo() { } }
            if matches!(self.peek(), TokenKind::LParen) {
                let mut start = self.function_start(first, false, false);
                let params = self.function_params(&mut start);
                self.expect(&TokenKind::LBrace);
                let outer_super = core::mem::take(&mut self.saw_super);
                self.allow_super += 1;
                let body = self.parse_block_body();
                self.expect(&TokenKind::RBrace);
                let source = self.function_source(start, None, &params, &body, false);
                self.allow_super = self.allow_super.saturating_sub(1);
                let uses_super = core::mem::replace(&mut self.saw_super, outer_super);
                props.push(ObjProp {
                    key,
                    value: Expr::FunctionExpr {
                        name: None,
                        params,
                        body,
                        is_async: false,
                        is_generator: false,
                        source,
                    },
                    kind: PropKind::Method,
                    shorthand: false,
                    uses_super,
                });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                continue;
            }

            self.expect(&TokenKind::Colon);
            let value = self.parse_assignment_expr();
            props.push(ObjProp {
                key,
                value,
                kind: PropKind::Init,
                shorthand: false,
                    uses_super: false,
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBrace);
        props.shrink_to_fit();
        Expr::Object(props)
    }
}
