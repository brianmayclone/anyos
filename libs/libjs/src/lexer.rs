//! JavaScript lexer / tokenizer.
//!
//! Converts JavaScript source text into a sequence of tokens.

use crate::token::{Span, Token, TokenKind};
use crate::value::parse_js_float;
use alloc::string::String;
use alloc::vec::Vec;

pub struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    line: u32,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str) -> Self {
        Lexer {
            src: source.as_bytes(),
            pos: 0,
            line: 1,
        }
    }

    /// Tokenize the entire source into a Vec of tokens.
    pub fn tokenize(source: &str) -> Vec<Token> {
        let mut lexer = Lexer::new(source);
        let mut tokens = Vec::new();
        loop {
            // Before reading the next token, check if `/` should start a regex.
            // A `/` is a regex literal start when it does NOT follow a token that
            // could end an expression (identifier, number, `)`, `]`, `++`, `--`,
            // template literal, `this`, `true`, `false`, `null`).
            lexer.skip_whitespace_and_comments();
            if lexer.pos < lexer.src.len() && lexer.src[lexer.pos] == b'/' {
                if Self::starts_regex(&tokens) {
                    let tok = lexer.read_regex();
                    tokens.push(tok);
                    continue;
                }
            }
            let tok = lexer.next_token();
            let is_eof = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        tokens
    }

    /// Distinguish the lexical goals InputElementRegExp and InputElementDiv
    /// at an ambiguous slash. A control header or statement block can be
    /// followed by a new expression statement without a semicolon. Calls,
    /// parenthesized expressions and object literals instead allow division.
    fn starts_regex(tokens: &[Token]) -> bool {
        use TokenKind::*;
        let Some((last, before)) = tokens.split_last() else {
            return true;
        };
        if matches!(before.last().map(|t| &t.kind), Some(Dot | QuestionDot)) {
            return false; // a property name may also be a keyword
        }
        match &last.kind {
            RParen => Self::after_control_header(tokens),
            RBrace => {
                let prefix = Self::before_open(tokens, LBrace, RBrace);
                match prefix.last().map(|t| &t.kind) {
                    None | Some(LBrace | RBrace | Semicolon | Else | Do | Try | Finally | Catch) => true,
                    Some(RParen) => Self::after_control_header(prefix),
                    _ => false,
                }
            }
            RBracket | PlusPlus | MinusMinus | Number(_) | BigInt(_) | String(_)
            | Template(_, _) | RegExp(_, _) | Ident(_) | PrivateIdent(_) | Bool(_)
            | Null | Undefined | This | Super => false,
            _ => true,
        }
    }

    fn after_control_header(tokens: &[Token]) -> bool {
        use TokenKind::*;
        let prefix = Self::before_open(tokens, LParen, RParen);
        let Some((head, before)) = prefix.split_last() else {
            return false;
        };
        matches!(head.kind, If | While | For | With | Catch | Switch)
            && !matches!(before.last().map(|t| &t.kind), Some(Dot | QuestionDot))
    }

    /// The caller has seen a close token followed by a slash. Walk only
    /// this group, avoiding an auxiliary stack on ordinary tokenization.
    fn before_open(tokens: &[Token], open: TokenKind, close: TokenKind) -> &[Token] {
        let mut depth = 0;
        for (i, token) in tokens.iter().enumerate().rev() {
            if token.kind == close {
                depth += 1;
            } else if token.kind == open {
                depth -= 1;
                if depth == 0 {
                    return &tokens[..i];
                }
            }
        }
        &[]
    }

    fn peek(&self) -> u8 {
        if self.pos < self.src.len() {
            self.src[self.pos]
        } else {
            0
        }
    }

    fn peek2(&self) -> u8 {
        if self.pos + 1 < self.src.len() {
            self.src[self.pos + 1]
        } else {
            0
        }
    }

    fn advance(&mut self) -> u8 {
        let ch = self.peek();
        if ch == b'\n' {
            self.line += 1;
        }
        self.pos += 1;
        ch
    }

    fn skip_whitespace_and_comments(&mut self) {
        loop {
            // Whitespace
            while self.pos < self.src.len() {
                let ch = self.src[self.pos];
                if ch == b' ' || ch == b'\t' || ch == b'\r' || ch == b'\n'
                    || ch == 0x0B /* VT */ || ch == 0x0C
                /* FF */
                {
                    if ch == b'\n' {
                        self.line += 1;
                    }
                    self.pos += 1;
                } else if ch >= 0x80 {
                    let start = self.pos;
                    match self.read_utf8_char() {
                        '\u{2028}' | '\u{2029}' => self.line += 1,
                        '\u{FEFF}' => {}
                        c if c.is_whitespace() && c != '\u{85}' => {}
                        _ => {
                            self.pos = start;
                            break;
                        }
                    }
                } else {
                    break;
                }
            }

            // Single-line comment
            if self.pos + 1 < self.src.len()
                && self.src[self.pos] == b'/'
                && self.src[self.pos + 1] == b'/'
            {
                self.pos += 2;
                while self.pos < self.src.len() && self.src[self.pos] != b'\n' {
                    self.pos += 1;
                }
                continue;
            }

            // Multi-line comment
            if self.pos + 1 < self.src.len()
                && self.src[self.pos] == b'/'
                && self.src[self.pos + 1] == b'*'
            {
                self.pos += 2;
                while self.pos + 1 < self.src.len() {
                    if self.src[self.pos] == b'\n' {
                        self.line += 1;
                    }
                    if self.src[self.pos] == b'*' && self.src[self.pos + 1] == b'/' {
                        self.pos += 2;
                        break;
                    }
                    self.pos += 1;
                }
                continue;
            }

            break;
        }
    }

    pub fn next_token(&mut self) -> Token {
        self.skip_whitespace_and_comments();

        let start = self.pos as u32;
        let line = self.line;

        if self.pos >= self.src.len() {
            return Token {
                kind: TokenKind::Eof,
                span: Span {
                    start,
                    end: start,
                    line,
                },
            };
        }

        let ch = self.src[self.pos];

        // String literals
        if ch == b'"' || ch == b'\'' {
            return self.read_string(ch);
        }

        // Template literals
        if ch == b'`' {
            return self.read_template();
        }

        // Numbers
        if ch.is_ascii_digit() || (ch == b'.' && self.peek2().is_ascii_digit()) {
            return self.read_number();
        }

        // Private field identifier: #name
        if ch == b'#' && self.pos + 1 < self.src.len() && is_ident_start(self.src[self.pos + 1]) {
            return self.read_private_ident();
        }

        // Identifiers and keywords
        if is_ident_start(ch) || ch >= 0x80 || (ch == b'\\' && self.peek2() == b'u') {
            return self.read_ident();
        }

        // Punctuation and operators
        self.read_punct()
    }

    /// Quoted strings and cooked template chunks share escape semantics.
    /// The raw source for tagged templates is collected separately.
    fn read_cooked_escape(&mut self, out: &mut String) {
        self.pos += 1; // backslash
        if self.pos >= self.src.len() {
            return;
        }
        let ch = self.read_utf8_char();
        match ch {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '0' => out.push('\0'),
            'b' => out.push('\u{0008}'),
            'f' => out.push('\u{000C}'),
            'v' => out.push('\u{000B}'),
            '\n' | '\r' | '\u{2028}' | '\u{2029}' => {
                if ch == '\r' && self.src.get(self.pos) == Some(&b'\n') {
                    self.pos += 1;
                }
                self.line += 1;
            }
            'x' => out.push(self.read_hex_escape()),
            'u' => crate::units::push(out, self.read_unicode_escape()),
            other => out.push(other),
        }
    }

    fn read_string(&mut self, quote: u8) -> Token {
        let start = self.pos as u32;
        let line = self.line;
        self.pos += 1; // skip opening quote
        let mut s = String::new();

        while self.pos < self.src.len() && self.src[self.pos] != quote {
            if self.src[self.pos] == b'\\' {
                self.read_cooked_escape(&mut s);
            } else {
                if self.src[self.pos] == b'\n' {
                    self.line += 1;
                }
                // UTF-8 safe: read full character
                let ch = self.read_utf8_char();
                s.push(ch);
            }
        }

        if self.pos < self.src.len() {
            self.pos += 1; // skip closing quote
        }

        Token {
            kind: TokenKind::String(s),
            span: Span {
                start,
                end: self.pos as u32,
                line,
            },
        }
    }

    fn read_template(&mut self) -> Token {
        let start = self.pos as u32;
        let line = self.line;
        self.pos += 1; // skip `
        let mut s = String::new();

        while self.pos < self.src.len() && self.src[self.pos] != b'`' {
            if self.src[self.pos] == b'\\' {
                self.read_cooked_escape(&mut s);
            } else if self.src[self.pos] == b'$'
                && self.pos + 1 < self.src.len()
                && self.src[self.pos + 1] == b'{'
            {
                // Template expression — for now just include as literal
                // A full implementation would tokenize expressions separately
                s.push('$');
                s.push('{');
                self.pos += 2;
                let mut depth = 1u32;
                while self.pos < self.src.len() && depth > 0 {
                    match self.src[self.pos] {
                        b'{' => depth += 1,
                        b'}' => depth -= 1,
                        b'\n' => self.line += 1,
                        // Skip string literals inside expressions so their contents
                        // (especially backticks and braces) don't confuse depth tracking.
                        b'\'' | b'"' => {
                            let quote = self.src[self.pos];
                            s.push(quote as char);
                            self.pos += 1;
                            while self.pos < self.src.len() && self.src[self.pos] != quote {
                                if self.src[self.pos] == b'\\' && self.pos + 1 < self.src.len() {
                                    s.push(self.src[self.pos] as char);
                                    self.pos += 1;
                                    s.push(self.src[self.pos] as char);
                                    self.pos += 1;
                                } else {
                                    if self.src[self.pos] == b'\n' {
                                        self.line += 1;
                                    }
                                    s.push(self.src[self.pos] as char);
                                    self.pos += 1;
                                }
                            }
                            if self.pos < self.src.len() {
                                s.push(quote as char);
                                self.pos += 1;
                            }
                            continue;
                        }
                        b'/' => {
                            if self.skip_template_expr_slash(&mut s) {
                                continue;
                            }
                        }
                        // Nested template literals inside ${} — recursively skip.
                        b'`' => {
                            s.push('`');
                            self.pos += 1;
                            while self.pos < self.src.len() && self.src[self.pos] != b'`' {
                                if self.src[self.pos] == b'\\' && self.pos + 1 < self.src.len() {
                                    s.push(self.src[self.pos] as char);
                                    self.pos += 1;
                                    s.push(self.src[self.pos] as char);
                                    self.pos += 1;
                                } else if self.src[self.pos] == b'$'
                                    && self.pos + 1 < self.src.len()
                                    && self.src[self.pos + 1] == b'{'
                                {
                                    // Nested ${} inside nested template — track brace depth
                                    s.push('$');
                                    s.push('{');
                                    self.pos += 2;
                                    let mut inner_depth = 1u32;
                                    while self.pos < self.src.len() && inner_depth > 0 {
                                        match self.src[self.pos] {
                                            b'{' => inner_depth += 1,
                                            b'}' => inner_depth -= 1,
                                            b'\n' => self.line += 1,
                                            _ => {}
                                        }
                                        if inner_depth > 0 {
                                            s.push(self.src[self.pos] as char);
                                            self.pos += 1;
                                        } else {
                                            s.push('}');
                                            self.pos += 1;
                                        }
                                    }
                                } else {
                                    if self.src[self.pos] == b'\n' {
                                        self.line += 1;
                                    }
                                    s.push(self.src[self.pos] as char);
                                    self.pos += 1;
                                }
                            }
                            if self.pos < self.src.len() {
                                s.push('`');
                                self.pos += 1; // skip closing `
                            }
                            continue;
                        }
                        _ => {}
                    }
                    if depth > 0 {
                        let ch = self.read_utf8_char();
                        s.push(ch);
                    } else {
                        s.push('}');
                        self.pos += 1;
                    }
                }
            } else {
                if self.src[self.pos] == b'\n' {
                    self.line += 1;
                }
                let ch = self.read_utf8_char();
                s.push(ch);
            }
        }

        let source = core::str::from_utf8(&self.src[start as usize + 1..self.pos])
            .unwrap_or_default()
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        if self.pos < self.src.len() {
            self.pos += 1; // skip closing `
        }

        Token {
            kind: TokenKind::Template(s, source),
            span: Span {
                start,
                end: self.pos as u32,
                line,
            },
        }
    }

    fn skip_template_expr_slash(&mut self, out: &mut String) -> bool {
        if self.pos >= self.src.len() || self.src[self.pos] != b'/' {
            return false;
        }
        if self.pos + 1 < self.src.len() && self.src[self.pos + 1] == b'/' {
            out.push('/');
            out.push('/');
            self.pos += 2;
            while self.pos < self.src.len() {
                let b = self.src[self.pos];
                if b == b'\n' {
                    break;
                }
                out.push(self.read_utf8_char());
            }
            return true;
        }
        if self.pos + 1 < self.src.len() && self.src[self.pos + 1] == b'*' {
            out.push('/');
            out.push('*');
            self.pos += 2;
            while self.pos + 1 < self.src.len() {
                let b = self.src[self.pos];
                if b == b'\n' {
                    self.line += 1;
                }
                if b == b'*' && self.src[self.pos + 1] == b'/' {
                    out.push('*');
                    out.push('/');
                    self.pos += 2;
                    return true;
                }
                out.push(self.read_utf8_char());
            }
            return true;
        }
        if !Self::template_expr_allows_regex(out) {
            return false;
        }

        out.push('/');
        self.pos += 1;
        let mut in_class = false;
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            if b == b'\n' || b == b'\r' {
                break;
            }
            if b == b'\\' && self.pos + 1 < self.src.len() {
                out.push('\\');
                self.pos += 1;
                out.push(self.read_utf8_char());
                continue;
            }
            if b == b'[' {
                in_class = true;
            } else if b == b']' {
                in_class = false;
            } else if b == b'/' && !in_class {
                out.push('/');
                self.pos += 1;
                while self.pos < self.src.len() {
                    let f = self.src[self.pos];
                    if f.is_ascii_alphanumeric() || f == b'_' || f == b'$' {
                        out.push(f as char);
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                return true;
            }
            out.push(self.read_utf8_char());
        }
        true
    }

    fn template_expr_allows_regex(out: &str) -> bool {
        let mut prev = None;
        for ch in out.chars().rev() {
            if ch.is_whitespace() {
                continue;
            }
            prev = Some(ch);
            break;
        }
        match prev {
            None => true,
            Some(ch) => matches!(
                ch,
                '(' | '['
                    | '{'
                    | ','
                    | ';'
                    | ':'
                    | '='
                    | '!'
                    | '?'
                    | '&'
                    | '|'
                    | '+'
                    | '-'
                    | '*'
                    | '%'
                    | '^'
                    | '~'
                    | '<'
                    | '>'
            ),
        }
    }

    /// Read a regex literal: `/pattern/flags`.
    fn read_regex(&mut self) -> Token {
        let start = self.pos as u32;
        let line = self.line;
        self.pos += 1; // skip opening /

        let pattern_start = self.pos;
        let mut in_class = false;
        while self.pos < self.src.len() {
            let ch = self.src[self.pos];
            match ch {
                b'\\' if self.pos + 1 < self.src.len() => {
                    self.pos += 2;
                    continue;
                }
                b'[' => in_class = true,
                b']' => in_class = false,
                b'/' if !in_class => break,
                b'\n' | b'\r' => break,
                _ => {}
            }
            self.pos += 1;
        }
        // Copy the original UTF-8 bytes once. Casting each byte to char
        // changes all non-ASCII patterns before they reach the regexp VM.
        let pattern = String::from(core::str::from_utf8(&self.src[pattern_start..self.pos]).unwrap_or(""));
        if self.peek() == b'/' {
            self.pos += 1;
        }

        // Read flags (g, i, m, s, u, y, d)
        let mut flags = String::new();
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_alphabetic() {
            flags.push(self.src[self.pos] as char);
            self.pos += 1;
        }

        Token {
            kind: TokenKind::RegExp(pattern, flags),
            span: Span {
                start,
                end: self.pos as u32,
                line,
            },
        }
    }

    fn read_number(&mut self) -> Token {
        let start = self.pos as u32;
        let line = self.line;
        let mut s = String::new();

        // Hex, octal, binary prefix
        if self.peek() == b'0' {
            let next = self.peek2();
            if next == b'x' || next == b'X' {
                s.push('0');
                s.push('x');
                self.pos += 2;
                while self.pos < self.src.len()
                    && (self.src[self.pos].is_ascii_hexdigit() || self.src[self.pos] == b'_')
                {
                    if self.src[self.pos] != b'_' {
                        s.push(self.src[self.pos] as char);
                    }
                    self.pos += 1;
                }
                let val = parse_js_float(&s);
                return Token {
                    kind: TokenKind::Number(val),
                    span: Span {
                        start,
                        end: self.pos as u32,
                        line,
                    },
                };
            }
            if next == b'o' || next == b'O' {
                self.pos += 2;
                let mut val: f64 = 0.0;
                while self.pos < self.src.len()
                    && (self.src[self.pos] >= b'0' && self.src[self.pos] <= b'7'
                        || self.src[self.pos] == b'_')
                {
                    if self.src[self.pos] != b'_' {
                        val = val * 8.0 + (self.src[self.pos] - b'0') as f64;
                    }
                    self.pos += 1;
                }
                return Token {
                    kind: TokenKind::Number(val),
                    span: Span {
                        start,
                        end: self.pos as u32,
                        line,
                    },
                };
            }
            if next == b'b' || next == b'B' {
                self.pos += 2;
                let mut val: f64 = 0.0;
                while self.pos < self.src.len()
                    && (self.src[self.pos] == b'0'
                        || self.src[self.pos] == b'1'
                        || self.src[self.pos] == b'_')
                {
                    if self.src[self.pos] != b'_' {
                        val = val * 2.0 + (self.src[self.pos] - b'0') as f64;
                    }
                    self.pos += 1;
                }
                return Token {
                    kind: TokenKind::Number(val),
                    span: Span {
                        start,
                        end: self.pos as u32,
                        line,
                    },
                };
            }
        }

        // Decimal number
        while self.pos < self.src.len()
            && (self.src[self.pos].is_ascii_digit() || self.src[self.pos] == b'_')
        {
            if self.src[self.pos] != b'_' {
                s.push(self.src[self.pos] as char);
            }
            self.pos += 1;
        }

        // Fractional part
        if self.pos < self.src.len() && self.src[self.pos] == b'.' {
            s.push('.');
            self.pos += 1;
            while self.pos < self.src.len()
                && (self.src[self.pos].is_ascii_digit() || self.src[self.pos] == b'_')
            {
                if self.src[self.pos] != b'_' {
                    s.push(self.src[self.pos] as char);
                }
                self.pos += 1;
            }
        }

        // Exponent
        if self.pos < self.src.len() && (self.src[self.pos] == b'e' || self.src[self.pos] == b'E') {
            s.push('e');
            self.pos += 1;
            if self.pos < self.src.len()
                && (self.src[self.pos] == b'+' || self.src[self.pos] == b'-')
            {
                s.push(self.src[self.pos] as char);
                self.pos += 1;
            }
            while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
                s.push(self.src[self.pos] as char);
                self.pos += 1;
            }
        }

        // Check for BigInt suffix 'n' (ES2020).
        if self.pos < self.src.len() && self.src[self.pos] == b'n' {
            self.pos += 1;
            return Token {
                kind: TokenKind::BigInt(s),
                span: Span {
                    start,
                    end: self.pos as u32,
                    line,
                },
            };
        }

        let val = parse_js_float(&s);
        Token {
            kind: TokenKind::Number(val),
            span: Span {
                start,
                end: self.pos as u32,
                line,
            },
        }
    }

    fn read_ident(&mut self) -> Token {
        let start = self.pos as u32;
        let line = self.line;
        let mut name = String::new();

        while self.pos < self.src.len() {
            let ch = self.src[self.pos];
            if is_ident_continue(ch) {
                name.push(ch as char);
                self.pos += 1;
            } else if ch == b'\\' && self.pos + 1 < self.src.len() && self.src[self.pos + 1] == b'u'
            {
                self.pos += 2;
                name.push(self.read_unicode_escape());
            } else if ch >= 0x80 {
                let start = self.pos;
                let c = self.read_utf8_char();
                // Unicode spaces and line separators end the name.
                if !name.is_empty() && (c.is_whitespace() || c == '\u{FEFF}') {
                    self.pos = start;
                    break;
                }
                name.push(c);
            } else {
                break;
            }
        }

        let kind = match name.as_str() {
            "var" => TokenKind::Var,
            "let" => TokenKind::Let,
            "const" => TokenKind::Const,
            "function" => TokenKind::Function,
            "return" => TokenKind::Return,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "for" => TokenKind::For,
            "do" => TokenKind::Do,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "switch" => TokenKind::Switch,
            "case" => TokenKind::Case,
            "default" => TokenKind::Default,
            "new" => TokenKind::New,
            "delete" => TokenKind::Delete,
            "typeof" => TokenKind::Typeof,
            "void" => TokenKind::Void,
            "in" => TokenKind::In,
            "instanceof" => TokenKind::Instanceof,
            "this" => TokenKind::This,
            "true" => TokenKind::Bool(true),
            "false" => TokenKind::Bool(false),
            "null" => TokenKind::Null,
            "undefined" => TokenKind::Undefined,
            "class" => TokenKind::Class,
            "extends" => TokenKind::Extends,
            "super" => TokenKind::Super,
            "import" => TokenKind::Import,
            "export" => TokenKind::Export,
            "from" => TokenKind::From,
            "as" => TokenKind::As,
            "try" => TokenKind::Try,
            "catch" => TokenKind::Catch,
            "finally" => TokenKind::Finally,
            "throw" => TokenKind::Throw,
            "yield" => TokenKind::Yield,
            "async" => TokenKind::Async,
            "await" => TokenKind::Await,
            "of" => TokenKind::Of,
            "with" => TokenKind::With,
            "debugger" => TokenKind::Debugger,
            _ => TokenKind::Ident(name),
        };

        Token {
            kind,
            span: Span {
                start,
                end: self.pos as u32,
                line,
            },
        }
    }

    fn read_punct(&mut self) -> Token {
        let start = self.pos as u32;
        let line = self.line;
        let ch = self.advance();

        let kind = match ch {
            b'(' => TokenKind::LParen,
            b')' => TokenKind::RParen,
            b'{' => TokenKind::LBrace,
            b'}' => TokenKind::RBrace,
            b'[' => TokenKind::LBracket,
            b']' => TokenKind::RBracket,
            b';' => TokenKind::Semicolon,
            b',' => TokenKind::Comma,
            b':' => TokenKind::Colon,
            b'~' => TokenKind::Tilde,
            b'.' => {
                if self.peek() == b'.' && self.peek2() == b'.' {
                    self.pos += 2;
                    TokenKind::DotDotDot
                } else {
                    TokenKind::Dot
                }
            }
            b'?' => {
                if self.peek() == b'.' && !self.peek2().is_ascii_digit() {
                    // `?.` is optional chaining only when NOT followed by a digit.
                    // `?.5` must be tokenized as `?` + `.5` (ternary + number).
                    self.pos += 1;
                    TokenKind::QuestionDot
                } else if self.peek() == b'?' {
                    self.pos += 1;
                    if self.peek() == b'=' {
                        self.pos += 1;
                        TokenKind::QuestionQuestionEq
                    } else {
                        TokenKind::QuestionQuestion
                    }
                } else {
                    TokenKind::Question
                }
            }
            b'+' => {
                if self.peek() == b'+' {
                    self.pos += 1;
                    TokenKind::PlusPlus
                } else if self.peek() == b'=' {
                    self.pos += 1;
                    TokenKind::PlusEq
                } else {
                    TokenKind::Plus
                }
            }
            b'-' => {
                if self.peek() == b'-' {
                    self.pos += 1;
                    TokenKind::MinusMinus
                } else if self.peek() == b'=' {
                    self.pos += 1;
                    TokenKind::MinusEq
                } else {
                    TokenKind::Minus
                }
            }
            b'*' => {
                if self.peek() == b'*' {
                    self.pos += 1;
                    if self.peek() == b'=' {
                        self.pos += 1;
                        TokenKind::StarStarEq
                    } else {
                        TokenKind::StarStar
                    }
                } else if self.peek() == b'=' {
                    self.pos += 1;
                    TokenKind::StarEq
                } else {
                    TokenKind::Star
                }
            }
            b'/' => {
                if self.peek() == b'=' {
                    self.pos += 1;
                    TokenKind::SlashEq
                } else {
                    TokenKind::Slash
                }
            }
            b'%' => {
                if self.peek() == b'=' {
                    self.pos += 1;
                    TokenKind::PercentEq
                } else {
                    TokenKind::Percent
                }
            }
            b'=' => {
                if self.peek() == b'=' {
                    self.pos += 1;
                    if self.peek() == b'=' {
                        self.pos += 1;
                        TokenKind::EqEqEq
                    } else {
                        TokenKind::EqEq
                    }
                } else if self.peek() == b'>' {
                    self.pos += 1;
                    TokenKind::Arrow
                } else {
                    TokenKind::Eq
                }
            }
            b'!' => {
                if self.peek() == b'=' {
                    self.pos += 1;
                    if self.peek() == b'=' {
                        self.pos += 1;
                        TokenKind::BangEqEq
                    } else {
                        TokenKind::BangEq
                    }
                } else {
                    TokenKind::Bang
                }
            }
            b'<' => {
                if self.peek() == b'<' {
                    self.pos += 1;
                    if self.peek() == b'=' {
                        self.pos += 1;
                        TokenKind::LtLtEq
                    } else {
                        TokenKind::LtLt
                    }
                } else if self.peek() == b'=' {
                    self.pos += 1;
                    TokenKind::LtEq
                } else {
                    TokenKind::Lt
                }
            }
            b'>' => {
                if self.peek() == b'>' {
                    self.pos += 1;
                    if self.peek() == b'>' {
                        self.pos += 1;
                        if self.peek() == b'=' {
                            self.pos += 1;
                            TokenKind::GtGtGtEq
                        } else {
                            TokenKind::GtGtGt
                        }
                    } else if self.peek() == b'=' {
                        self.pos += 1;
                        TokenKind::GtGtEq
                    } else {
                        TokenKind::GtGt
                    }
                } else if self.peek() == b'=' {
                    self.pos += 1;
                    TokenKind::GtEq
                } else {
                    TokenKind::Gt
                }
            }
            b'&' => {
                if self.peek() == b'&' {
                    self.pos += 1;
                    if self.peek() == b'=' {
                        self.pos += 1;
                        TokenKind::AmpAmpEq
                    } else {
                        TokenKind::AmpAmp
                    }
                } else if self.peek() == b'=' {
                    self.pos += 1;
                    TokenKind::AmpEq
                } else {
                    TokenKind::Amp
                }
            }
            b'|' => {
                if self.peek() == b'|' {
                    self.pos += 1;
                    if self.peek() == b'=' {
                        self.pos += 1;
                        TokenKind::PipePipeEq
                    } else {
                        TokenKind::PipePipe
                    }
                } else if self.peek() == b'=' {
                    self.pos += 1;
                    TokenKind::PipeEq
                } else {
                    TokenKind::Pipe
                }
            }
            b'^' => {
                if self.peek() == b'=' {
                    self.pos += 1;
                    TokenKind::CaretEq
                } else {
                    TokenKind::Caret
                }
            }
            _ => {
                // Unknown character — emit as EOF to avoid infinite loop
                TokenKind::Eof
            }
        };

        Token {
            kind,
            span: Span {
                start,
                end: self.pos as u32,
                line,
            },
        }
    }

    fn read_unicode_escape(&mut self) -> char {
        if self.pos < self.src.len() && self.src[self.pos] == b'{' {
            // \u{XXXX}
            self.pos += 1;
            let mut val: u32 = 0;
            while self.pos < self.src.len() && self.src[self.pos] != b'}' {
                val = val * 16 + hex_digit(self.src[self.pos]) as u32;
                self.pos += 1;
            }
            if self.pos < self.src.len() {
                self.pos += 1; // skip }
            }
            crate::units::point_char(val).unwrap_or('\u{FFFD}')
        } else {
            // \uXXXX (exactly 4 hex digits)
            let mut val: u32 = 0;
            for _ in 0..4 {
                if self.pos < self.src.len() {
                    val = val * 16 + hex_digit(self.src[self.pos]) as u32;
                    self.pos += 1;
                }
            }
            crate::units::point_char(val).unwrap_or('\u{FFFD}')
        }
    }

    fn read_hex_escape(&mut self) -> char {
        let mut val: u32 = 0;
        for _ in 0..2 {
            if self.pos < self.src.len() {
                val = val * 16 + hex_digit(self.src[self.pos]) as u32;
                self.pos += 1;
            }
        }
        char::from_u32(val).unwrap_or('\u{FFFD}')
    }

    fn read_utf8_char(&mut self) -> char {
        let b0 = self.src[self.pos];
        if b0 < 0x80 {
            self.pos += 1;
            return b0 as char;
        }
        let len = if b0 < 0xE0 {
            2
        } else if b0 < 0xF0 {
            3
        } else {
            4
        };
        let end = (self.pos + len).min(self.src.len());
        let s = core::str::from_utf8(&self.src[self.pos..end]).unwrap_or("\u{FFFD}");
        let ch = s.chars().next().unwrap_or('\u{FFFD}');
        self.pos = end;
        ch
    }

    fn read_private_ident(&mut self) -> Token {
        let start = self.pos as u32;
        let line = self.line;
        self.pos += 1; // skip #
        let mut name = String::from("#");
        while self.pos < self.src.len() && is_ident_continue(self.src[self.pos]) {
            name.push(self.src[self.pos] as char);
            self.pos += 1;
        }
        Token {
            kind: TokenKind::PrivateIdent(name),
            span: Span {
                start,
                end: self.pos as u32,
                line,
            },
        }
    }
}

fn is_ident_start(ch: u8) -> bool {
    ch.is_ascii_alphabetic() || ch == b'_' || ch == b'$'
}

fn is_ident_continue(ch: u8) -> bool {
    ch.is_ascii_alphanumeric() || ch == b'_' || ch == b'$'
}

fn hex_digit(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

#[cfg(test)]
mod regex_context_tests {
    use super::*;
    use crate::JsEngine;

    #[test]
    fn statement_regex_after_control_header_and_block() {
        let mut engine = JsEngine::new();
        let value = engine.eval(
            r#"let n = 0;
            if (false && Boolean((n+1))) { const data = {a:{b:1}}; }/hello/i.test("HELLO") && n++;
            if (n)/world/.test("world") && n++;
            for (let k=0;k<1;k++)/ab/.test("ab") && n++;
            if (!n) {} else { n++; }/end/.test("end") && n++;
            n"#,
        );
        assert_eq!(value.to_number(), 5.);
    }

    #[test]
    fn expression_terminators_preserve_division() {
        for expr in ["{}", "a(1)", "(n)", "obj.if(x)", "true", "this", "function(){}"] {
            let tokens = Lexer::tokenize(&alloc::format!("let answer = {expr} / x / y;"));
            assert_eq!(tokens.iter().filter(|t| t.kind == TokenKind::Slash).count(), 2, "{expr}");
        }
    }

    #[test]
    fn regex_source_preserves_utf8() {
        let tokens = Lexer::tokenize(r"/ä[ö\/]+/gu");
        assert_eq!(tokens[0].kind, TokenKind::RegExp("ä[ö\\/]+".into(), "gu".into()));
    }
}
