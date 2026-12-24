//! `$((expression))`.

use crate::String;
use super::expand::read_env;

pub(super) fn eval_arithmetic(expr: &str) -> i64 {
    let mut parser = ArithParser {
        bytes: expr.as_bytes(),
        pos: 0,
    };
    parser.parse_expr()
}

struct ArithParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> ArithParser<'a> {
    fn parse_expr(&mut self) -> i64 {
        let mut value = self.parse_term();
        loop {
            self.skip_ws();
            if self.eat(b'+') {
                value += self.parse_term();
            } else if self.eat(b'-') {
                value -= self.parse_term();
            } else {
                return value;
            }
        }
    }

    fn parse_term(&mut self) -> i64 {
        let mut value = self.parse_factor();
        loop {
            self.skip_ws();
            if self.eat(b'*') {
                value *= self.parse_factor();
            } else if self.eat(b'/') {
                let rhs = self.parse_factor();
                value = if rhs == 0 { 0 } else { value / rhs };
            } else if self.eat(b'%') {
                let rhs = self.parse_factor();
                value = if rhs == 0 { 0 } else { value % rhs };
            } else {
                return value;
            }
        }
    }

    fn parse_factor(&mut self) -> i64 {
        self.skip_ws();
        if self.eat(b'(') {
            let value = self.parse_expr();
            let _ = self.eat(b')');
            return value;
        }
        if self.eat(b'-') {
            return -self.parse_factor();
        }
        if self.eat(b'+') {
            return self.parse_factor();
        }
        if self.peek_is_name_start() {
            let name = self.parse_name();
            return read_env(&name)
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(0);
        }
        self.parse_number()
    }

    fn parse_number(&mut self) -> i64 {
        self.skip_ws();
        let start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        core::str::from_utf8(&self.bytes[start..self.pos])
            .ok()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0)
    }

    fn parse_name(&mut self) -> String {
        let start = self.pos;
        self.pos += 1;
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos] == b'_' || self.bytes[self.pos].is_ascii_alphanumeric())
        {
            self.pos += 1;
        }
        core::str::from_utf8(&self.bytes[start..self.pos])
            .unwrap_or("")
            .into()
    }

    fn peek_is_name_start(&self) -> bool {
        self.pos < self.bytes.len()
            && (self.bytes[self.pos] == b'_' || self.bytes[self.pos].is_ascii_alphabetic())
    }

    fn eat(&mut self, ch: u8) -> bool {
        self.skip_ws();
        if self.pos < self.bytes.len() && self.bytes[self.pos] == ch {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos] == b' ' || self.bytes[self.pos] == b'\t')
        {
            self.pos += 1;
        }
    }
}
