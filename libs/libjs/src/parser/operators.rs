//! Operators, from assignments down to calls.
use super::*;

impl Parser {
    pub(super) fn parse_expression(&mut self) -> Expr {
        self.depth += 1;
        if self.depth > MAX_PARSER_DEPTH {
            self.depth -= 1;
            self.syntax_error("Maximum nesting depth exceeded");
            return Expr::Undefined;
        }
        let expr = self.parse_assignment_expr();
        self.depth -= 1;
        if matches!(self.peek(), TokenKind::Comma) {
            let mut exprs = vec![expr];
            while self.eat(&TokenKind::Comma) {
                exprs.push(self.parse_assignment_expr());
            }
            Expr::Sequence(exprs)
        } else {
            expr
        }
    }

    pub(super) fn parse_assignment_expr(&mut self) -> Expr {
        self.depth += 1;
        if self.depth > MAX_PARSER_DEPTH {
            self.depth -= 1;
            self.syntax_error("Maximum nesting depth exceeded");
            self.pos = self.tokens.len(); // skip to end
            return Expr::Undefined;
        }
        let expr = self.parse_assignment_inner();
        self.depth -= 1;
        expr
    }

    pub(super) fn parse_assignment_inner(&mut self) -> Expr {
        // Arrow function: (params) => body  or  ident => body
        if self.is_arrow_function() {
            return self.parse_arrow_function(false);
        }

        // Async arrow function: async (params) => body  or  async ident => body
        if self.is_async_arrow_function() {
            self.pos += 1; // skip 'async'
            return self.parse_arrow_function(true);
        }

        let left = self.parse_conditional_expr();

        if let Some(op) = self.assignment_op() {
            // `import(…)` and `import.meta` are never assignable.
            if matches!(&left, Expr::Call { callee, .. } if matches!(&**callee, Expr::Ident(name)
                if matches!(name.as_str(), "__dynamic_import__" | "__import_from__" | "__import_meta__")))
            {
                self.syntax_error("Invalid left-hand side in assignment");
            }
            if matches!(left, Expr::Undefined) {
                let token = self
                    .tokens
                    .get(self.pos)
                    .map(|t| {
                        alloc::format!(
                            "{:?} at token {} line {} bytes {}..{}",
                            t.kind,
                            self.pos,
                            t.span.line,
                            t.span.start,
                            t.span.end
                        )
                    })
                    .unwrap_or_else(|| "Eof".into());
                let previous = self
                    .tokens
                    .get(self.pos.saturating_sub(1))
                    .map(|t| alloc::format!(" previous={:?}", t.kind))
                    .unwrap_or_default();
                let next = self
                    .tokens
                    .get(self.pos + 1)
                    .map(|t| alloc::format!(" next={:?}", t.kind))
                    .unwrap_or_default();
                self.syntax_error(&alloc::format!(
                    "invalid assignment target before {}{}{}",
                    token,
                    previous,
                    next
                ));
            }
            self.pos += 1;
            let right = self.parse_assignment_expr();
            Expr::Assign {
                op,
                left: Box::new(left),
                right: Box::new(right),
            }
        } else {
            left
        }
    }

    pub(super) fn assignment_op(&self) -> Option<AssignOp> {
        match self.peek() {
            TokenKind::Eq => Some(AssignOp::Assign),
            TokenKind::PlusEq => Some(AssignOp::AddAssign),
            TokenKind::MinusEq => Some(AssignOp::SubAssign),
            TokenKind::StarEq => Some(AssignOp::MulAssign),
            TokenKind::SlashEq => Some(AssignOp::DivAssign),
            TokenKind::PercentEq => Some(AssignOp::ModAssign),
            TokenKind::StarStarEq => Some(AssignOp::ExpAssign),
            TokenKind::AmpEq => Some(AssignOp::BitAndAssign),
            TokenKind::PipeEq => Some(AssignOp::BitOrAssign),
            TokenKind::CaretEq => Some(AssignOp::BitXorAssign),
            TokenKind::LtLtEq => Some(AssignOp::ShlAssign),
            TokenKind::GtGtEq => Some(AssignOp::ShrAssign),
            TokenKind::GtGtGtEq => Some(AssignOp::UShrAssign),
            TokenKind::AmpAmpEq => Some(AssignOp::AndAssign),
            TokenKind::PipePipeEq => Some(AssignOp::OrAssign),
            TokenKind::QuestionQuestionEq => Some(AssignOp::NullishAssign),
            _ => None,
        }
    }

    pub(super) fn parse_conditional_expr(&mut self) -> Expr {
        let expr = self.parse_nullish_coalesce();
        if self.eat(&TokenKind::Question) {
            let consequent = self.parse_assignment_expr();
            self.expect(&TokenKind::Colon);
            let alternate = self.parse_assignment_expr();
            Expr::Conditional {
                test: Box::new(expr),
                consequent: Box::new(consequent),
                alternate: Box::new(alternate),
            }
        } else {
            expr
        }
    }

    pub(super) fn parse_nullish_coalesce(&mut self) -> Expr {
        let mut left = self.parse_logical_or();
        while self.eat(&TokenKind::QuestionQuestion) {
            let right = self.parse_logical_or();
            left = Expr::Logical {
                op: LogicalOp::NullishCoalesce,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    pub(super) fn parse_logical_or(&mut self) -> Expr {
        let mut left = self.parse_logical_and();
        while self.eat(&TokenKind::PipePipe) {
            let right = self.parse_logical_and();
            left = Expr::Logical {
                op: LogicalOp::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    pub(super) fn parse_logical_and(&mut self) -> Expr {
        let mut left = self.parse_bitwise_or();
        while self.eat(&TokenKind::AmpAmp) {
            let right = self.parse_bitwise_or();
            left = Expr::Logical {
                op: LogicalOp::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    pub(super) fn parse_bitwise_or(&mut self) -> Expr {
        let mut left = self.parse_bitwise_xor();
        while matches!(self.peek(), TokenKind::Pipe) {
            self.pos += 1;
            let right = self.parse_bitwise_xor();
            left = Expr::Binary {
                op: BinaryOp::BitOr,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    pub(super) fn parse_bitwise_xor(&mut self) -> Expr {
        let mut left = self.parse_bitwise_and();
        while matches!(self.peek(), TokenKind::Caret) {
            self.pos += 1;
            let right = self.parse_bitwise_and();
            left = Expr::Binary {
                op: BinaryOp::BitXor,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    pub(super) fn parse_bitwise_and(&mut self) -> Expr {
        let mut left = self.parse_equality();
        while matches!(self.peek(), TokenKind::Amp) {
            self.pos += 1;
            let right = self.parse_equality();
            left = Expr::Binary {
                op: BinaryOp::BitAnd,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    pub(super) fn parse_equality(&mut self) -> Expr {
        let mut left = self.parse_relational();
        loop {
            let op = match self.peek() {
                TokenKind::EqEq => BinaryOp::Eq,
                TokenKind::BangEq => BinaryOp::Ne,
                TokenKind::EqEqEq => BinaryOp::StrictEq,
                TokenKind::BangEqEq => BinaryOp::StrictNe,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_relational();
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    /// Whether the `in` at the current position is the operator.
    pub(super) fn in_is_operator(&self) -> bool {
        let Some(start) = self.no_in else { return true };
        let (mut brackets, mut depth) = (0, 0);
        for token in self.tokens.get(start..self.pos).unwrap_or_default() {
            match token.kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => brackets += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => brackets -= 1,
                // Colons in brackets may belong to properties and labels.
                TokenKind::Question if brackets == 0 => depth += 1,
                TokenKind::Colon if brackets == 0 => depth -= 1,
                _ => {}
            }
        }
        brackets > 0 || depth > 0
    }

    pub(super) fn parse_relational(&mut self) -> Expr {
        // `#name in object` asks whether the class made the object.
        let private = match self.peek() {
            TokenKind::PrivateIdent(name) if matches!(self.peek2(), TokenKind::In) => Some(self.privates.resolve(name)),
            _ => None,
        };
        let mut left = match private {
            Some(name) => {
                self.pos += 1;
                Expr::String(crate::vm::Vm::mangle_private_name(&name).into())
            }
            None => self.parse_shift(),
        };
        loop {
            let op = match self.peek() {
                TokenKind::Lt => BinaryOp::Lt,
                TokenKind::Gt => BinaryOp::Gt,
                TokenKind::LtEq => BinaryOp::Le,
                TokenKind::GtEq => BinaryOp::Ge,
                TokenKind::Instanceof => BinaryOp::InstanceOf,
                TokenKind::In if self.in_is_operator() => BinaryOp::In,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_shift();
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    pub(super) fn parse_shift(&mut self) -> Expr {
        let mut left = self.parse_additive();
        loop {
            let op = match self.peek() {
                TokenKind::LtLt => BinaryOp::Shl,
                TokenKind::GtGt => BinaryOp::Shr,
                TokenKind::GtGtGt => BinaryOp::UShr,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_additive();
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    pub(super) fn parse_additive(&mut self) -> Expr {
        let mut left = self.parse_multiplicative();
        loop {
            let op = match self.peek() {
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_multiplicative();
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    pub(super) fn parse_multiplicative(&mut self) -> Expr {
        let mut left = self.parse_exponentiation();
        loop {
            let op = match self.peek() {
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                TokenKind::Percent => BinaryOp::Mod,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_exponentiation();
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    pub(super) fn parse_exponentiation(&mut self) -> Expr {
        let base = self.parse_unary();
        if self.eat(&TokenKind::StarStar) {
            let exp = self.parse_exponentiation(); // right-associative
            Expr::Binary {
                op: BinaryOp::Exp,
                left: Box::new(base),
                right: Box::new(exp),
            }
        } else {
            base
        }
    }

    pub(super) fn parse_unary(&mut self) -> Expr {
        match self.peek() {
            TokenKind::Bang => {
                self.pos += 1;
                let arg = self.parse_unary();
                Expr::Unary {
                    op: UnaryOp::Not,
                    argument: Box::new(arg),
                    prefix: true,
                }
            }
            TokenKind::Tilde => {
                self.pos += 1;
                let arg = self.parse_unary();
                Expr::Unary {
                    op: UnaryOp::BitNot,
                    argument: Box::new(arg),
                    prefix: true,
                }
            }
            TokenKind::Minus => {
                self.pos += 1;
                let arg = self.parse_unary();
                Expr::Unary {
                    op: UnaryOp::Neg,
                    argument: Box::new(arg),
                    prefix: true,
                }
            }
            TokenKind::Plus => {
                self.pos += 1;
                let arg = self.parse_unary();
                Expr::Unary {
                    op: UnaryOp::Pos,
                    argument: Box::new(arg),
                    prefix: true,
                }
            }
            TokenKind::Typeof => {
                self.pos += 1;
                let arg = self.parse_unary();
                Expr::Typeof(Box::new(arg))
            }
            TokenKind::Void => {
                self.pos += 1;
                let arg = self.parse_unary();
                Expr::Void(Box::new(arg))
            }
            TokenKind::Delete => {
                self.pos += 1;
                let arg = self.parse_unary();
                Expr::Delete(Box::new(arg))
            }
            TokenKind::Await if self.within.is_async || self.module_url.is_some() => {
                self.pos += 1;
                let arg = self.parse_unary();
                Expr::Await(Box::new(arg))
            }
            TokenKind::PlusPlus => {
                self.pos += 1;
                let arg = self.parse_unary();
                Expr::Update {
                    op: UpdateOp::Inc,
                    argument: Box::new(arg),
                    prefix: true,
                }
            }
            TokenKind::MinusMinus => {
                self.pos += 1;
                let arg = self.parse_unary();
                Expr::Update {
                    op: UpdateOp::Dec,
                    argument: Box::new(arg),
                    prefix: true,
                }
            }
            _ => self.parse_postfix(),
        }
    }

    pub(super) fn parse_postfix(&mut self) -> Expr {
        let mut expr = self.parse_call_expr();
        // After a line end, `++` belongs to what follows.
        if self.on_new_line() {
            return expr;
        }
        match self.peek() {
            TokenKind::PlusPlus => {
                self.pos += 1;
                expr = Expr::Update {
                    op: UpdateOp::Inc,
                    argument: Box::new(expr),
                    prefix: false,
                };
            }
            TokenKind::MinusMinus => {
                self.pos += 1;
                expr = Expr::Update {
                    op: UpdateOp::Dec,
                    argument: Box::new(expr),
                    prefix: false,
                };
            }
            _ => {}
        }
        expr
    }

    pub(super) fn parse_call_expr(&mut self) -> Expr {
        let mut expr = self.parse_left_hand_side_expr();

        loop {
            match self.peek() {
                TokenKind::LParen => {
                    let args = self.parse_arguments();
                    expr = Expr::Call {
                        callee: Box::new(expr),
                        arguments: args,
                    };
                }
                TokenKind::Dot => {
                    self.pos += 1;
                    // Handle private field access: obj.#field
                    let prop = if let TokenKind::PrivateIdent(ref name) = self.peek().clone() {
                        let n = self.privates.resolve(name);
                        self.pos += 1;
                        n
                    } else {
                        self.property_name()
                    };
                    expr = Expr::Member {
                        object: Box::new(expr),
                        property: prop,
                        computed: false,
                    };
                }
                TokenKind::QuestionDot => {
                    self.pos += 1;
                    if matches!(self.peek(), TokenKind::LParen) {
                        // Optional call: expr?.(args)
                        let args = self.parse_arguments();
                        expr = Expr::OptionalCall {
                            callee: Box::new(expr),
                            arguments: args,
                        };
                    } else if matches!(self.peek(), TokenKind::LBracket) {
                        // Optional computed access: expr?.[key]
                        self.pos += 1;
                        let index = self.parse_expression();
                        self.expect(&TokenKind::RBracket);
                        expr = Expr::OptionalIndex {
                            object: Box::new(expr),
                            index: Box::new(index),
                        };
                    } else {
                        // Optional property access: expr?.prop, expr?.#field
                        let prop = if let TokenKind::PrivateIdent(name) = self.peek().clone() {
                            self.pos += 1;
                            self.privates.resolve(&name)
                        } else {
                            self.property_name()
                        };
                        expr = Expr::OptionalChain {
                            object: Box::new(expr),
                            property: prop,
                        };
                    }
                }
                TokenKind::LBracket => {
                    self.pos += 1;
                    let index = self.parse_expression();
                    self.expect(&TokenKind::RBracket);
                    expr = Expr::Index {
                        object: Box::new(expr),
                        index: Box::new(index),
                    };
                }
                // Tagged template: expr`template`
                TokenKind::Template(ref template) => {
                    let template = template.clone();
                    self.pos += 1;
                    expr = Expr::TaggedTemplate {
                        tag: Box::new(expr),
                        texts: template.texts.clone(),
                        expressions: self.parse_template_expressions(&template),
                    };
                }
                _ => break,
            }
        }
        expr
    }

    /// The expressions of a template see everything the code around them does.
    pub(super) fn parse_template_expressions(&mut self, template: &Template) -> Vec<Expr> {
        let mut expressions = Vec::with_capacity(template.expressions.len());
        for tokens in &template.expressions {
            let mut inner = Self::new(tokens.clone());
            inner.references = core::mem::take(&mut self.references);
            inner.source = self.source.clone();
            inner.module_url = self.module_url.clone();
            inner.allow_super = self.allow_super;
            inner.within = self.within;
            inner.privates = self.privates.clone();
            inner.depth = self.depth;
            expressions.push(inner.parse_expression());
            if inner.errors.is_empty() && !matches!(inner.peek(), TokenKind::Eof) {
                inner.syntax_error("Missing } in template expression");
            }
            self.errors.append(&mut inner.errors);
            self.references = inner.references;
            self.saw_super |= inner.saw_super;
        }
        expressions
    }

    pub(super) fn parse_new_callee_expr(&mut self) -> Expr {
        let mut expr = if matches!(self.peek(), TokenKind::New) {
            self.parse_left_hand_side_expr()
        } else {
            self.parse_primary()
        };

        loop {
            match self.peek() {
                TokenKind::Dot => {
                    self.pos += 1;
                    let prop = if let TokenKind::PrivateIdent(ref name) = self.peek().clone() {
                        let n = self.privates.resolve(name);
                        self.pos += 1;
                        n
                    } else {
                        self.property_name()
                    };
                    expr = Expr::Member {
                        object: Box::new(expr),
                        property: prop,
                        computed: false,
                    };
                }
                TokenKind::LBracket => {
                    self.pos += 1;
                    let index = self.parse_expression();
                    self.expect(&TokenKind::RBracket);
                    expr = Expr::Index {
                        object: Box::new(expr),
                        index: Box::new(index),
                    };
                }
                _ => break,
            }
        }

        expr
    }

    pub(super) fn parse_arguments(&mut self) -> Vec<Expr> {
        self.expect(&TokenKind::LParen);
        let mut args = Vec::new();
        self.depth += 1;
        while !matches!(self.peek(), TokenKind::RParen | TokenKind::Eof) {
            if self.eat(&TokenKind::DotDotDot) {
                let expr = self.parse_assignment_expr();
                args.push(Expr::Spread(Box::new(expr)));
            } else {
                args.push(self.parse_assignment_expr());
            }
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.depth -= 1;
        self.expect(&TokenKind::RParen);
        args.shrink_to_fit();
        args
    }

    pub(super) fn parse_left_hand_side_expr(&mut self) -> Expr {
        if matches!(self.peek(), TokenKind::New) {
            if matches!(self.peek2(), TokenKind::Dot) {
                // `new.target` meta-property
                self.pos += 1; // consume `new`
                self.pos += 1; // consume `.`
                let ident = self.ident_str();
                if ident == "target" {
                    return Expr::NewTarget;
                }
                // Invalid: `new.<something>` other than `target`
                self.syntax_error("expected 'target' after 'new.'");
                return Expr::Undefined;
            }
            self.pos += 1;
            let callee = self.parse_new_callee_expr();
            let arguments = if matches!(self.peek(), TokenKind::LParen) {
                self.parse_arguments()
            } else {
                Vec::new()
            };
            return Expr::New {
                callee: Box::new(callee),
                arguments,
            };
        }
        self.parse_primary()
    }
}
