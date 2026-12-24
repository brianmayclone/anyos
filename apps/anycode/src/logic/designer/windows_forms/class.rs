//! The class of a form: its fields and the statements of `InitializeComponent`.
use super::lexer::{tokens, Kind, Token};
use super::*;
use core::ops::Range;

pub struct Field {
    pub name: String,
    /// Without its namespace.
    pub class: String,
    pub span: Range<usize>,
    /// Several names in one declaration.
    pub shared: bool,
}

/// `target` is a field, or nothing for the form itself.
#[derive(Debug, PartialEq)]
pub enum What {
    Create { name: String, class: String },
    Set { target: Option<String>, member: String },
    Event { target: Option<String>, event: String, handler: Option<String> },
    Add { target: Option<String>, children: Vec<String> },
    Other,
}

pub struct Statement {
    pub what: What,
    /// With its semicolon.
    pub span: Range<usize>,
    /// Of the tokens.
    words: Range<usize>,
    /// What is assigned, in tokens.
    value: Range<usize>,
}

pub struct Class<'a> {
    pub text: &'a str,
    pub name: String,
    pub fields: Vec<Field>,
    pub statements: Vec<Statement>,
    /// Between the braces of the method.
    pub body: Range<usize>,
    /// Where the class ends, at its brace.
    pub end: usize,
    tokens: Vec<Token>,
}

const MODIFIERS: [&str; 8] = ["private", "public", "protected", "internal", "static", "readonly", "new", "volatile"];

/// Position of the bracket that closes the one at `open`.
pub fn closing(text: &str, tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        if token.kind != Kind::Sign {
            continue;
        }
        match text.as_bytes()[token.start] {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// Classes in the text: name and the positions of their braces.
pub fn classes(text: &str, tokens: &[Token]) -> Vec<(String, usize, usize)> {
    let word = |i: usize| tokens.get(i).map_or("", |t: &Token| &text[t.start..t.end]);
    (0..tokens.len())
        .filter(|i| word(*i) == "class" && tokens.get(i + 1).is_some_and(|t| t.kind == Kind::Word))
        .filter_map(|i| {
            let open = (i + 2..tokens.len()).find(|n| matches!(word(*n), "{" | ";"))?;
            let close = closing(text, tokens, open)?;
            Some((String::from(word(i + 1)), open, close))
        })
        .collect()
}

impl<'a> Class<'a> {
    pub fn read(text: &'a str) -> Option<Self> {
        let tokens = tokens(text)?;
        let word = |i: usize| tokens.get(i).map_or("", |t: &Token| &text[t.start..t.end]);
        for (name, open, close) in classes(text, &tokens) {
            let head = (open + 1..close).find(|i| {
                word(*i) == "InitializeComponent" && word(i - 1) == "void" && word(i + 1) == "(" && word(i + 2) == ")" && word(i + 3) == "{"
            });
            let Some(head) = head else { continue };
            let body_open = head + 3;
            let body_close = closing(text, &tokens, body_open)?;
            let mut class = Class {
                text,
                name,
                fields: Vec::new(),
                statements: Vec::new(),
                body: tokens[body_open].end..tokens[body_close].start,
                end: tokens[close].start,
                tokens: Vec::new(),
            };
            class.tokens = tokens;
            class.read_fields(open + 1..close);
            class.read_statements(body_open + 1..body_close)?;
            return Some(class);
        }
        None
    }

    fn word(&self, i: usize) -> &str {
        self.tokens.get(i).map_or("", |t| &self.text[t.start..t.end])
    }

    pub fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.name == name)
    }

    pub fn words(&self, range: Range<usize>) -> Vec<&str> {
        range.map(|i| self.word(i)).collect()
    }

    pub fn statement_words(&self, statement: &Statement) -> Vec<&str> {
        self.words(statement.words.clone())
    }

    pub fn body_words(&self) -> Vec<&str> {
        let inside = |t: &&Token| self.body.contains(&t.start);
        self.tokens.iter().filter(inside).map(|t| &self.text[t.start..t.end]).collect()
    }

    pub fn value(&self, statement: &Statement) -> Vec<&str> {
        self.words(statement.value.clone())
    }

    pub fn value_span(&self, statement: &Statement) -> Range<usize> {
        self.tokens[statement.value.start].start..self.tokens[statement.value.end - 1].end
    }

    pub fn mentions(&self, statement: &Statement, name: &str) -> bool {
        self.own_words(statement.words.clone(), name).next().is_some()
    }

    /// Places in the class where the word is one of its members, not one of
    /// something else.
    pub fn member_places(&self, name: &str) -> Vec<Range<usize>> {
        self.own_words(0..self.tokens.len(), name).map(|i| self.tokens[i].start..self.tokens[i].end).collect()
    }

    fn own_words<'b>(&'b self, range: Range<usize>, name: &'b str) -> impl Iterator<Item = usize> + 'b {
        range.filter(move |i| {
            self.word(*i) == name
                && self.tokens[*i].kind == Kind::Word
                && (*i == 0 || self.word(i - 1) != "." || (*i > 1 && self.word(i - 2) == "this"))
        })
    }

    fn read_fields(&mut self, range: Range<usize>) {
        let mut at = range.start;
        while at < range.end {
            // An attribute, then a member up to its semicolon or body.
            if self.word(at) == "[" {
                at = closing(self.text, &self.tokens, at).unwrap_or(range.end) + 1;
                continue;
            }
            let Some(end) = (at..range.end).find(|i| matches!(self.word(*i), ";" | "{" | "=" | "(")) else { return };
            let mut last = end;
            while last < range.end && self.word(last) != ";" {
                if matches!(self.word(last), "{" | "(" | "[") {
                    let body = self.word(last) == "{";
                    last = closing(self.text, &self.tokens, last).unwrap_or(range.end);
                    if body && self.word(last + 1) != ";" {
                        break;
                    }
                }
                last += 1;
            }
            if matches!(self.word(end), ";" | "=") {
                let first = (at..end).find(|i| !MODIFIERS.contains(&self.word(*i))).unwrap_or(end);
                let names: Vec<usize> = (first..end).filter(|i| matches!(self.word(i + 1), ";" | "=" | ",")).collect();
                let depth = self.words(first..end).iter().filter(|w| matches!(**w, "<" | "[")).count();
                if let Some(name) = names.first().filter(|name| **name > first && depth == 0) {
                    let class = (first..*name).rev().find(|i| self.tokens[*i].kind == Kind::Word);
                    let class = class.map_or("", |i| self.word(i));
                    let fields: Vec<Field> = names
                        .iter()
                        .map(|name| Field {
                            name: String::from(self.word(*name)),
                            class: String::from(class),
                            span: self.tokens[at].start..self.tokens[last.min(range.end)].end,
                            shared: names.len() > 1,
                        })
                        .collect();
                    self.fields.extend(fields);
                }
            }
            at = last + 1;
        }
    }

    fn read_statements(&mut self, range: Range<usize>) -> Option<()> {
        let mut at = range.start;
        while at < range.end {
            let mut end = at;
            while end < range.end && self.word(end) != ";" {
                // Brackets hold no end of this statement.
                end = if matches!(self.word(end), "(" | "[" | "{") { closing(self.text, &self.tokens, end)? } else { end };
                end += 1;
            }
            if end >= range.end {
                // Something without a semicolon at its end is not for us.
                return None;
            }
            let (what, value) = self.understand(at, end);
            self.statements.push(Statement {
                what,
                span: self.tokens[at].start..self.tokens[end].end,
                words: at..end,
                value,
            });
            at = end + 1;
        }
        Some(())
    }

    fn understand(&self, at: usize, end: usize) -> (What, Range<usize>) {
        let nothing = (What::Other, at..at);
        let mut at = if self.word(at) == "this" && self.word(at + 1) == "." { at + 2 } else { at };
        // `one.two.three` and what follows.
        let mut path = Vec::new();
        loop {
            if self.tokens[at].kind != Kind::Word {
                return nothing;
            }
            path.push(self.word(at));
            at += 1;
            if self.word(at) != "." {
                break;
            }
            at += 1;
        }
        let known = self.field(path[0]).is_some();
        let target = known.then(|| String::from(path[0]));
        let rest = &path[known as usize..];
        let value = at + 1..end;
        match (self.word(at), rest) {
            ("=", []) if self.word(at + 1) == "new" && self.word(end - 1) == ")" => {
                let open = (at + 2..end).find(|i| self.word(*i) == "(").unwrap_or(end);
                // `new()` leaves the class to the field.
                let class = if open == at + 2 { self.field(path[0]).map_or("", |f| &f.class) } else { self.word(open - 1) };
                (What::Create { name: String::from(path[0]), class: String::from(class) }, value)
            }
            ("=", [member]) => (What::Set { target, member: String::from(*member) }, value),
            ("+", [event]) if self.word(at + 1) == "=" => {
                (What::Event { target, event: String::from(*event), handler: self.handler(at + 2, end) }, at + 2..end)
            }
            ("(", ["Controls", "Add"]) => match self.members(value.start, end - 1) {
                Some(children) => (What::Add { target, children: children.into_iter().take(1).collect() }, value),
                None => nothing,
            },
            ("(", ["Controls", "AddRange"]) => {
                let open = (value.start..end).find(|i| matches!(self.word(*i), "{" | "[") && self.word(i + 1) != "]");
                let children = open.and_then(|open| self.members(open + 1, closing(self.text, &self.tokens, open)?));
                match children {
                    Some(children) => (What::Add { target, children }, value),
                    None => nothing,
                }
            }
            _ => nothing,
        }
    }

    /// `new EventHandler(this.name)` or `this.name`.
    fn handler(&self, at: usize, end: usize) -> Option<String> {
        let mut words = self.words(at..end);
        if words.first() == Some(&"new") {
            let open = words.iter().position(|w| *w == "(")?;
            words = words[open + 1..words.len() - 1].to_vec();
        }
        match &words[..] {
            [name] | ["this", ".", name] => Some(String::from(*name)),
            _ => None,
        }
    }

    /// Names with commas between them; the first one has to be a field.
    fn members(&self, at: usize, end: usize) -> Option<Vec<String>> {
        let words = self.words(at..end);
        let mut out = Vec::new();
        for part in words.split(|w| *w == ",") {
            match part {
                [name] | ["this", ".", name] => out.push(String::from(*name)),
                [] => {}
                _ => return None,
            }
        }
        out.first().and_then(|name| self.field(name))?;
        Some(out)
    }
}
