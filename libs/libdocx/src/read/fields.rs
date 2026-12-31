// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Fields: an instruction such as `PAGE`, and the text that it gave last.

use crate::kept::Mark;
use alloc::{format, rc::Rc, string::String, vec, vec::Vec};
use libdocument::{Field, FieldKind, Object};

pub enum Step<'a> {
    Begin,
    Instruction(&'a str),
    Separate,
    End,
}

enum State {
    Instruction,
    /// The document knows the kind and collects the text.
    Value(FieldKind, String),
    /// The text stands in the document between two marks.
    Text,
    Link(Option<Rc<str>>),
    /// Its value is in the document, only the end is to come.
    Done,
}

struct Open {
    instruction: String,
    state: State,
}

/// The fields that are open at a place of the text
#[derive(Default)]
pub struct Fields {
    open: Vec<Open>,
    /// Fields in the instruction or the value of another one
    inside: usize,
}

const MOST_OPEN: usize = 64;

impl Fields {
    pub fn link(&self) -> Option<Rc<str>> {
        self.open.iter().rev().find_map(|open| if let State::Link(link) = &open.state { link.clone() } else { None })
    }

    /// The instruction that is being read
    pub fn instruction(&self) -> Option<&str> {
        self.open.last().filter(|open| matches!(open.state, State::Instruction)).map(|open| &*open.instruction)
    }

    /// Lets only the value of the innermost field stay, as ordinary text.
    pub fn show_only(&mut self) {
        if let Some(open) = self.open.last_mut() {
            open.state = State::Done;
        }
    }

    /// Whether text belongs to the instruction. DOC files do not tell it apart.
    pub fn wants_instruction(&self) -> bool {
        matches!(self.open.last(), Some(Open { state: State::Instruction, .. }))
    }

    pub fn takes_text(&self) -> bool {
        match self.open.last() {
            Some(Open { state: State::Value(..), .. }) => true,
            // Only the value of a field inside is no text of the document.
            Some(Open { state: State::Instruction, .. }) => self.inside > 0,
            _ => false,
        }
    }

    /// Whether another field cannot begin here.
    fn is_busy(&self) -> bool {
        matches!(self.open.last(), Some(Open { state: State::Instruction | State::Value(..), .. }))
    }

    /// Takes text that belongs to a field and not to the document.
    pub fn take(&mut self, text: &str) -> bool {
        match self.open.last_mut().map(|open| &mut open.state) {
            Some(State::Value(_, shown)) => shown.push_str(text),
            // Real text in an instruction: the field is broken, or never ends.
            Some(State::Instruction) if self.inside > 0 => {}
            _ => return false,
        }
        true
    }

    /// Gives what has to be put into the text, and whether something is lost.
    pub fn step(&mut self, step: Step) -> (Vec<Object>, bool) {
        match step {
            Step::Begin if self.inside > 0 || self.is_busy() || self.open.len() == MOST_OPEN => {
                self.inside += 1;
                return (Vec::new(), true);
            }
            Step::End if self.inside > 0 => self.inside -= 1,
            _ if self.inside > 0 => {}
            Step::Begin => self.open.push(Open { instruction: String::new(), state: State::Instruction }),
            Step::Instruction(text) => {
                if let Some(Open { instruction, state: State::Instruction }) = self.open.last_mut() {
                    instruction.push_str(text);
                }
            }
            Step::Separate => {
                if let Some(open @ Open { state: State::Instruction, .. }) = self.open.last_mut() {
                    open.state = start(&open.instruction);
                    if let State::Text = open.state {
                        return (vec![mark(Mark::FieldStart(open.instruction.clone()))], false);
                    }
                }
            }
            Step::End => {
                let Some(open) = self.open.pop() else { return (Vec::new(), false) };
                return (ending(open), false);
            }
        }
        (Vec::new(), false)
    }

    /// Ends the fields that hold only a value. If one never ends, no more than the
    /// rest of its paragraph is taken for a part of it.
    pub fn end_line(&mut self) -> Vec<Field> {
        self.inside = 0;
        let mut ended = Vec::new();
        for open in &mut self.open {
            if let State::Value(..) = open.state {
                if let State::Value(kind, shown) = core::mem::replace(&mut open.state, State::Done) {
                    ended.push(Field { kind, shown });
                }
            }
        }
        ended
    }
}

fn mark(mark: Mark) -> Object {
    Object::Kept(mark.keep(""))
}

fn ending(open: Open) -> Vec<Object> {
    match open.state {
        State::Value(kind, shown) => vec![Object::Field(Field { kind, shown })],
        State::Text => vec![mark(Mark::FieldEnd)],
        State::Link(_) | State::Done => Vec::new(),
        // A field that never had a value
        State::Instruction => match start(&open.instruction) {
            State::Value(kind, _) => vec![Object::Field(Field { kind, shown: String::new() })],
            State::Text => vec![mark(Mark::FieldStart(open.instruction)), mark(Mark::FieldEnd)],
            _ => Vec::new(),
        },
    }
}

/// Words of an instruction. One in quotes may have spaces.
fn words(text: &str) -> Vec<String> {
    let (mut all, mut word, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '"' | '“' | '”' => (quoted, any) = (!quoted, true),
            '\\' if quoted && matches!(letters.peek(), Some('"' | '\\')) => word.extend(letters.next()),
            ' ' | '\t' | '\n' if !quoted => {
                if any {
                    all.push(core::mem::take(&mut word));
                }
                any = false;
            }
            _ => {
                word.push(c);
                any = true;
            }
        }
    }
    if any {
        all.push(word);
    }
    all
}

fn start(instruction: &str) -> State {
    let words = words(instruction);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let Some((name, rest)) = words.split_first() else { return State::Text };
    // This only says that the format stays.
    let rest: Vec<&str> = match rest {
        [rest @ .., "\\*", "MERGEFORMAT" | "Mergeformat" | "mergeformat"] => rest.to_vec(),
        rest => rest.to_vec(),
    };
    let value = |kind| State::Value(kind, String::new());
    match (name.to_ascii_uppercase().as_str(), &rest[..]) {
        ("PAGE", []) => value(FieldKind::PageNumber),
        ("NUMPAGES", []) => value(FieldKind::PageCount),
        ("DATE" | "TIME", ["\\@", pattern]) => value(FieldKind::Date((*pattern).into())),
        ("PAGEREF", [name] | [name, "\\h"]) => value(FieldKind::PageOf(Rc::from(*name))),
        ("REF", [name] | [name, "\\h"]) => value(FieldKind::TextOf(Rc::from(*name))),
        ("HYPERLINK", rest) => State::Link(address(rest)),
        _ => State::Text,
    }
}

fn address(words: &[&str]) -> Option<Rc<str>> {
    let (mut address, mut place) = (String::new(), None);
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match *word {
            "\\l" => place = words.next(),
            "\\o" | "\\t" => drop(words.next()),
            word if word.starts_with('\\') => {}
            word if address.is_empty() => address = word.into(),
            _ => {}
        }
    }
    let whole = place.map_or(address.clone(), |place| format!("{address}#{place}"));
    (!whole.is_empty()).then(|| Rc::from(whole))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_are_understood() {
        assert_eq!(words(r#" HYPERLINK  "a b\\c" \l x"#), ["HYPERLINK", r"a b\c", "\\l", "x"]);
        assert!(matches!(start(" PAGE  \\* MERGEFORMAT "), State::Value(FieldKind::PageNumber, _)));
        assert!(matches!(start("PAGE \\* roman"), State::Text));
        assert!(matches!(start("DATE \\@ \"d. MMMM yyyy\""), State::Value(FieldKind::Date(p), _) if p == "d. MMMM yyyy"));
        assert!(matches!(start("TOC \\o \"1-3\""), State::Text));
        assert_eq!(address(&["https://a.example/", "\\l", "b", "\\o", "tip"]).as_deref(), Some("https://a.example/#b"));
        assert_eq!(address(&["\\l", "b"]).as_deref(), Some("#b"));
    }
}
