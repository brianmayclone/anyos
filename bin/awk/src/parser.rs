//! Builds the rules of a program from its tokens.

use alloc::vec;
use alloc::boxed::Box;
use anyos_std::{String, Vec};

use crate::lexer::Token;
use crate::program::{BinOp, Expr, Pattern, Rule, Stmt, UnaryOp};

pub(crate) struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    pub(crate) fn new(tokens: Vec<Token>) -> Self {
        Parser { tokens, pos: 0 }
    }

    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&Token::Eof)
    }

    fn advance(&mut self) -> Token {
        let t = self.tokens.get(self.pos).cloned().unwrap_or(Token::Eof);
        self.pos += 1;
        t
    }

    fn expect(&mut self, expected: &Token) -> bool {
        if core::mem::discriminant(self.peek()) == core::mem::discriminant(expected) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn skip_semis(&mut self) {
        while *self.peek() == Token::Semi {
            self.advance();
        }
    }

    pub(crate) fn parse_program(&mut self) -> Vec<Rule> {
        let mut rules = Vec::new();
        self.skip_semis();
        while *self.peek() != Token::Eof {
            if let Some(rule) = self.parse_rule() {
                rules.push(rule);
            }
            self.skip_semis();
        }
        rules
    }

    fn parse_rule(&mut self) -> Option<Rule> {
        let pattern = match self.peek().clone() {
            Token::Begin => {
                self.advance();
                Pattern::Begin
            }
            Token::End => {
                self.advance();
                Pattern::End
            }
            Token::LBrace => Pattern::All,
            Token::Regex(r) => {
                self.advance();
                Pattern::Regex(r)
            }
            _ => {
                // Could be expression pattern or action-only
                if *self.peek() == Token::Eof {
                    return None;
                }
                let expr = self.parse_expr();
                Pattern::Expr(expr)
            }
        };

        let action = if *self.peek() == Token::LBrace {
            self.parse_block()
        } else {
            // Pattern without action: default is { print $0 }
            match &pattern {
                Pattern::Begin | Pattern::End => {
                    // BEGIN/END require a block
                    vec![Stmt::Print(
                        vec![Expr::Field(Box::new(Expr::Num(0.0)))],
                        None,
                    )]
                }
                _ => {
                    vec![Stmt::Print(
                        vec![Expr::Field(Box::new(Expr::Num(0.0)))],
                        None,
                    )]
                }
            }
        };

        Some(Rule { pattern, action })
    }

    fn parse_block(&mut self) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        self.expect(&Token::LBrace);
        self.skip_semis();
        while *self.peek() != Token::RBrace && *self.peek() != Token::Eof {
            stmts.push(self.parse_stmt());
            self.skip_semis();
        }
        self.expect(&Token::RBrace);
        stmts
    }

    fn parse_stmt(&mut self) -> Stmt {
        match self.peek().clone() {
            Token::Print => {
                self.advance();
                let mut exprs = Vec::new();
                let mut output_file = None;
                if *self.peek() != Token::Semi
                    && *self.peek() != Token::RBrace
                    && *self.peek() != Token::Eof
                    && *self.peek() != Token::Pipe
                {
                    exprs.push(self.parse_expr());
                    while *self.peek() == Token::Comma {
                        self.advance();
                        exprs.push(self.parse_expr());
                    }
                }
                // Handle > redirect in print
                if *self.peek() == Token::Gt {
                    self.advance();
                    let file_expr = self.parse_expr();
                    // For simplicity, evaluate as string later
                    output_file = match file_expr {
                        Expr::Str(s) => Some(s),
                        Expr::Var(v) => Some(v), // will resolve at runtime
                        _ => None,
                    };
                }
                if exprs.is_empty() {
                    exprs.push(Expr::Field(Box::new(Expr::Num(0.0))));
                }
                Stmt::Print(exprs, output_file)
            }
            Token::Printf => {
                self.advance();
                let mut exprs = Vec::new();
                let mut output_file = None;
                exprs.push(self.parse_expr());
                while *self.peek() == Token::Comma {
                    self.advance();
                    exprs.push(self.parse_expr());
                }
                if *self.peek() == Token::Gt {
                    self.advance();
                    let file_expr = self.parse_expr();
                    output_file = match file_expr {
                        Expr::Str(s) => Some(s),
                        Expr::Var(v) => Some(v),
                        _ => None,
                    };
                }
                Stmt::Printf(exprs, output_file)
            }
            Token::If => {
                self.advance();
                self.expect(&Token::LParen);
                let cond = self.parse_expr();
                self.expect(&Token::RParen);
                self.skip_semis();
                let then_stmt = self.parse_stmt();
                self.skip_semis();
                let else_stmt = if *self.peek() == Token::Else {
                    self.advance();
                    self.skip_semis();
                    Some(Box::new(self.parse_stmt()))
                } else {
                    None
                };
                Stmt::If(cond, Box::new(then_stmt), else_stmt)
            }
            Token::While => {
                self.advance();
                self.expect(&Token::LParen);
                let cond = self.parse_expr();
                self.expect(&Token::RParen);
                self.skip_semis();
                let body = self.parse_stmt();
                Stmt::While(cond, Box::new(body))
            }
            Token::Do => {
                self.advance();
                self.skip_semis();
                let body = self.parse_stmt();
                self.skip_semis();
                self.expect(&Token::While);
                self.expect(&Token::LParen);
                let cond = self.parse_expr();
                self.expect(&Token::RParen);
                Stmt::DoWhile(Box::new(body), cond)
            }
            Token::For => {
                self.advance();
                self.expect(&Token::LParen);
                // Check for for(var in array) form
                if let Token::Var(v) = self.peek().clone() {
                    let saved = self.pos;
                    self.advance();
                    if *self.peek() == Token::In {
                        self.advance();
                        if let Token::Var(arr) = self.advance() {
                            self.expect(&Token::RParen);
                            self.skip_semis();
                            let body = self.parse_stmt();
                            return Stmt::ForIn(v, arr, Box::new(body));
                        }
                    }
                    self.pos = saved; // backtrack
                }
                let init = self.parse_stmt();
                self.expect(&Token::Semi);
                let cond = self.parse_expr();
                self.expect(&Token::Semi);
                let update = self.parse_stmt();
                self.expect(&Token::RParen);
                self.skip_semis();
                let body = self.parse_stmt();
                Stmt::For(Box::new(init), cond, Box::new(update), Box::new(body))
            }
            Token::Next => {
                self.advance();
                Stmt::Next
            }
            Token::Exit => {
                self.advance();
                let code = if *self.peek() != Token::Semi && *self.peek() != Token::RBrace {
                    Some(self.parse_expr())
                } else {
                    None
                };
                Stmt::Exit(code)
            }
            Token::Delete => {
                self.advance();
                if let Token::Var(name) = self.advance() {
                    if *self.peek() == Token::LBracket {
                        self.advance();
                        let idx = self.parse_expr();
                        self.expect(&Token::RBracket);
                        Stmt::Delete(name, idx)
                    } else {
                        Stmt::Delete(name, Expr::Str(String::new()))
                    }
                } else {
                    Stmt::ExprStmt(Expr::Num(0.0))
                }
            }
            Token::LBrace => {
                let stmts = self.parse_block();
                Stmt::Block(stmts)
            }
            _ => {
                let expr = self.parse_expr();
                Stmt::ExprStmt(expr)
            }
        }
    }

    fn parse_expr(&mut self) -> Expr {
        self.parse_assign()
    }

    fn parse_assign(&mut self) -> Expr {
        let lhs = self.parse_or();
        match self.peek().clone() {
            Token::Assign => {
                self.advance();
                let rhs = self.parse_assign();
                Expr::Assign(Box::new(lhs), Box::new(rhs))
            }
            Token::PlusAssign => {
                self.advance();
                let rhs = self.parse_assign();
                Expr::CompoundAssign(Box::new(lhs), BinOp::Add, Box::new(rhs))
            }
            Token::MinusAssign => {
                self.advance();
                let rhs = self.parse_assign();
                Expr::CompoundAssign(Box::new(lhs), BinOp::Sub, Box::new(rhs))
            }
            Token::StarAssign => {
                self.advance();
                let rhs = self.parse_assign();
                Expr::CompoundAssign(Box::new(lhs), BinOp::Mul, Box::new(rhs))
            }
            Token::SlashAssign => {
                self.advance();
                let rhs = self.parse_assign();
                Expr::CompoundAssign(Box::new(lhs), BinOp::Div, Box::new(rhs))
            }
            _ => lhs,
        }
    }

    fn parse_or(&mut self) -> Expr {
        let mut lhs = self.parse_and();
        while *self.peek() == Token::Or {
            self.advance();
            let rhs = self.parse_and();
            lhs = Expr::BinOp(Box::new(lhs), BinOp::Or, Box::new(rhs));
        }
        lhs
    }

    fn parse_and(&mut self) -> Expr {
        let mut lhs = self.parse_match();
        while *self.peek() == Token::And {
            self.advance();
            let rhs = self.parse_match();
            lhs = Expr::BinOp(Box::new(lhs), BinOp::And, Box::new(rhs));
        }
        lhs
    }

    fn parse_match(&mut self) -> Expr {
        let lhs = self.parse_comparison();
        match self.peek().clone() {
            Token::Match => {
                self.advance();
                if let Token::Regex(r) = self.advance() {
                    Expr::Match(Box::new(lhs), r)
                } else {
                    lhs
                }
            }
            Token::NotMatch => {
                self.advance();
                if let Token::Regex(r) = self.advance() {
                    Expr::NotMatch(Box::new(lhs), r)
                } else {
                    lhs
                }
            }
            _ => lhs,
        }
    }

    fn parse_comparison(&mut self) -> Expr {
        let lhs = self.parse_concat();
        match self.peek().clone() {
            Token::Eq => {
                self.advance();
                Expr::BinOp(Box::new(lhs), BinOp::Eq, Box::new(self.parse_concat()))
            }
            Token::Ne => {
                self.advance();
                Expr::BinOp(Box::new(lhs), BinOp::Ne, Box::new(self.parse_concat()))
            }
            Token::Lt => {
                self.advance();
                Expr::BinOp(Box::new(lhs), BinOp::Lt, Box::new(self.parse_concat()))
            }
            Token::Gt => {
                self.advance();
                Expr::BinOp(Box::new(lhs), BinOp::Gt, Box::new(self.parse_concat()))
            }
            Token::Le => {
                self.advance();
                Expr::BinOp(Box::new(lhs), BinOp::Le, Box::new(self.parse_concat()))
            }
            Token::Ge => {
                self.advance();
                Expr::BinOp(Box::new(lhs), BinOp::Ge, Box::new(self.parse_concat()))
            }
            _ => lhs,
        }
    }

    fn parse_concat(&mut self) -> Expr {
        let mut lhs = self.parse_add();
        // Concatenation: two expressions next to each other without an operator
        loop {
            match self.peek() {
                Token::Str(_)
                | Token::Num(_)
                | Token::Var(_)
                | Token::Field(_)
                | Token::LParen
                | Token::Not
                | Token::Minus
                | Token::Length
                | Token::Substr
                | Token::Index
                | Token::Split
                | Token::Sub
                | Token::Gsub
                | Token::Sprintf
                | Token::Tolower
                | Token::Toupper
                | Token::Sin
                | Token::Cos
                | Token::Sqrt
                | Token::Log
                | Token::Exp
                | Token::Int
                | Token::Rand
                | Token::Srand
                | Token::Incr
                | Token::Decr => {
                    let rhs = self.parse_add();
                    lhs = Expr::Concat(Box::new(lhs), Box::new(rhs));
                }
                _ => break,
            }
        }
        lhs
    }

    fn parse_add(&mut self) -> Expr {
        let mut lhs = self.parse_mul();
        loop {
            match self.peek() {
                Token::Plus => {
                    self.advance();
                    lhs = Expr::BinOp(Box::new(lhs), BinOp::Add, Box::new(self.parse_mul()));
                }
                Token::Minus => {
                    self.advance();
                    lhs = Expr::BinOp(Box::new(lhs), BinOp::Sub, Box::new(self.parse_mul()));
                }
                _ => break,
            }
        }
        lhs
    }

    fn parse_mul(&mut self) -> Expr {
        let mut lhs = self.parse_unary();
        loop {
            match self.peek() {
                Token::Star => {
                    self.advance();
                    lhs = Expr::BinOp(Box::new(lhs), BinOp::Mul, Box::new(self.parse_unary()));
                }
                Token::Slash => {
                    self.advance();
                    lhs = Expr::BinOp(Box::new(lhs), BinOp::Div, Box::new(self.parse_unary()));
                }
                Token::Percent => {
                    self.advance();
                    lhs = Expr::BinOp(Box::new(lhs), BinOp::Mod, Box::new(self.parse_unary()));
                }
                _ => break,
            }
        }
        lhs
    }

    fn parse_unary(&mut self) -> Expr {
        match self.peek().clone() {
            Token::Minus => {
                self.advance();
                Expr::UnaryOp(UnaryOp::Neg, Box::new(self.parse_unary()))
            }
            Token::Not => {
                self.advance();
                Expr::UnaryOp(UnaryOp::Not, Box::new(self.parse_unary()))
            }
            Token::Incr => {
                self.advance();
                let expr = self.parse_postfix();
                Expr::Incr(Box::new(expr), true)
            }
            Token::Decr => {
                self.advance();
                let expr = self.parse_postfix();
                Expr::Decr(Box::new(expr), true)
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Expr {
        let mut expr = self.parse_primary();
        loop {
            match self.peek().clone() {
                Token::Incr => {
                    self.advance();
                    expr = Expr::Incr(Box::new(expr), false);
                }
                Token::Decr => {
                    self.advance();
                    expr = Expr::Decr(Box::new(expr), false);
                }
                Token::LBracket => {
                    self.advance();
                    let idx = self.parse_expr();
                    self.expect(&Token::RBracket);
                    if let Expr::Var(name) = expr {
                        expr = Expr::ArrayRef(name, Box::new(idx));
                    }
                }
                _ => break,
            }
        }
        expr
    }

    fn parse_primary(&mut self) -> Expr {
        match self.peek().clone() {
            Token::Num(n) => {
                self.advance();
                Expr::Num(n)
            }
            Token::Str(s) => {
                self.advance();
                Expr::Str(s)
            }
            Token::Field(n) => {
                self.advance();
                Expr::Field(Box::new(Expr::Num(n as f64)))
            }
            Token::Var(name) => {
                self.advance();
                // Check for array access
                if *self.peek() == Token::LBracket {
                    self.advance();
                    let idx = self.parse_expr();
                    self.expect(&Token::RBracket);
                    Expr::ArrayRef(name, Box::new(idx))
                } else {
                    Expr::Var(name)
                }
            }
            Token::LParen => {
                self.advance();
                let e = self.parse_expr();
                self.expect(&Token::RParen);
                e
            }
            Token::Getline => {
                self.advance();
                Expr::Getline
            }
            // Built-in functions
            Token::Length
            | Token::Substr
            | Token::Index
            | Token::Split
            | Token::Sub
            | Token::Gsub
            | Token::Sprintf
            | Token::Tolower
            | Token::Toupper
            | Token::Sin
            | Token::Cos
            | Token::Sqrt
            | Token::Log
            | Token::Exp
            | Token::Int
            | Token::Rand
            | Token::Srand => {
                let fname = match self.advance() {
                    Token::Length => "length",
                    Token::Substr => "substr",
                    Token::Index => "index",
                    Token::Split => "split",
                    Token::Sub => "sub",
                    Token::Gsub => "gsub",
                    Token::Sprintf => "sprintf",
                    Token::Tolower => "tolower",
                    Token::Toupper => "toupper",
                    Token::Sin => "sin",
                    Token::Cos => "cos",
                    Token::Sqrt => "sqrt",
                    Token::Log => "log",
                    Token::Exp => "exp",
                    Token::Int => "int",
                    Token::Rand => "rand",
                    Token::Srand => "srand",
                    _ => "",
                };
                let mut args = Vec::new();
                if *self.peek() == Token::LParen {
                    self.advance();
                    if *self.peek() != Token::RParen {
                        args.push(self.parse_expr());
                        while *self.peek() == Token::Comma {
                            self.advance();
                            args.push(self.parse_expr());
                        }
                    }
                    self.expect(&Token::RParen);
                }
                Expr::Call(String::from(fname), args)
            }
            _ => {
                self.advance();
                Expr::Num(0.0)
            }
        }
    }
}
