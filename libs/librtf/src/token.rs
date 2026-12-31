// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Splits a file into its words, symbols and texts, and knows for every group
//! where it ends. Nothing here depends on the meaning of the words.

use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token<'a> {
    Open,
    Close,
    Word(&'a str, Option<i32>),
    Symbol(u8),
    Hex(u8),
    Text(&'a [u8]),
    Binary(&'a [u8]),
}

pub struct Tokens<'a> {
    pub data: &'a [u8],
    pub at: usize,
    pub end: usize,
}

impl<'a> Tokens<'a> {
    pub fn new(data: &'a [u8], at: usize, end: usize) -> Self {
        Self { data, at, end: end.min(data.len()) }
    }

    fn peek(&self, ahead: usize) -> Option<u8> {
        let at = self.at.checked_add(ahead)?;
        (at < self.end).then(|| self.data[at])
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        while matches!(self.peek(0), Some(b'\r' | b'\n' | 0)) {
            self.at += 1;
        }
        let first = self.peek(0)?;
        let start = self.at;
        match first {
            b'{' => {
                self.at += 1;
                Some(Token::Open)
            }
            b'}' => {
                self.at += 1;
                Some(Token::Close)
            }
            b'\\' => Some(self.control()),
            _ => {
                while !matches!(self.peek(0), None | Some(b'\\' | b'{' | b'}' | b'\r' | b'\n' | 0)) {
                    self.at += 1;
                }
                Some(Token::Text(&self.data[start..self.at]))
            }
        }
    }
}

impl<'a> Tokens<'a> {
    fn control(&mut self) -> Token<'a> {
        self.at += 1;
        let start = self.at;
        while self.peek(0).is_some_and(|c| c.is_ascii_alphabetic()) {
            self.at += 1;
        }
        if self.at == start {
            return self.symbol();
        }
        let word = core::str::from_utf8(&self.data[start..self.at]).unwrap_or("");
        let negative = self.peek(0) == Some(b'-') && self.peek(1).is_some_and(|c| c.is_ascii_digit());
        if negative {
            self.at += 1;
        }
        let mut value: Option<i64> = None;
        while let Some(digit) = self.peek(0).filter(u8::is_ascii_digit) {
            value = Some((value.unwrap_or(0) * 10 + (digit - b'0') as i64).min(i32::MAX as i64));
            self.at += 1;
        }
        if self.peek(0) == Some(b' ') {
            self.at += 1;
        }
        let value = value.map(|v| if negative { -v } else { v } as i32);
        if word == "bin" {
            let length = value.unwrap_or(0).max(0) as usize;
            let from = self.at;
            self.at = from.saturating_add(length).min(self.end);
            return Token::Binary(&self.data[from..self.at]);
        }
        Token::Word(word, value)
    }

    fn symbol(&mut self) -> Token<'a> {
        let Some(sign) = self.peek(0) else { return Token::Text(&[]) };
        self.at += 1;
        if sign != b'\'' {
            return Token::Symbol(sign);
        }
        let digit = |c: Option<u8>| c.and_then(|c| (c as char).to_digit(16));
        match (digit(self.peek(0)), digit(self.peek(1))) {
            (Some(high), Some(low)) => {
                self.at += 2;
                Token::Hex((high * 16 + low) as u8)
            }
            _ => Token::Text(&[]),
        }
    }
}

/// The groups of a file with their ends, in the order of their beginnings.
pub struct Groups {
    pairs: Vec<(u32, u32)>,
    /// Every group is closed and nothing is closed that was not open.
    pub sound: bool,
}

/// More levels than this are an attack or damage.
const DEEPEST: usize = 2000;
const MOST: usize = 4_000_000;

impl Groups {
    /// Nothing if there are too many groups, or too many inside each other.
    /// The file must be shorter than 4 GiB.
    pub fn new(data: &[u8]) -> Option<Self> {
        let mut pairs: Vec<(u32, u32)> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        let mut sound = true;
        let mut tokens = Tokens::new(data, 0, data.len());
        while let Some(token) = tokens.next() {
            match token {
                Token::Open => {
                    if open.len() == DEEPEST || pairs.len() == MOST {
                        return None;
                    }
                    open.push(pairs.len());
                    pairs.push((tokens.at as u32 - 1, data.len() as u32));
                }
                Token::Close => {
                    match open.pop() {
                        Some(group) => pairs[group].1 = tokens.at as u32 - 1,
                        None => sound = false,
                    }
                    // What follows the document does not belong to it.
                    if open.is_empty() {
                        break;
                    }
                }
                _ => {}
            }
        }
        Some(Self { sound: sound && open.is_empty(), pairs })
    }

    /// Where the closing brace of the group is that opens at `open`.
    pub fn end(&self, open: usize) -> usize {
        match self.pairs.binary_search_by_key(&(open as u32), |pair| pair.0) {
            Ok(at) => self.pairs[at].1 as usize,
            Err(_) => open,
        }
    }
}
