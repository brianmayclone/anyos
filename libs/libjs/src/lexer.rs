//! JavaScript lexer / tokenizer.
//!
//! Converts JavaScript source text into a sequence of tokens.

use crate::token::{Span, Template, Token, TokenKind};
use crate::value::parse_js_float;
use alloc::rc::Rc;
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

    /// Tokenize a part of the source. Positions refer to the whole.
    pub(crate) fn tokenize_part(source: &str, start: u32, end: u32, line: u32) -> Vec<Token> {
        let mut lexer = Lexer::new(&source[..end as usize]);
        lexer.pos = start as usize;
        lexer.line = line;
        lexer.scan(false)
    }

    /// Tokenize the entire source into a Vec of tokens.
    pub fn tokenize(source: &str) -> Vec<Token> {
        Lexer::new(source).scan(false)
    }

    /// Read tokens up to the end. An expression inside a template ends at
    /// its closing brace, which is skipped and reported as `Eof`.
    fn scan(&mut self, in_template: bool) -> Vec<Token> {
        // Dense scripts come close to one token for every two bytes. Growing
        // the list would copy it again and again.
        let mut tokens = Vec::with_capacity(if in_template { 8 } else { (self.src.len() - self.pos) / 2 + 8 });
        let mut depth = 0usize;
        loop {
            // Before reading the next token, check if `/` should start a regex.
            // A `/` is a regex literal start when it does NOT follow a token that
            // could end an expression (identifier, number, `)`, `]`, `++`, `--`,
            // template literal, `this`, `true`, `false`, `null`).
            self.skip_whitespace_and_comments();
            if self.peek() == b'/' && Self::starts_regex(&tokens) {
                let token = self.read_regex();
                tokens.push(token);
                continue;
            }
            let mut token = self.next_token();
            match token.kind {
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace if in_template && depth == 0 => token.kind = TokenKind::Eof,
                TokenKind::RBrace => depth = depth.saturating_sub(1),
                _ => {}
            }
            let done = token.kind == TokenKind::Eof;
            tokens.push(token);
            if done {
                return tokens;
            }
        }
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
                    Some(RParen) if Self::after_control_header(prefix) => true,
                    _ => Self::ends_declaration(prefix),
                }
            }
            RBracket | PlusPlus | MinusMinus | Number(_) | BigInt(_) | String(_)
            | Template(_) | RegExp(_) | Ident(_) | PrivateIdent(_) | Bool(_)
            | Null | Undefined | This | Super => false,
            // These words are names everywhere except in their own statement,
            // where no slash follows them.
            From | As | Async | Let => false,
            // The word of a loop stands behind a name, a name behind an operator.
            Of => !Self::starts_regex(before),
            _ => true,
        }
    }

    /// Whether the braces after these tokens belong to a declared function or
    /// class, or to a labelled block. The same text inside an expression is a
    /// value, which can be divided.
    fn ends_declaration(prefix: &[Token]) -> bool {
        use TokenKind::*;
        let (last, before) = match prefix.split_last() {
            Some((last, before)) => (&last.kind, before),
            None => return true,
        };
        let start = match last {
            Colon => match before.split_last() {
                Some((label, rest)) => match label.kind {
                    Default => return true,
                    // After an opening brace this may be a property.
                    Ident(_) => return matches!(rest.last().map(|t| &t.kind), None | Some(Semicolon | RBrace)),
                    _ => return false,
                },
                None => return false,
            },
            _ => match Self::declared_at(prefix) {
                Some(start) => start,
                None => return false,
            },
        };
        let Some(before) = prefix[..start].last() else { return true };
        match &before.kind {
            Semicolon | LBrace | RBrace | Else | Do | Default | Export => true,
            // No semicolon at the end of the line above.
            RParen | RBracket | Number(_) | String(_) | Template(_) | RegExp(_) | Ident(_) | Bool(_) | Null | This => {
                before.span.line < prefix[start].span.line
            }
            _ => false,
        }
    }

    /// Where the function or class begins whose head these tokens end with.
    fn declared_at(prefix: &[Token]) -> Option<usize> {
        use TokenKind::*;
        if matches!(prefix.last()?.kind, RParen) {
            let mut head = Self::before_open(prefix, LParen, RParen);
            if let [rest @ .., Token { kind: Ident(_), .. }] = head {
                head = rest;
            }
            if let [rest @ .., Token { kind: Star, .. }] = head {
                head = rest;
            }
            if let [rest @ .., Token { kind: Function, .. }] = head {
                return Some(rest.len() - usize::from(matches!(rest.last(), Some(Token { kind: Async, .. }))));
            }
        }
        // The name and what a class extends: names, members, calls.
        let mut head = prefix;
        loop {
            head = match head {
                [rest @ .., Token { kind: Class, .. }] => return Some(rest.len()),
                [.., Token { kind: RParen, .. }] => Self::before_open(head, LParen, RParen),
                [rest @ .., Token { kind: Ident(_) | Dot | Extends, .. }] => rest,
                _ => return None,
            };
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

    /// Only white space and whole comments stand before this on the line.
    fn starts_line(&self) -> bool {
        let mut before = &self.src[..self.pos];
        loop {
            while let Some((b' ' | b'\t' | b'\r' | 0x0B | 0x0C, rest)) = before.split_last() {
                before = rest;
            }
            if before.last().is_none_or(|&last| last == b'\n') {
                return true;
            }
            if !before.ends_with(b"*/") {
                return false;
            }
            let Some(open) = before.windows(2).rposition(|pair| pair == b"/*") else { return false };
            if before[open..].contains(&b'\n') {
                return true;
            }
            before = &before[..open];
        }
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

            // Pages also use the marks of HTML for comments of one line
            // (ECMAScript, B.1.1); `-->` only at the start of a line.
            let rest = &self.src[self.pos..];
            if rest.starts_with(b"<!--") || rest.starts_with(b"-->") && self.starts_line() {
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
            kind: TokenKind::String(s.into()),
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
        let mut template = Template::default();
        let mut text = String::new();
        let mut from = self.pos;

        while self.pos < self.src.len() && self.src[self.pos] != b'`' {
            if self.src[self.pos] == b'\\' {
                self.read_cooked_escape(&mut text);
            } else if self.src[self.pos..].starts_with(b"${") {
                template.texts.push((core::mem::take(&mut text).into(), self.raw_text(from).into()));
                self.pos += 2;
                template.expressions.push(self.scan(true));
                from = self.pos;
            } else {
                match self.read_utf8_char() {
                    // Line ends are the same on every platform.
                    '\r' => {
                        if self.peek() == b'\n' {
                            self.pos += 1;
                        }
                        self.line += 1;
                        text.push('\n');
                    }
                    ch => {
                        self.line += (ch == '\n') as u32;
                        text.push(ch);
                    }
                }
            }
        }
        template.texts.push((text.into(), self.raw_text(from).into()));
        if self.pos < self.src.len() {
            self.pos += 1; // skip closing `
        }

        Token {
            kind: TokenKind::Template(Rc::new(template)),
            span: Span {
                start,
                end: self.pos as u32,
                line,
            },
        }
    }

    fn raw_text(&self, from: usize) -> String {
        core::str::from_utf8(&self.src[from..self.pos])
            .unwrap_or_default()
            .replace("\r\n", "\n")
            .replace('\r', "\n")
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
            kind: TokenKind::RegExp(alloc::boxed::Box::new((pattern.into(), flags.into()))),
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
                let kind = if self.peek() == b'n' {
                    self.pos += 1;
                    TokenKind::BigInt(s.into())
                } else {
                    TokenKind::Number(parse_js_float(&s))
                };
                return Token {
                    kind,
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
                let mut digits = String::from("0o");
                while self.pos < self.src.len()
                    && (self.src[self.pos] >= b'0' && self.src[self.pos] <= b'7'
                        || self.src[self.pos] == b'_')
                {
                    if self.src[self.pos] != b'_' {
                        digits.push(self.src[self.pos] as char);
                        val = val * 8.0 + (self.src[self.pos] - b'0') as f64;
                    }
                    self.pos += 1;
                }
                let kind = if self.peek() == b'n' {
                    self.pos += 1;
                    TokenKind::BigInt(digits.into())
                } else {
                    TokenKind::Number(val)
                };
                return Token {
                    kind,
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
                let mut digits = String::from("0b");
                while self.pos < self.src.len()
                    && (self.src[self.pos] == b'0'
                        || self.src[self.pos] == b'1'
                        || self.src[self.pos] == b'_')
                {
                    if self.src[self.pos] != b'_' {
                        digits.push(self.src[self.pos] as char);
                        val = val * 2.0 + (self.src[self.pos] - b'0') as f64;
                    }
                    self.pos += 1;
                }
                let kind = if self.peek() == b'n' {
                    self.pos += 1;
                    TokenKind::BigInt(digits.into())
                } else {
                    TokenKind::Number(val)
                };
                return Token {
                    kind,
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
                kind: TokenKind::BigInt(s.into()),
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
        // Nearly every name is plain ASCII and can be taken as it stands.
        let rest = &self.src[self.pos..];
        let plain = rest.iter().position(|&ch| !is_ident_continue(ch)).unwrap_or(rest.len());
        if !matches!(rest.get(plain), Some(b'\\' | 0x80..)) {
            self.pos += plain;
            let name = core::str::from_utf8(&rest[..plain]).unwrap_or_default();
            return Token { kind: Self::word(name), span: Span { start, end: self.pos as u32, line } };
        }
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

        let kind = Self::word(&name);

        Token {
            kind,
            span: Span {
                start,
                end: self.pos as u32,
                line,
            },
        }
    }

    fn word(name: &str) -> TokenKind {
        match name {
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
            _ => TokenKind::Ident(name.into()),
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
            kind: TokenKind::PrivateIdent(name.into()),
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
    fn a_declaration_is_followed_by_an_expression() {
        for text in [
            "function a(){return 1}", "async function a(){}", "function*g(){yield/a/}", "class A{m(){}}", "class A extends b.c(1){}",
            "l:{}", "let n=1\nfunction a(){}", "if(1){function a(){}}", "{let q}", "export default function(){}",
        ] {
            let tokens = Lexer::tokenize(&alloc::format!("{text}/x/.test(1)"));
            assert!(!tokens.iter().any(|t| t.kind == TokenKind::Slash), "{text}");
        }
        for text in ["x=function a(){}", "x=class A{}", "(async function(){})", "y=[function(){}", "x={a:{}", "x=a?b:{}", "return function(){}"] {
            let tokens = Lexer::tokenize(&alloc::format!("{text}/x/y"));
            assert_eq!(tokens.iter().filter(|t| t.kind == TokenKind::Slash).count(), 2, "{text}");
        }
    }

    #[test]
    fn a_list_of_a_loop_starts_with_an_expression() {
        for head in ["const a of", "of of", "const [a] of", "let {a} of", "a.b of"] {
            let tokens = Lexer::tokenize(&alloc::format!("for({head}/x/g.exec(s));"));
            assert!(!tokens.iter().any(|t| t.kind == TokenKind::Slash), "{head}");
        }
    }

    #[test]
    fn expression_terminators_preserve_division() {
        for expr in ["from", "of", "as", "async", "let", "1+of", "{}", "a(1)", "(n)", "obj.if(x)", "true", "this", "function(){}"] {
            let tokens = Lexer::tokenize(&alloc::format!("let answer = {expr} / x / y;"));
            assert_eq!(tokens.iter().filter(|t| t.kind == TokenKind::Slash).count(), 2, "{expr}");
        }
    }

    #[test]
    fn regex_source_preserves_utf8() {
        let tokens = Lexer::tokenize(r"/ä[ö\/]+/gu");
        assert_eq!(tokens[0].kind, TokenKind::RegExp(alloc::boxed::Box::new(("ä[ö\\/]+".into(), "gu".into()))));
    }
}
