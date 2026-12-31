//! Makes a tree of the words. The order of operators is that of Excel: the sign
//! comes before `^`, and `^` goes from left to right.
use super::{lex::{lex, Token}, names::Function, Expr, File, Grammar, Operator};
use crate::{place::Point, sheet::SheetId, value::Value, workbook::Workbook};
use alloc::{boxed::Box, string::String, sync::Arc, vec::Vec};

/// Where a formula cannot be read, as a place in its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wrong {
    pub at: usize,
}

const LONGEST: usize = 32_768;
/// Brackets and functions inside each other
const DEEPEST: usize = 100;
/// Parts below each other in the tree, for `1+1+1+…`
const TALLEST: usize = 3_000;

struct Reader<'a> {
    book: &'a Workbook,
    sheet: SheetId,
    grammar: Grammar,
    tokens: Vec<(Token, usize)>,
    next: usize,
    deep: usize,
    parts: usize,
}

pub(super) fn read(book: &Workbook, sheet: SheetId, text: &str, grammar: Grammar) -> Result<Expr, Wrong> {
    if text.len() > LONGEST {
        return Err(Wrong { at: LONGEST });
    }
    let tokens = lex(text, grammar)?.tokens;
    let mut reader = Reader { book, sheet, grammar, tokens, next: 0, deep: 0, parts: 0 };
    let tree = reader.expression(0)?;
    reader.skip();
    match reader.peek() {
        Token::End => Ok(tree),
        _ => Err(reader.wrong()),
    }
}

/// How tightly an operator binds.
fn strength(operator: Operator) -> u8 {
    match operator {
        Operator::Equal | Operator::Not | Operator::Less | Operator::LessEqual | Operator::Greater | Operator::GreaterEqual => 1,
        Operator::Join => 2,
        Operator::Add | Operator::Subtract => 3,
        Operator::Multiply | Operator::Divide => 4,
        Operator::Power => 5,
        Operator::Union => 7,
        Operator::Common => 8,
        Operator::Range => 9,
    }
}

impl Reader<'_> {
    fn peek(&self) -> &Token {
        &self.tokens[self.next.min(self.tokens.len() - 1)].0
    }
    fn wrong(&self) -> Wrong {
        Wrong { at: self.tokens[self.next.min(self.tokens.len() - 1)].1 }
    }
    fn take(&mut self) -> Token {
        let token = self.peek().clone();
        self.next += 1;
        token
    }
    fn skip(&mut self) {
        while *self.peek() == Token::Space {
            self.next += 1;
        }
    }
    fn expect(&mut self, token: Token) -> Result<(), Wrong> {
        self.skip();
        if *self.peek() != token {
            return Err(self.wrong());
        }
        self.next += 1;
        Ok(())
    }

    fn expression(&mut self, least: u8) -> Result<Expr, Wrong> {
        self.deep += 1;
        if self.deep > DEEPEST {
            return Err(self.wrong());
        }
        let mut left = self.sign()?;
        loop {
            let before = self.next;
            self.skip();
            let operator = match self.peek() {
                Token::Operator(operator) => *operator,
                // A space between two references
                Token::Cell(_) | Token::Sheet(_) | Token::Column(_) | Token::Row(_) | Token::Name(_) if before < self.next && is_reference(&left) => Operator::Common,
                _ => break,
            };
            let own = strength(operator);
            if own <= least {
                break;
            }
            if !(operator == Operator::Common && !matches!(self.peek(), Token::Operator(_))) {
                self.next += 1;
            }
            self.parts += 1;
            if self.parts > TALLEST {
                return Err(self.wrong());
            }
            let right = self.expression(own)?;
            left = Expr::Two(operator, Box::new(left), Box::new(right));
        }
        self.deep -= 1;
        Ok(left)
    }

    fn sign(&mut self) -> Result<Expr, Wrong> {
        self.skip();
        let mut signs = Vec::new();
        while let Token::Operator(sign @ (Operator::Add | Operator::Subtract)) = *self.peek() {
            signs.push(sign);
            self.next += 1;
            self.skip();
            if signs.len() > DEEPEST {
                return Err(self.wrong());
            }
        }
        let mut part = self.reference()?;
        while *self.peek() == Token::Percent {
            self.next += 1;
            self.parts += 1;
            if self.parts > TALLEST {
                return Err(self.wrong());
            }
            part = Expr::Percent(Box::new(part));
        }
        while let Some(sign) = signs.pop() {
            part = if sign == Operator::Subtract { Expr::Minus(Box::new(part)) } else { Expr::Plus(Box::new(part)) };
        }
        Ok(part)
    }

    fn reference(&mut self) -> Result<Expr, Wrong> {
        let mut left = self.part()?;
        while *self.peek() == Token::Colon {
            self.parts += 1;
            if !is_reference(&left) || self.parts > TALLEST {
                return Err(self.wrong());
            }
            self.next += 1;
            let start = self.wrong();
            let right = self.part()?;
            if !is_reference(&right) {
                return Err(start);
            }
            left = Expr::Two(Operator::Range, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    /// Whether a plain cell stands behind the `:`.
    fn cell_follows(&self) -> bool {
        let token = |at: usize| self.tokens.get(at).map(|t| &t.0);
        let at = self.next + 1 + matches!(token(self.next + 1), Some(Token::Sheet(_))) as usize;
        matches!(token(at), Some(Token::Cell(_)))
    }

    /// One part, and `:` with a second corner.
    fn part(&mut self) -> Result<Expr, Wrong> {
        let sheet = match self.peek().clone() {
            Token::Sheet(name) => {
                let id = self.book.sheet_named(&name).map(|s| s.id()).ok_or(self.wrong())?;
                self.next += 1;
                Some(id)
            }
            _ => None,
        };
        let start = self.wrong();
        let one = self.take();
        let second = *self.peek() == Token::Colon;
        match one {
            Token::Cell(one) if !second || !self.cell_follows() => Ok(Expr::Cell(sheet, one)),
            Token::Cell(one) => Ok(Expr::Area(sheet, one, self.corner(sheet, |t| matches!(t, Token::Cell(_)))?)),
            Token::Column(one) if second => Ok(Expr::Columns(sheet, one, self.corner(sheet, |t| matches!(t, Token::Column(_)))?)),
            Token::Row(one) if second => Ok(Expr::Rows(sheet, one, self.corner(sheet, |t| matches!(t, Token::Row(_)))?)),
            // A name may look like a column
            Token::Column(point) if !point.fixed_column => Ok(Expr::Name(sheet, Arc::from(crate::place::column_name(point.at.column)))),
            Token::Name(name) => Ok(Expr::Name(sheet, Arc::from(name))),
            Token::Error(error) if !second => Ok(Expr::Error(error)),
            _ if sheet.is_some() || second && !matches!(one, Token::Function(_) | Token::Open) => Err(start),
            Token::Number(number) => Ok(Expr::Number(number)),
            Token::Text(text) => Ok(Expr::Text(Arc::from(text))),
            Token::Bool(value) => Ok(Expr::Bool(value)),
            Token::Open => {
                let mut inside = self.expression(0)?;
                self.skip();
                // `(A1:A2,C3)` is one reference of several areas
                while *self.peek() == Token::Next && self.grammar.file != File::Ods && is_reference(&inside) {
                    self.next += 1;
                    self.parts += 1;
                    let more = self.expression(0)?;
                    if !is_reference(&more) || self.parts > TALLEST {
                        return Err(self.wrong());
                    }
                    inside = Expr::Two(Operator::Union, Box::new(inside), Box::new(more));
                    self.skip();
                }
                self.expect(Token::Close)?;
                Ok(Expr::Paren(Box::new(inside)))
            }
            Token::ArrayOpen => self.array(),
            Token::Function(name) => self.call(name, start),
            _ => Err(start),
        }
    }

    fn corner(&mut self, sheet: Option<SheetId>, fits: fn(&Token) -> bool) -> Result<Point, Wrong> {
        self.next += 1;
        // `Sheet1!A1:Sheet1!B2`
        if let Token::Sheet(name) = self.peek() {
            let id = self.book.sheet_named(name).map(|s| s.id());
            if id.is_none() || id != Some(sheet.unwrap_or(self.sheet)) {
                return Err(self.wrong());
            }
            self.next += 1;
        }
        if !fits(self.peek()) {
            return Err(self.wrong());
        }
        let start = self.wrong();
        let point = match self.take() {
            Token::Cell(point) | Token::Column(point) | Token::Row(point) => point,
            _ => return Err(start),
        };
        // No third corner
        if *self.peek() == Token::Colon { Err(self.wrong()) } else { Ok(point) }
    }

    fn call(&mut self, name: String, start: Wrong) -> Result<Expr, Wrong> {
        self.next += 1;
        let mut arguments = Vec::new();
        self.skip();
        if *self.peek() == Token::Close {
            self.next += 1;
        } else {
            loop {
                self.skip();
                arguments.push(if matches!(self.peek(), Token::Next | Token::Close) { Expr::Missing } else { self.expression(0)? });
                self.skip();
                let at = self.wrong();
                match self.take() {
                    Token::Next => {}
                    Token::Close => break,
                    _ => return Err(at),
                }
            }
        }
        match Function::named(&name, self.grammar) {
            Some(function) => {
                let definition = function.definition();
                if arguments.len() < definition.least as usize || arguments.len() > definition.most as usize {
                    return Err(start);
                }
                // ODS files write TRUE()
                Ok(match definition.english {
                    "TRUE" => Expr::Bool(true),
                    "FALSE" => Expr::Bool(false),
                    _ => Expr::Call(function, arguments),
                })
            }
            None => Ok(Expr::Unknown(Arc::from(name.to_uppercase()), arguments)),
        }
    }

    fn array(&mut self) -> Result<Expr, Wrong> {
        let mut values = Vec::new();
        let (mut width, mut rows, mut in_row) = (None, 1u32, 0u32);
        loop {
            self.skip();
            let mut minus = false;
            while let Token::Operator(sign @ (Operator::Add | Operator::Subtract)) = *self.peek() {
                minus ^= sign == Operator::Subtract;
                self.next += 1;
            }
            let at = self.wrong();
            values.push(match self.take() {
                Token::Number(number) => Value::Number(if minus { -number } else { number }),
                Token::Text(text) if !minus => Value::text(&text),
                Token::Bool(value) if !minus => Value::Bool(value),
                Token::Error(error) if !minus => Value::Error(error),
                _ => return Err(at),
            });
            in_row += 1;
            self.skip();
            let at = self.wrong();
            let end = match self.take() {
                Token::NextColumn => continue,
                Token::NextRow => false,
                Token::ArrayClose => true,
                _ => return Err(at),
            };
            if *width.get_or_insert(in_row) != in_row {
                return Err(at);
            }
            if end {
                return Ok(Expr::Array(rows, in_row, Arc::from(values)));
            }
            rows += 1;
            in_row = 0;
        }
    }
}

fn is_reference(tree: &Expr) -> bool {
    match tree {
        Expr::Cell(..) | Expr::Area(..) | Expr::Columns(..) | Expr::Rows(..) | Expr::Name(..) | Expr::Error(crate::Error::Ref) => true,
        Expr::Two(Operator::Common | Operator::Union | Operator::Range, ..) => true,
        Expr::Call(function, _) => function.definition().gives_reference(),
        Expr::Paren(one) => is_reference(one),
        _ => false,
    }
}
