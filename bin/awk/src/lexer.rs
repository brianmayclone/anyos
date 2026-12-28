//! Splits the source of a program into tokens.

use anyos_std::{String, Vec};

use crate::value::parse_float;

#[derive(Clone, PartialEq)]
pub(crate) enum Token {
    Str(String),
    Num(f64),
    Regex(String),
    Field(u32), // $0, $1, $NF...
    Var(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Match,
    NotMatch, // ~ !~
    And,
    Or,
    Not,
    Assign,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,
    Incr,
    Decr,   // ++ --
    Concat, // implicit concatenation
    LParen,
    RParen,
    LBrace,
    RBrace,
    Semi,
    Comma,
    Pipe,
    If,
    Else,
    While,
    For,
    Do,
    Print,
    Printf,
    Getline,
    Begin,
    End,
    Next,
    Exit,
    In, // "in" keyword for arrays
    Delete,
    LBracket,
    RBracket,
    Length,
    Substr,
    Index,
    Split,
    Sub,
    Gsub,
    Sprintf,
    Tolower,
    Toupper,
    Sin,
    Cos,
    Sqrt,
    Log,
    Exp,
    Int,
    Rand,
    Srand,
    Eof,
}

pub(crate) struct Lexer {
    src: Vec<char>,
    pos: usize,
}

impl Lexer {
    pub(crate) fn new(src: &str) -> Self {
        Lexer {
            src: src.chars().collect(),
            pos: 0,
        }
    }

    fn peek_char(&self) -> Option<char> {
        self.src.get(self.pos).copied()
    }

    fn next_char(&mut self) -> Option<char> {
        let c = self.src.get(self.pos).copied();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }

    fn skip_ws_and_comments(&mut self) {
        while let Some(c) = self.peek_char() {
            if c == ' ' || c == '\t' || c == '\r' {
                self.next_char();
            } else if c == '#' {
                while let Some(c2) = self.next_char() {
                    if c2 == '\n' {
                        break;
                    }
                }
            } else {
                break;
            }
        }
    }

    pub(crate) fn tokenize(&mut self) -> Vec<Token> {
        let mut tokens = Vec::new();
        loop {
            self.skip_ws_and_comments();
            let ch = match self.peek_char() {
                Some(c) => c,
                None => {
                    tokens.push(Token::Eof);
                    break;
                }
            };

            match ch {
                '\n' | ';' => {
                    self.next_char();
                    tokens.push(Token::Semi);
                }
                '{' => {
                    self.next_char();
                    tokens.push(Token::LBrace);
                }
                '}' => {
                    self.next_char();
                    tokens.push(Token::RBrace);
                }
                '(' => {
                    self.next_char();
                    tokens.push(Token::LParen);
                }
                ')' => {
                    self.next_char();
                    tokens.push(Token::RParen);
                }
                '[' => {
                    self.next_char();
                    tokens.push(Token::LBracket);
                }
                ']' => {
                    self.next_char();
                    tokens.push(Token::RBracket);
                }
                ',' => {
                    self.next_char();
                    tokens.push(Token::Comma);
                }
                '|' => {
                    self.next_char();
                    if self.peek_char() == Some('|') {
                        self.next_char();
                        tokens.push(Token::Or);
                    } else {
                        tokens.push(Token::Pipe);
                    }
                }
                '+' => {
                    self.next_char();
                    if self.peek_char() == Some('+') {
                        self.next_char();
                        tokens.push(Token::Incr);
                    } else if self.peek_char() == Some('=') {
                        self.next_char();
                        tokens.push(Token::PlusAssign);
                    } else {
                        tokens.push(Token::Plus);
                    }
                }
                '-' => {
                    self.next_char();
                    if self.peek_char() == Some('-') {
                        self.next_char();
                        tokens.push(Token::Decr);
                    } else if self.peek_char() == Some('=') {
                        self.next_char();
                        tokens.push(Token::MinusAssign);
                    } else {
                        tokens.push(Token::Minus);
                    }
                }
                '*' => {
                    self.next_char();
                    if self.peek_char() == Some('=') {
                        self.next_char();
                        tokens.push(Token::StarAssign);
                    } else {
                        tokens.push(Token::Star);
                    }
                }
                '%' => {
                    self.next_char();
                    tokens.push(Token::Percent);
                }
                '~' => {
                    self.next_char();
                    tokens.push(Token::Match);
                }
                '!' => {
                    self.next_char();
                    if self.peek_char() == Some('=') {
                        self.next_char();
                        tokens.push(Token::Ne);
                    } else if self.peek_char() == Some('~') {
                        self.next_char();
                        tokens.push(Token::NotMatch);
                    } else {
                        tokens.push(Token::Not);
                    }
                }
                '=' => {
                    self.next_char();
                    if self.peek_char() == Some('=') {
                        self.next_char();
                        tokens.push(Token::Eq);
                    } else {
                        tokens.push(Token::Assign);
                    }
                }
                '<' => {
                    self.next_char();
                    if self.peek_char() == Some('=') {
                        self.next_char();
                        tokens.push(Token::Le);
                    } else {
                        tokens.push(Token::Lt);
                    }
                }
                '>' => {
                    self.next_char();
                    if self.peek_char() == Some('=') {
                        self.next_char();
                        tokens.push(Token::Ge);
                    } else {
                        tokens.push(Token::Gt);
                    }
                }
                '&' => {
                    self.next_char();
                    if self.peek_char() == Some('&') {
                        self.next_char();
                        tokens.push(Token::And);
                    }
                }
                '/' => {
                    // Determine if / starts a regex or is division
                    // Regex if preceded by nothing, operator, or keyword
                    let is_regex = if let Some(prev) = tokens.last() {
                        matches!(
                            prev,
                            Token::Semi
                                | Token::LBrace
                                | Token::LParen
                                | Token::Comma
                                | Token::Not
                                | Token::And
                                | Token::Or
                                | Token::Match
                                | Token::NotMatch
                                | Token::Eq
                                | Token::Ne
                                | Token::Lt
                                | Token::Gt
                                | Token::Le
                                | Token::Ge
                                | Token::Plus
                                | Token::Minus
                                | Token::Star
                                | Token::Slash
                                | Token::Percent
                                | Token::Assign
                                | Token::Begin
                                | Token::End
                                | Token::Print
                                | Token::Printf
                                | Token::If
                                | Token::While
                                | Token::For
                                | Token::Do
                        )
                    } else {
                        true
                    };
                    if is_regex {
                        self.next_char(); // consume /
                        let mut pat = String::new();
                        while let Some(c) = self.next_char() {
                            if c == '/' {
                                break;
                            }
                            if c == '\\' {
                                if let Some(esc) = self.next_char() {
                                    pat.push('\\');
                                    pat.push(esc);
                                }
                            } else {
                                pat.push(c);
                            }
                        }
                        tokens.push(Token::Regex(pat));
                    } else {
                        self.next_char();
                        if self.peek_char() == Some('=') {
                            self.next_char();
                            tokens.push(Token::SlashAssign);
                        } else {
                            tokens.push(Token::Slash);
                        }
                    }
                }
                '$' => {
                    self.next_char();
                    let mut num = 0u32;
                    while let Some(d) = self.peek_char() {
                        if d >= '0' && d <= '9' {
                            num = num * 10 + (d as u32 - '0' as u32);
                            self.next_char();
                        } else {
                            break;
                        }
                    }
                    tokens.push(Token::Field(num));
                }
                '"' => {
                    self.next_char(); // consume "
                    let mut s = String::new();
                    while let Some(c) = self.next_char() {
                        if c == '"' {
                            break;
                        }
                        if c == '\\' {
                            match self.next_char() {
                                Some('n') => s.push('\n'),
                                Some('t') => s.push('\t'),
                                Some('\\') => s.push('\\'),
                                Some('"') => s.push('"'),
                                Some(o) => {
                                    s.push('\\');
                                    s.push(o);
                                }
                                None => break,
                            }
                        } else {
                            s.push(c);
                        }
                    }
                    tokens.push(Token::Str(s));
                }
                _ if ch >= '0' && ch <= '9' || ch == '.' => {
                    let mut num_str = String::new();
                    let mut has_dot = false;
                    while let Some(&c) = self.src.get(self.pos) {
                        if c >= '0' && c <= '9' {
                            num_str.push(c);
                            self.pos += 1;
                        } else if c == '.' && !has_dot {
                            has_dot = true;
                            num_str.push(c);
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    tokens.push(Token::Num(parse_float(&num_str)));
                }
                _ if ch.is_alphabetic() || ch == '_' => {
                    let mut ident = String::new();
                    while let Some(&c) = self.src.get(self.pos) {
                        if c.is_alphanumeric() || c == '_' {
                            ident.push(c);
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    let tok = match ident.as_str() {
                        "BEGIN" => Token::Begin,
                        "END" => Token::End,
                        "if" => Token::If,
                        "else" => Token::Else,
                        "while" => Token::While,
                        "for" => Token::For,
                        "do" => Token::Do,
                        "print" => Token::Print,
                        "printf" => Token::Printf,
                        "getline" => Token::Getline,
                        "next" => Token::Next,
                        "exit" => Token::Exit,
                        "in" => Token::In,
                        "delete" => Token::Delete,
                        "length" => Token::Length,
                        "substr" => Token::Substr,
                        "index" => Token::Index,
                        "split" => Token::Split,
                        "sub" => Token::Sub,
                        "gsub" => Token::Gsub,
                        "sprintf" => Token::Sprintf,
                        "tolower" => Token::Tolower,
                        "toupper" => Token::Toupper,
                        "sin" => Token::Sin,
                        "cos" => Token::Cos,
                        "sqrt" => Token::Sqrt,
                        "log" => Token::Log,
                        "exp" => Token::Exp,
                        "int" => Token::Int,
                        "rand" => Token::Rand,
                        "srand" => Token::Srand,
                        _ => Token::Var(ident),
                    };
                    tokens.push(tok);
                }
                _ => {
                    self.next_char(); // skip unknown
                }
            }
        }
        tokens
    }
}
