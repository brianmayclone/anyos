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

mod blocks;
mod classes;
mod functions;
mod modules;
mod operators;
mod patterns;
mod primary;
pub(crate) mod privates;
mod statements;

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

    // ── Expressions ──

}
