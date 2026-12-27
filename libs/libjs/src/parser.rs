//! Recursive descent JavaScript parser.
//!
//! Parses a token stream into an AST (Abstract Syntax Tree).

use alloc::boxed::Box;
use alloc::format;
use crate::name::Name as String;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use crate::ast::*;
use crate::token::{Template, Token, TokenKind};

pub(crate) mod privates;

pub struct Parser {
    pub(crate) debug_script: Option<u32>,
    tokens: Vec<Token>,
    source: Option<alloc::rc::Rc<str>>,
    matching_rbrace: Vec<u32>,
    pos: usize,
    pub errors: Vec<alloc::string::String>,
    /// Where the initializer of a `for` loop starts that is being parsed. An
    /// `in` outside of its brackets makes it a for-in loop and is no operator
    /// ([~In] in the grammar).
    no_in: Option<usize>,
    /// Parser recursion depth — prevents stack overflow on deeply nested input.
    depth: usize,
    /// Whether `super` is currently syntactically valid.
    allow_super: usize,
    /// The code of the innermost method said `super`.
    saw_super: bool,
    within: Within,
    /// Address of the module being parsed, for `import.meta` and `import()`.
    module_url: Option<String>,
    exports: Vec<ExportSpecifier>,
    references: References,
    /// Private names of the classes around this place.
    privates: privates::Scope,
}

/// Functions with fewer tokens are compiled together with their surroundings.
const OUTLINE_TOKENS: usize = 32;

/// Names used by the functions being parsed.
#[derive(Default)]
struct References {
    ids: crate::table::Table<u32>,
    names: Vec<String>,
    /// Per name, the last pass that met it.
    seen: Vec<u32>,
    pass: u32,
    list: Vec<u32>,
}

impl References {
    fn id(&mut self, name: &str) -> u32 {
        if let Some(id) = self.ids.get(name) {
            return *id;
        }
        let id = self.names.len() as u32;
        self.ids.insert(name.into(), id);
        self.names.push(name.into());
        self.seen.push(0);
        id
    }

    fn mark(&mut self, name: &str) {
        let id = self.id(name) as usize;
        self.seen[id] = self.pass;
    }

    /// Leave a function whose references begin at `start`, those of its body
    /// at `body_start`. Only the names it does not declare itself remain.
    /// Names of inner blocks may remain as well.
    fn leave(&mut self, start: usize, body_start: usize, name: Option<&str>, params: &[Param], body: &[Stmt], is_arrow: bool) {
        self.pass += 1;
        if !is_arrow {
            self.mark("arguments");
        }
        if let Some(name) = name {
            self.mark(name);
        }
        for param in params {
            crate::compiler::Compiler::collect_pattern_names(&param.pattern, self);
        }
        let mut kept = start;
        for at in start..self.list.len() {
            if at == body_start {
                // Defaults do not see the declarations of the body.
                crate::compiler::Compiler::collect_function_names(body, self);
            }
            let id = self.list[at];
            if self.seen[id as usize] != self.pass {
                self.seen[id as usize] = self.pass;
                self.list[kept] = id;
                kept += 1;
            }
        }
        self.list.truncate(kept);
    }
}

impl crate::compiler::NameSink for References {
    fn add(&mut self, name: &String) {
        self.mark(name);
    }
}

/// The kind of the innermost function. It decides whether `await` and `yield`
/// are operators or ordinary names.
#[derive(Clone, Copy, Default)]
pub(crate) struct Within {
    pub is_async: bool,
    pub is_generator: bool,
}

/// Where the parts of a function begin.
struct FunctionStart {
    /// What surrounds the function.
    outer: Within,
    no_in: Option<usize>,
    first: usize,
    params: usize,
    refs: usize,
    body_refs: usize,
}

/// Maximum parser recursion depth before bailing out with a SyntaxError.
///
/// Modern minified framework bundles regularly create expression trees deeper
/// than 128 levels (nested conditionals/calls/sequences). Keep this high enough
/// for real-world pages while still retaining a hard guard against pathological
/// input exhausting the VM stack.
///
/// An expression in brackets counts at least twice. That keeps the deepest
/// tree within the 8 MiB stack of the threads that parse.
const MAX_PARSER_DEPTH: usize = 2048;

/// Per opening brace the token of the closing one, zero without one.
fn build_matching_rbrace(tokens: &[Token]) -> Vec<u32> {
    let mut matches = vec![0; tokens.len()];
    let mut stack = Vec::new();
    for (idx, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::LBrace => stack.push(idx),
            TokenKind::RBrace => {
                if let Some(open_idx) = stack.pop() {
                    matches[open_idx] = idx as u32;
                }
            }
            TokenKind::Eof => break,
            _ => {}
        }
    }
    matches
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        let matching_rbrace = build_matching_rbrace(&tokens);
        Parser {
            debug_script: None,
            tokens,
            source: None,
            matching_rbrace,
            pos: 0,
            errors: Vec::new(),
            no_in: None,
            depth: 0,
            allow_super: 0,
            saw_super: false,
            within: Within::default(),
            module_url: None,
            exports: Vec::new(),
            references: References::default(),
            privates: privates::Scope::default(),
        }
    }

    /// Tokenize and keep the text, so functions can report their source.
    pub fn from_source(source: &str) -> Self {
        let mut parser = Self::new(crate::lexer::Lexer::tokenize(source));
        parser.source = Some(source.into());
        parser
    }

    pub(crate) fn source(&self) -> Option<alloc::rc::Rc<str>> {
        self.source.clone()
    }

    /// Parse a module. An unknown address stands for the document's.
    pub fn for_module(source: &str, url: &str) -> Self {
        let mut parser = Self::from_source(source);
        parser.module_url = Some(url.into());
        parser
    }

    /// Parse a function again, now to compile it.
    pub(crate) fn function(text: &SourceText) -> (Vec<Param>, Vec<Stmt>) {
        let (Some(source), Some(outline)) = (text.whole(), text.outline()) else {
            return Default::default();
        };
        let tokens = crate::lexer::Lexer::tokenize_part(source, outline.start, outline.end, outline.line);
        let mut parser = Self::new(tokens);
        parser.source = Some(source.clone());
        parser.module_url = outline.module_url.clone();
        parser.allow_super = outline.allow_super;
        parser.within = outline.within;
        parser.privates = outline.privates.clone();
        if outline.is_arrow {
            return match parser.parse_arrow_function(outline.within.is_async) {
                Expr::Arrow { params, body: ArrowBody::Block(body), .. } => (params, body),
                Expr::Arrow { params, body: ArrowBody::Expr(value), .. } => (params, vec![Stmt::Return(Some(*value))]),
                _ => Default::default(),
            };
        }
        let params = parser.parse_params();
        parser.expect(&TokenKind::LBrace);
        let body = parser.parse_block_body();
        (params, body)
    }

    fn refer(&mut self, name: &str) {
        let id = self.references.id(name);
        self.references.list.push(id);
    }

    fn function_start(&mut self, first: usize, is_async: bool, is_generator: bool) -> FunctionStart {
        let refs = self.references.list.len();
        let outer = core::mem::replace(&mut self.within, Within { is_async, is_generator });
        FunctionStart { outer, no_in: self.no_in.take(), first, params: self.pos, refs, body_refs: refs }
    }

    fn function_params(&mut self, start: &mut FunctionStart) -> Vec<Param> {
        let params = self.parse_params();
        start.body_refs = self.references.list.len();
        params
    }

    /// Source of the function just parsed, with an outline if it need not be
    /// compiled before its first call.
    fn function_source(&mut self, start: FunctionStart, name: Option<&str>, params: &[Param], body: &[Stmt], is_arrow: bool) -> SourceText {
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
    fn called_at_once(&self, first: usize) -> bool {
        let before = |back: usize| first.checked_sub(back).map(|at| &self.tokens[at].kind);
        match before(1) {
            Some(TokenKind::Bang | TokenKind::Plus | TokenKind::Minus | TokenKind::Tilde | TokenKind::Void) => true,
            Some(TokenKind::LParen) => !matches!(before(2), Some(TokenKind::Ident(_) | TokenKind::RParen | TokenKind::RBracket)),
            _ => false,
        }
    }

    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    /// Text from the token at `first` up to the last consumed token.
    fn source_since(&self, first: usize) -> SourceText {
        match (&self.source, self.tokens.get(first), self.tokens.get(self.pos.saturating_sub(1))) {
            (Some(source), Some(first), Some(last)) => {
                SourceText::new(source, first.span.start, last.span.end, None)
            }
            _ => SourceText::default(),
        }
    }

    /// Return the number of tokens that were NOT consumed by parse_program().
    pub fn remaining_tokens(&self) -> usize {
        if self.pos >= self.tokens.len() {
            0
        } else {
            self.tokens.len() - self.pos
        }
    }

    /// Current token index (for diagnostics).
    pub fn current_pos(&self) -> usize {
        self.pos
    }

    /// Get token at a specific index (for diagnostics).
    pub fn token_at(&self, idx: usize) -> Option<&Token> {
        self.tokens.get(idx)
    }

    fn syntax_error(&mut self, msg: &str) {
        // The first one is reported. Text that is no script has thousands.
        if self.errors.len() < 16 {
            self.errors.push(msg.into());
        }
    }

    /// Report the current token as misplaced.
    fn unexpected(&mut self) {
        let text = self.tokens.get(self.pos).zip(self.source.as_deref())
            .and_then(|(token, source)| source.get(token.span.start as usize..token.span.end as usize)).unwrap_or("");
        let message = match self.peek() {
            TokenKind::Eof => alloc::string::String::from("Unexpected end of input"),
            TokenKind::Ident(name) => alloc::format!("Unexpected identifier '{name}'"),
            TokenKind::Number(_) => "Unexpected number".into(),
            TokenKind::String(_) => "Unexpected string".into(),
            _ => alloc::format!("Unexpected token '{}'", text.chars().take(40).collect::<alloc::string::String>()),
        };
        self.syntax_error(&message);
    }

    /// Whether the current token starts a new line.
    fn on_new_line(&self) -> bool {
        self.pos == 0 || match (self.tokens.get(self.pos), self.tokens.get(self.pos - 1)) {
            (Some(token), Some(before)) => token.span.line != before.span.line,
            _ => true,
        }
    }

    /// Parse a complete JavaScript program.
    pub fn parse_program(&mut self) -> Program {
        let mut body = Vec::new();
        let mut stmt_lines = Vec::new();
        while !self.at_end() {
            // Record the source line of the first token of each statement.
            let line = if self.pos < self.tokens.len() {
                self.tokens[self.pos].span.line
            } else {
                0
            };
            if let Some(stmt) = self.parse_statement() {
                if let Some(point) = self.debug_point(&stmt, line) {
                    body.push(point);
                    stmt_lines.push(line);
                }
                body.push(stmt);
                stmt_lines.push(line);
            }
        }
        // The recovery above finds an end for blocks that have none.
        if self.errors.is_empty() && self.tokens.iter().zip(&self.matching_rbrace)
            .any(|(token, &end)| end == 0 && matches!(token.kind, TokenKind::LBrace))
        {
            self.syntax_error("Unexpected end of input");
        }
        if !self.exports.is_empty() {
            body.push(Stmt::Export(ExportDecl::Named(core::mem::take(&mut self.exports))));
            stmt_lines.push(0);
        }
        Program { body, stmt_lines }
    }

    // ── Helpers ──

    fn peek(&self) -> &TokenKind {
        if self.pos < self.tokens.len() {
            &self.tokens[self.pos].kind
        } else {
            &TokenKind::Eof
        }
    }

    fn peek2(&self) -> &TokenKind {
        if self.pos + 1 < self.tokens.len() {
            &self.tokens[self.pos + 1].kind
        } else {
            &TokenKind::Eof
        }
    }

    fn peek3(&self) -> &TokenKind {
        if self.pos + 2 < self.tokens.len() {
            &self.tokens[self.pos + 2].kind
        } else {
            &TokenKind::Eof
        }
    }

    fn advance(&mut self) -> &Token {
        let tok = &self.tokens[self.pos.min(self.tokens.len() - 1)];
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn at_end(&self) -> bool {
        matches!(self.peek(), TokenKind::Eof)
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        if core::mem::discriminant(self.peek()) == core::mem::discriminant(kind) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, kind: &TokenKind) {
        if !self.eat(kind) {
            self.unexpected();
            // Recover conservatively.  Do not consume closing delimiters that
            // may belong to an outer construct; large minified bundles rely on
            // deeply nested functions/blocks, and stealing an outer `}` can
            // make the parser swallow the rest of the file into the wrong body.
            if !matches!(
                self.peek(),
                TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket | TokenKind::Eof
            ) {
                self.pos += 1;
            }
        }
    }

    fn eat_semicolon(&mut self) {
        if !self.eat(&TokenKind::Semicolon) && !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) && !self.on_new_line() {
            self.unexpected();
        }
    }

    /// Check if a token is a contextual keyword that can be used as an identifier
    /// (function name, variable name, etc.).  These are NOT reserved words per
    /// ECMAScript — they only have special meaning in specific syntactic contexts
    /// (e.g. `import ... as ...`, `for ... of ...`).
    fn is_contextual_keyword(&self, kind: &TokenKind) -> bool {
        matches!(
            kind,
            TokenKind::As | TokenKind::From | TokenKind::Of |
            TokenKind::Async | TokenKind::Yield | TokenKind::Await |
            TokenKind::Let |
            // Some keywords used as identifiers in minified bundles
            TokenKind::Catch | TokenKind::Finally | TokenKind::Extends |
            TokenKind::Export | TokenKind::Import | TokenKind::Default
        )
    }

    fn ident_str(&mut self) -> String {
        match self.peek().clone() {
            TokenKind::Ident(s) => {
                self.pos += 1;
                s
            }
            TokenKind::PrivateIdent(s) => {
                self.pos += 1;
                self.privates.resolve(&s)
            }
            // Keywords are valid property names after `.` in member expressions.
            TokenKind::Delete => {
                self.pos += 1;
                String::from("delete")
            }
            TokenKind::In => {
                self.pos += 1;
                String::from("in")
            }
            TokenKind::Return => {
                self.pos += 1;
                String::from("return")
            }
            TokenKind::New => {
                self.pos += 1;
                String::from("new")
            }
            TokenKind::Class => {
                self.pos += 1;
                String::from("class")
            }
            TokenKind::Super => {
                self.pos += 1;
                String::from("super")
            }
            TokenKind::This => {
                self.pos += 1;
                String::from("this")
            }
            TokenKind::Default => {
                self.pos += 1;
                String::from("default")
            }
            TokenKind::Var => {
                self.pos += 1;
                String::from("var")
            }
            TokenKind::Let => {
                self.pos += 1;
                String::from("let")
            }
            TokenKind::Const => {
                self.pos += 1;
                String::from("const")
            }
            TokenKind::Function => {
                self.pos += 1;
                String::from("function")
            }
            TokenKind::If => {
                self.pos += 1;
                String::from("if")
            }
            TokenKind::Else => {
                self.pos += 1;
                String::from("else")
            }
            TokenKind::While => {
                self.pos += 1;
                String::from("while")
            }
            TokenKind::For => {
                self.pos += 1;
                String::from("for")
            }
            TokenKind::Do => {
                self.pos += 1;
                String::from("do")
            }
            TokenKind::Switch => {
                self.pos += 1;
                String::from("switch")
            }
            TokenKind::Case => {
                self.pos += 1;
                String::from("case")
            }
            TokenKind::Break => {
                self.pos += 1;
                String::from("break")
            }
            TokenKind::Continue => {
                self.pos += 1;
                String::from("continue")
            }
            TokenKind::Throw => {
                self.pos += 1;
                String::from("throw")
            }
            TokenKind::Try => {
                self.pos += 1;
                String::from("try")
            }
            TokenKind::Catch => {
                self.pos += 1;
                String::from("catch")
            }
            TokenKind::Finally => {
                self.pos += 1;
                String::from("finally")
            }
            TokenKind::Typeof => {
                self.pos += 1;
                String::from("typeof")
            }
            TokenKind::Void => {
                self.pos += 1;
                String::from("void")
            }
            TokenKind::Instanceof => {
                self.pos += 1;
                String::from("instanceof")
            }
            TokenKind::Extends => {
                self.pos += 1;
                String::from("extends")
            }
            TokenKind::Import => {
                self.pos += 1;
                String::from("import")
            }
            TokenKind::Export => {
                self.pos += 1;
                String::from("export")
            }
            TokenKind::Async => {
                self.pos += 1;
                String::from("async")
            }
            TokenKind::Await => {
                self.pos += 1;
                String::from("await")
            }
            TokenKind::Yield => {
                self.pos += 1;
                String::from("yield")
            }
            TokenKind::Of => {
                self.pos += 1;
                String::from("of")
            }
            TokenKind::From => {
                self.pos += 1;
                String::from("from")
            }
            TokenKind::As => {
                self.pos += 1;
                String::from("as")
            }
            TokenKind::With => {
                self.pos += 1;
                String::from("with")
            }
            TokenKind::Debugger => {
                self.pos += 1;
                String::from("debugger")
            }
            TokenKind::Undefined => {
                self.pos += 1;
                String::from("undefined")
            }
            _ => {
                self.pos += 1;
                String::from("_error_")
            }
        }
    }

    // ── Statements ──

    fn parse_statement(&mut self) -> Option<Stmt> {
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

    fn parse_statement_inner(&mut self) -> Option<Stmt> {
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

    fn parse_block_stmt(&mut self) -> Stmt {
        let stmts = self.parse_braced_block_body();
        Stmt::Block(stmts)
    }

    fn parse_braced_block_body(&mut self) -> Vec<Stmt> {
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

    fn parse_function_block_body(&mut self) -> Vec<Stmt> {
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

    fn parse_function_expr_block_body(&mut self, function_pos: usize) -> Vec<Stmt> {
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

    fn parse_try_block_body(&mut self) -> Vec<Stmt> {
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
    fn debug_point(&self, stmt: &Stmt, line: u32) -> Option<Stmt> {
        let script = self.debug_script?;
        match stmt {
            Stmt::FunctionDecl { .. } | Stmt::Empty | Stmt::Import { .. }
            | Stmt::Expr(Expr::String(_)) | Stmt::Block(_) => None,
            _ => Some(Stmt::DebugPoint(script, line)),
        }
    }

    fn parse_block_body(&mut self) -> Vec<Stmt> {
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

    fn find_matching_rbrace(&self, open_pos: usize) -> Option<usize> {
        self.matching_rbrace.get(open_pos).filter(|&&close| close != 0).map(|&close| close as usize)
    }

    fn find_recoverable_function_rbrace(&self, open_pos: usize) -> Option<usize> {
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

    fn find_recoverable_parenthesized_function_rbrace(&self, open_pos: usize) -> Option<usize> {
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

    fn find_recoverable_parenthesized_call_rbrace(&self, open_pos: usize) -> Option<usize> {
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

    fn find_recoverable_try_rbrace(&self, open_pos: usize) -> Option<usize> {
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

    fn parse_block_body_bounded(&mut self, close_pos: usize) -> Vec<Stmt> {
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

    fn parse_var_decl(&mut self) -> Stmt {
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

    fn parse_binding_pattern(&mut self) -> Pattern {
        match self.peek() {
            TokenKind::LBracket => self.parse_array_pattern(),
            TokenKind::LBrace => self.parse_object_pattern(),
            _ => {
                let name = self.ident_str();
                if name == "_error_" {
                    self.syntax_error("Expected the name of a variable");
                }
                Pattern::Ident(name)
            }
        }
    }

    fn parse_array_pattern(&mut self) -> Pattern {
        self.expect(&TokenKind::LBracket);
        let mut elements = Vec::new();
        while !matches!(self.peek(), TokenKind::RBracket | TokenKind::Eof) {
            if self.eat(&TokenKind::Comma) {
                elements.push(None);
                continue;
            }
            // Rest element: `...binding` — must be last, no initializer
            if self.eat(&TokenKind::DotDotDot) {
                let inner = self.parse_binding_pattern();
                // Rest element cannot have a default initializer: [...x = val] is a SyntaxError
                if matches!(self.peek(), TokenKind::Eq) {
                    self.syntax_error("Rest element may not have a default initializer");
                }
                elements.push(Some(Pattern::Rest(Box::new(inner))));
                // Rest must be last — if there are more elements, that's a SyntaxError
                if self.eat(&TokenKind::Comma) {
                    if !matches!(self.peek(), TokenKind::RBracket) {
                        self.syntax_error("Rest element must be last element");
                    }
                }
                break;
            }
            let pat = self.parse_binding_pattern();
            let pat = if self.eat(&TokenKind::Eq) {
                let def = self.parse_assignment_expr();
                Pattern::Assign(Box::new(pat), Box::new(def))
            } else {
                pat
            };
            elements.push(Some(pat));
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBracket);
        Pattern::Array(elements)
    }

    fn parse_object_pattern(&mut self) -> Pattern {
        self.expect(&TokenKind::LBrace);
        let mut props = Vec::new();
        while !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
            // Rest element: `...binding` — must be last
            if self.eat(&TokenKind::DotDotDot) {
                let inner = self.parse_binding_pattern();
                // Use empty key as sentinel; compiler checks Pattern::Rest on value
                props.push(ObjPatProp {
                    key: String::new(),
                    computed: None,
                    value: Pattern::Rest(Box::new(inner)),
                });
                self.eat(&TokenKind::Comma);
                break;
            }
            let (key, computed) = self.pattern_prop_key();
            let value = if self.eat(&TokenKind::Colon) {
                self.parse_binding_pattern()
            } else {
                Pattern::Ident(key.clone())
            };
            let value = if self.eat(&TokenKind::Eq) {
                let def = self.parse_assignment_expr();
                Pattern::Assign(Box::new(value), Box::new(def))
            } else {
                value
            };
            props.push(ObjPatProp {
                key,
                computed,
                value,
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBrace);
        Pattern::Object(props)
    }

    /// Any word is a property name, also those that are no names of variables.
    fn property_name(&mut self) -> String {
        let word = match self.peek() {
            TokenKind::Bool(true) => "true",
            TokenKind::Bool(false) => "false",
            TokenKind::Null => "null",
            _ => return self.ident_str(),
        };
        self.pos += 1;
        word.into()
    }

    fn pattern_prop_key(&mut self) -> (String, Option<Expr>) {
        match self.peek().clone() {
            TokenKind::LBracket => {
                self.pos += 1;
                let expr = self.parse_expression();
                self.expect(&TokenKind::RBracket);
                (String::new(), Some(expr))
            }
            TokenKind::String(s) => {
                self.pos += 1;
                (s, None)
            }
            TokenKind::Number(n) => {
                self.pos += 1;
                let int_n = n as i64;
                let key = if n == int_n as f64 {
                    alloc::format!("{}", int_n)
                } else {
                    alloc::format!("{}", n)
                };
                (key.into(), None)
            }
            _ => (self.property_name(), None),
        }
    }

    fn parse_if(&mut self) -> Stmt {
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

    fn parse_with(&mut self) -> Stmt {
        self.expect(&TokenKind::With);
        self.expect(&TokenKind::LParen);
        let object = self.parse_expression();
        self.expect(&TokenKind::RParen);
        let body = Box::new(self.parse_statement().unwrap_or(Stmt::Empty));
        Stmt::With { object, body }
    }

    fn parse_while(&mut self) -> Stmt {
        self.expect(&TokenKind::While);
        self.expect(&TokenKind::LParen);
        let condition = self.parse_expression();
        self.expect(&TokenKind::RParen);
        let body = Box::new(self.parse_statement().unwrap_or(Stmt::Empty));
        Stmt::While { condition, body }
    }

    fn parse_do_while(&mut self) -> Stmt {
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

    fn parse_for(&mut self) -> Stmt {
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

    fn parse_return(&mut self) -> Stmt {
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

    fn parse_break(&mut self) -> Stmt {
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

    fn parse_continue(&mut self) -> Stmt {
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

    fn parse_switch(&mut self) -> Stmt {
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

    fn parse_throw(&mut self) -> Stmt {
        self.expect(&TokenKind::Throw);
        let argument = self.parse_expression();
        self.eat_semicolon();
        Stmt::Throw(argument)
    }

    fn parse_try(&mut self) -> Stmt {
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

    fn parse_import(&mut self) -> Stmt {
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

    fn parse_module_source(&mut self) -> String {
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

    fn export_name(&mut self, local: &str, exported: &str) {
        self.exports.push(ExportSpecifier { local: local.into(), exported: exported.into() });
    }

    /// The callee of `import(...)`, or all of `import.meta`. Both depend on
    /// the module they are written in, not on the one that is running.
    fn parse_import_expr(&mut self) -> Expr {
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

    fn parse_export(&mut self) -> Stmt {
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

    fn parse_exported_declaration(&mut self) -> Stmt {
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

    fn parse_function_decl(&mut self, is_async: bool) -> Stmt {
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

    fn parse_class_decl(&mut self) -> Stmt {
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

    fn parse_class_body(&mut self) -> Vec<ClassMember> {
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

    fn parse_prop_key(&mut self) -> PropKey {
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

    fn parse_params(&mut self) -> Vec<Param> {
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

    fn parse_expr_stmt(&mut self) -> Stmt {
        let expr = self.parse_expression();
        self.eat_semicolon();
        Stmt::Expr(expr)
    }

    // ── Expressions ──

    fn parse_expression(&mut self) -> Expr {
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

    fn parse_assignment_expr(&mut self) -> Expr {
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

    fn parse_assignment_inner(&mut self) -> Expr {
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

    fn is_arrow_function(&self) -> bool {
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
    fn is_async_arrow_function(&self) -> bool {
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

    fn parse_arrow_function(&mut self, is_async: bool) -> Expr {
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

    fn assignment_op(&self) -> Option<AssignOp> {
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

    fn parse_conditional_expr(&mut self) -> Expr {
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

    fn parse_nullish_coalesce(&mut self) -> Expr {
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

    fn parse_logical_or(&mut self) -> Expr {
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

    fn parse_logical_and(&mut self) -> Expr {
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

    fn parse_bitwise_or(&mut self) -> Expr {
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

    fn parse_bitwise_xor(&mut self) -> Expr {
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

    fn parse_bitwise_and(&mut self) -> Expr {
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

    fn parse_equality(&mut self) -> Expr {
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
    fn in_is_operator(&self) -> bool {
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

    fn parse_relational(&mut self) -> Expr {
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

    fn parse_shift(&mut self) -> Expr {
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

    fn parse_additive(&mut self) -> Expr {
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

    fn parse_multiplicative(&mut self) -> Expr {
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

    fn parse_exponentiation(&mut self) -> Expr {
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

    fn parse_unary(&mut self) -> Expr {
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

    fn parse_postfix(&mut self) -> Expr {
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

    fn parse_call_expr(&mut self) -> Expr {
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
    fn parse_template_expressions(&mut self, template: &Template) -> Vec<Expr> {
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

    fn parse_new_callee_expr(&mut self) -> Expr {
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

    fn parse_arguments(&mut self) -> Vec<Expr> {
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

    fn parse_left_hand_side_expr(&mut self) -> Expr {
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

    fn parse_primary(&mut self) -> Expr {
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

    fn parse_primary_inner(&mut self) -> Expr {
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

    fn parse_array_literal(&mut self) -> Expr {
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

    fn parse_object_literal(&mut self) -> Expr {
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

    fn parse_function_expr(&mut self, is_async: bool) -> Expr {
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

    fn parse_class_expr(&mut self) -> Expr {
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
