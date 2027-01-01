// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Regular expression engine for libjs.
//!
//! A compact backtracking regex engine compatible with `#![no_std]`.
//! Supports the ECMAScript RegExp subset:
//! - Character classes: `[a-z]`, `[^abc]`, `\d`, `\w`, `\s`, `.`
//! - Quantifiers: `*`, `+`, `?`, `{n}`, `{n,}`, `{n,m}` (greedy and lazy)
//! - Groups: `(...)`, `(?:...)`  (capturing and non-capturing)
//! - Alternation: `a|b`
//! - Anchors: `^`, `$`, `\b`, `\B`
//! - Escapes: `\d`, `\D`, `\w`, `\W`, `\s`, `\S`, `\n`, `\r`, `\t`, `\\`, etc.
//! - Backreferences: `\1`, `\2`, ...
//! - Flags: `g`, `i`, `m`, `s`, `u`, `y`

use alloc::string::String;
use crate::text::JsStr;
use alloc::vec;
use alloc::vec::Vec;

mod matcher;
mod program;
mod property;
mod tables;
#[cfg(all(test, feature = "host"))]
mod tests;
use matcher::{Matcher, Spare, Text};
use program::Program;
use property::UnicodeSet;

/// A shorthand and its complement can both occur inside a class. Test their
/// union before applying the outer negation, e.g. [^\W_] or [\s\S].
#[derive(Clone, Debug)]
enum ClassMember {
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
    /// `\p{…}` or its complement `\P{…}`.
    Unicode(UnicodeSet, bool),
    /// A nested class of the `v` flag.
    Nested(Vec<ClassMember>, bool),
    /// `[A--B]`, or `[A&&B]` when the last field is false.
    Combined(Vec<ClassMember>, Vec<ClassMember>, bool),
}

fn any_matches(members: &[ClassMember], ch: char) -> bool {
    members.iter().any(|member| member.matches(ch))
}

impl ClassMember {
    fn matches(&self, ch: char) -> bool {
        match self {
            Self::Range(lo, hi) => *lo <= ch && ch <= *hi,
            Self::Digit(positive) => ch.is_ascii_digit() == *positive,
            Self::Word(positive) => is_word_char(ch) == *positive,
            Self::Space(positive) => is_whitespace(ch) == *positive,
            Self::Unicode(set, positive) => set.contains(ch) == *positive,
            Self::Nested(members, negated) => any_matches(members, ch) != *negated,
            Self::Combined(left, right, subtract) => any_matches(left, ch) && any_matches(right, ch) != *subtract,
        }
    }
}

/// Compiled regex node (instruction).
#[derive(Debug, Clone)]
enum Node {
    /// Match a single character literal.
    Literal(char),
    /// Match a single character (case-insensitive).
    LiteralI(char, char), // (lower, upper)
    /// Match any character (`.` — respects dotAll flag).
    Dot,
    /// Match a character class.
    CharClass {
        members: Vec<ClassMember>,
        negated: bool,
    },
    /// Shorthand class: `\d`
    Digit,
    /// Shorthand class: `\D`
    NotDigit,
    /// Shorthand class: `\w`
    Word,
    /// Shorthand class: `\W`
    NotWord,
    /// Shorthand class: `\s`
    Whitespace,
    /// Shorthand class: `\S`
    NotWhitespace,
    /// Start anchor `^`.
    AnchorStart,
    /// End anchor `$`.
    AnchorEnd,
    /// Word boundary `\b`.
    WordBoundary,
    /// Non-word boundary `\B`.
    NotWordBoundary,
    /// Greedy quantifier.
    Quantifier {
        min: u32,
        max: Option<u32>,
        lazy: bool,
        child: Vec<Node>,
    },
    /// Alternation: try left first, then right.
    Alternation(Vec<Vec<Node>>),
    /// Capturing group.
    Group { index: u32, body: Vec<Node> },
    /// Non-capturing group.
    NonCapGroup { body: Vec<Node> },
    /// Backreference `\n`.
    Backref(u32),
    /// Positive lookahead `(?=...)`.
    Lookahead(Vec<Node>),
    /// Negative lookahead `(?!...)`.
    NegLookahead(Vec<Node>),
    /// Positive lookbehind `(?<=...)`.
    Lookbehind(Vec<Node>),
    /// Negative lookbehind `(?<!...)`.
    NegLookbehind(Vec<Node>),
    /// Named capturing group `(?<name>...)`.
    NamedGroup {
        index: u32,
        body: Vec<Node>,
    },
    /// Named backreference `\k<name>`.
    NamedBackref(String),
}

/// Compiled regular expression.
#[derive(Debug, Clone)]
pub struct Regex {
    program: Program,
    spare: Spare,
    start: Start,
    pub source: String,
    pub flags: RegexFlags,
    pub group_count: u32,
    /// Named group index: name → group index.
    pub named_groups: Vec<(String, u32)>,
}

/// What the first character of a match can be. Most expressions fail at most
/// positions, which this decides without running the matcher.
#[derive(Debug, Clone, Default)]
struct Start {
    /// Only the beginning of the input can match.
    anchored: bool,
    /// A match can be empty or begin with anything.
    any: bool,
    ascii: u128,
    /// Characters outside ASCII are not told apart.
    other: bool,
}

impl Start {
    fn of(nodes: &[Node], flags: RegexFlags) -> Self {
        let mut start = Self { anchored: !flags.multiline && Self::anchors(nodes), ..Self::default() };
        start.any = start.add(nodes);
        start
    }

    fn anchors(nodes: &[Node]) -> bool {
        match nodes.first() {
            Some(Node::AnchorStart) => true,
            Some(Node::Group { body, .. } | Node::NamedGroup { body, .. } | Node::NonCapGroup { body }) => {
                Self::anchors(body)
            }
            Some(Node::Alternation(branches)) => branches.iter().all(|branch| Self::anchors(branch)),
            _ => false,
        }
    }

    /// Collect the first characters of a sequence. True if it can match
    /// without consuming any, so that whatever follows counts as well.
    fn add(&mut self, nodes: &[Node]) -> bool {
        for node in nodes {
            let empty = match node {
                Node::Literal(c) => self.add_char(*c),
                Node::LiteralI(lower, upper) => self.add_char(*lower) | self.add_char(*upper),
                Node::Digit => self.add_ascii(|c| c.is_ascii_digit(), false),
                Node::Word => self.add_ascii(is_word_char, true),
                Node::Whitespace => self.add_ascii(is_whitespace, true),
                Node::CharClass { members, negated } => {
                    self.add_ascii(|c| members.iter().any(|m| m.matches(c)) != *negated, true)
                }
                Node::Dot | Node::NotDigit | Node::NotWord | Node::NotWhitespace => {
                    self.add_ascii(|_| true, true)
                }
                // Zero width. Characters they require are checked later.
                Node::AnchorStart | Node::AnchorEnd | Node::WordBoundary | Node::NotWordBoundary
                | Node::Lookahead(_) | Node::NegLookahead(_) | Node::Lookbehind(_)
                | Node::NegLookbehind(_) => true,
                Node::Backref(_) | Node::NamedBackref(_) => {
                    self.add_ascii(|_| true, true);
                    true
                }
                Node::Quantifier { min, child, .. } => self.add(child) | (*min == 0),
                Node::Group { body, .. } | Node::NamedGroup { body, .. } | Node::NonCapGroup { body } => {
                    self.add(body)
                }
                Node::Alternation(branches) => {
                    branches.iter().fold(false, |empty, branch| self.add(branch) | empty)
                }
            };
            if !empty {
                return false;
            }
        }
        true
    }

    fn add_char(&mut self, c: char) -> bool {
        match c.is_ascii() {
            true => self.ascii |= 1 << c as u32,
            false => self.other = true,
        }
        false
    }

    fn add_ascii(&mut self, matches: impl Fn(char) -> bool, other: bool) -> bool {
        for c in 0..128u8 {
            if matches(char::from(c)) {
                self.ascii |= 1 << c;
            }
        }
        self.other |= other;
        false
    }

    #[inline(always)]
    fn fits(&self, text: impl Text, pos: usize) -> bool {
        if self.anchored && pos != 0 {
            return false;
        }
        self.any || text.get(pos).is_some_and(|c| match c.is_ascii() {
            true => self.ascii >> c as u32 & 1 != 0,
            false => self.other,
        })
    }
}

/// Regex flags.
#[derive(Debug, Clone, Copy, Default)]
pub struct RegexFlags {
    pub global: bool,
    pub ignore_case: bool,
    pub multiline: bool,
    pub dot_all: bool,
    pub unicode: bool,
    /// The `v` flag. Sets `unicode` as well for matching by code point.
    pub unicode_sets: bool,
    pub sticky: bool,
    /// The `d` flag: results say where their groups stand.
    pub has_indices: bool,
}

impl RegexFlags {
    pub fn from_str(s: &str) -> Self {
        let mut f = RegexFlags::default();
        for c in s.chars() {
            match c {
                'g' => f.global = true,
                'i' => f.ignore_case = true,
                'm' => f.multiline = true,
                's' => f.dot_all = true,
                'u' => f.unicode = true,
                'v' => {
                    f.unicode = true;
                    f.unicode_sets = true;
                }
                'y' => f.sticky = true,
                'd' => f.has_indices = true,
                _ => {}
            }
        }
        f
    }

    pub fn to_string(&self) -> String {
        let mut s = String::new();
        if self.has_indices {
            s.push('d');
        }
        if self.global {
            s.push('g');
        }
        if self.ignore_case {
            s.push('i');
        }
        if self.multiline {
            s.push('m');
        }
        if self.dot_all {
            s.push('s');
        }
        if self.unicode {
            s.push('u');
        }
        if self.sticky {
            s.push('y');
        }
        s
    }
}

/// A match result.
#[derive(Debug, Clone)]
pub struct Match {
    /// Overall match start index in UTF-16 code units.
    pub start: usize,
    /// Overall match end index in UTF-16 code units, exclusive.
    pub end: usize,
    /// Captured groups (index 0 = full match, 1.. = groups).
    pub groups: Vec<Option<(usize, usize)>>,
    /// Named group mappings: (name, group_index).
    pub named_groups: Vec<(String, u32)>,
}

impl Match {
    pub fn full_match(&self, input: &JsStr) -> String {
        input.unit_slice(self.start, self.end)
    }

    pub fn group(&self, index: usize, input: &JsStr) -> Option<String> {
        let (start, end) = (*self.groups.get(index)?)?;
        Some(input.unit_slice(start, end))
    }
}

/// Text taken apart for matching. Tokenizers call `exec` on the same text
/// for every token, so the VM keeps the last one.
pub struct Subject {
    text: JsStr,
    unicode: bool,
    /// None if the text is ASCII, where each byte is a character.
    chars: Option<Vec<char>>,
    offsets: Option<Vec<usize>>,
}

impl Subject {
    pub fn new(text: JsStr, unicode: bool) -> Self {
        let chars = (!text.is_ascii()).then(|| subject(&text, unicode));
        let offsets = chars.as_ref().and_then(|chars| unit_offsets(chars, unicode));
        Self { offsets, text, unicode, chars }
    }

    pub fn is(&self, text: &JsStr, unicode: bool) -> bool {
        self.unicode == unicode && self.text.ptr_eq(text)
    }

    /// Number of places for the matcher.
    pub(crate) fn len(&self) -> usize {
        self.chars.as_ref().map_or(self.text.len(), Vec::len)
    }

    /// The text between two places of the matcher.
    pub(crate) fn slice(&self, start: usize, end: usize) -> String {
        match &self.chars {
            Some(chars) => crate::units::collect(&chars[start..end]),
            None => String::from(&self.text[start..end]),
        }
    }
}

/// Matching steps over code points with the u flag, otherwise code units.
fn subject(input: &str, unicode: bool) -> Vec<char> {
    if unicode { input.chars().collect() } else { crate::units::unit_vec(input) }
}

/// Code unit offset of every matcher position. None when they coincide.
fn unit_offsets(chars: &[char], unicode: bool) -> Option<Vec<usize>> {
    let wide = |c: char| c as u32 >= 0x1_0000 && crate::units::lone(c).is_none();
    if !unicode || !chars.iter().any(|&c| wide(c)) {
        return None;
    }
    let mut offsets = Vec::with_capacity(chars.len() + 1);
    let mut offset = 0;
    for &c in chars {
        offsets.push(offset);
        offset += if wide(c) { 2 } else { 1 };
    }
    offsets.push(offset);
    Some(offsets)
}

fn to_units(mut found: Match, offsets: Option<&[usize]>) -> Match {
    if let Some(offsets) = offsets {
        found.start = offsets[found.start];
        found.end = offsets[found.end];
        for (start, end) in found.groups.iter_mut().flatten() {
            *start = offsets[*start];
            *end = offsets[*end];
        }
    }
    found
}

// ── Parser ──

struct RegexParser<'a> {
    chars: Vec<char>,
    pos: usize,
    flags: RegexFlags,
    group_count: u32,
    named_groups: Vec<(String, u32)>,
    invalid: Option<&'static str>,
    _src: &'a str,
}

impl<'a> RegexParser<'a> {
    fn new(pattern: &'a str, flags: RegexFlags) -> Self {
        RegexParser {
            chars: subject(pattern, flags.unicode),
            pos: 0,
            flags,
            group_count: 0,
            named_groups: Vec::new(),
            invalid: None,
            _src: pattern,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn advance(&mut self) -> Option<char> {
        let ch = self.chars.get(self.pos).copied();
        if ch.is_some() {
            self.pos += 1;
        }
        ch
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn parse(&mut self) -> Vec<Node> {
        let nodes = self.parse_alternation();
        if self.peek().is_some() {
            self.invalid = Some("Unmatched closing parenthesis");
        }
        nodes
    }

    fn group_body(&mut self) -> Vec<Node> {
        let body = self.parse_alternation();
        if !self.eat(')') {
            self.invalid = Some("Unterminated group");
        }
        body
    }

    fn parse_alternation(&mut self) -> Vec<Node> {
        let mut branches = vec![self.parse_sequence()];
        while self.eat('|') {
            branches.push(self.parse_sequence());
        }
        if branches.len() == 1 {
            branches.into_iter().next().unwrap()
        } else {
            vec![Node::Alternation(branches)]
        }
    }

    fn parse_sequence(&mut self) -> Vec<Node> {
        let mut nodes = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == ')' || ch == '|' {
                break;
            }
            if let Some(node) = self.parse_atom() {
                let node = self.parse_quantifier(node);
                nodes.push(node);
            }
        }
        nodes
    }

    fn parse_atom(&mut self) -> Option<Node> {
        let ch = self.peek()?;
        match ch {
            '(' => {
                self.advance();
                if self.eat('?') {
                    if self.eat(':') {
                        // Non-capturing group (?:...)
                        let body = self.group_body();
                        Some(Node::NonCapGroup { body })
                    } else if self.eat('=') {
                        // Positive lookahead (?=...)
                        let body = self.group_body();
                        Some(Node::Lookahead(body))
                    } else if self.eat('!') {
                        // Negative lookahead (?!...)
                        let body = self.group_body();
                        Some(Node::NegLookahead(body))
                    } else if self.eat('<') {
                        if self.peek() == Some('=') {
                            // Positive lookbehind (?<=...)
                            self.advance();
                            let body = self.group_body();
                            Some(Node::Lookbehind(body))
                        } else if self.peek() == Some('!') {
                            // Negative lookbehind (?<!...)
                            self.advance();
                            let body = self.group_body();
                            Some(Node::NegLookbehind(body))
                        } else {
                            // Named capturing group (?<name>...)
                            let mut name = String::new();
                            while let Some(c) = self.peek() {
                                if c == '>' {
                                    self.advance();
                                    break;
                                }
                                name.push(c);
                                self.advance();
                            }
                            self.group_count += 1;
                            let idx = self.group_count;
                            self.named_groups.push((name, idx));
                            let body = self.group_body();
                            Some(Node::NamedGroup {
                                index: idx,
                                body,
                            })
                        }
                    } else {
                        // Skip unknown group modifiers
                        while self.peek() != Some(')') && self.peek().is_some() {
                            self.advance();
                        }
                        self.eat(')');
                        None
                    }
                } else {
                    self.group_count += 1;
                    let idx = self.group_count;
                    let body = self.group_body();
                    Some(Node::Group { index: idx, body })
                }
            }
            '[' => Some(self.parse_char_class()),
            '^' => {
                self.advance();
                Some(Node::AnchorStart)
            }
            '$' => {
                self.advance();
                Some(Node::AnchorEnd)
            }
            '.' => {
                self.advance();
                Some(Node::Dot)
            }
            '\\' => {
                self.advance();
                Some(self.parse_escape())
            }
            _ => {
                self.advance();
                if self.flags.ignore_case {
                    let lo = to_lower(ch);
                    let up = to_upper(ch);
                    if lo != up {
                        Some(Node::LiteralI(lo, up))
                    } else {
                        Some(Node::Literal(ch))
                    }
                } else {
                    Some(Node::Literal(ch))
                }
            }
        }
    }

    fn parse_escape(&mut self) -> Node {
        let ch = self.advance().unwrap_or('\\');
        match ch {
            'd' => Node::Digit,
            'D' => Node::NotDigit,
            'w' => Node::Word,
            'W' => Node::NotWord,
            's' => Node::Whitespace,
            'S' => Node::NotWhitespace,
            'b' => Node::WordBoundary,
            'B' => Node::NotWordBoundary,
            'p' | 'P' if self.flags.unicode => match self.parse_property() {
                Some(set) => Node::CharClass { members: vec![ClassMember::Unicode(set, ch == 'p')], negated: false },
                None => Node::Literal(ch),
            },
            'k' => {
                // Named backreference \k<name>
                if self.eat('<') {
                    let mut name = String::new();
                    while let Some(c) = self.peek() {
                        if c == '>' {
                            self.advance();
                            break;
                        }
                        name.push(c);
                        self.advance();
                    }
                    Node::NamedBackref(name)
                } else {
                    Node::Literal('k')
                }
            }
            'n' => Node::Literal('\n'),
            'r' => Node::Literal('\r'),
            't' => Node::Literal('\t'),
            'f' => Node::Literal('\u{000C}'),
            'v' => Node::Literal('\u{000B}'),
            '0' => Node::Literal('\0'),
            '1'..='9' => {
                // Backreference
                let mut n = (ch as u32) - ('0' as u32);
                while let Some(d) = self.peek() {
                    if d >= '0' && d <= '9' {
                        n = n * 10 + (d as u32 - '0' as u32);
                        self.advance();
                    } else {
                        break;
                    }
                }
                Node::Backref(n)
            }
            'x' => {
                // \xHH
                let h = self.advance().unwrap_or('0');
                let l = self.advance().unwrap_or('0');
                let val = hex_val(h) * 16 + hex_val(l);
                Node::Literal(crate::units::point_char(val).unwrap_or('\u{FFFD}'))
            }
            'u' if !self.flags.unicode && !self.four_digits() => {
                if self.flags.ignore_case { Node::LiteralI('u', 'U') } else { Node::Literal('u') }
            }
            'u' => {
                // \uHHHH or \u{HHHH}
                if self.eat('{') {
                    let mut val = 0u32;
                    while let Some(d) = self.peek() {
                        if d == '}' {
                            self.advance();
                            break;
                        }
                        val = val * 16 + hex_val(d);
                        self.advance();
                    }
                    Node::Literal(crate::units::point_char(val).unwrap_or('\u{FFFD}'))
                } else {
                    let mut val = 0u32;
                    for _ in 0..4 {
                        let d = self.advance().unwrap_or('0');
                        val = val * 16 + hex_val(d);
                    }
                    Node::Literal(crate::units::point_char(val).unwrap_or('\u{FFFD}'))
                }
            }
            _ => {
                // Escaped literal
                if self.flags.ignore_case {
                    let lo = to_lower(ch);
                    let up = to_upper(ch);
                    if lo != up {
                        Node::LiteralI(lo, up)
                    } else {
                        Node::Literal(ch)
                    }
                } else {
                    Node::Literal(ch)
                }
            }
        }
    }

    fn four_digits(&self) -> bool {
        self.chars.get(self.pos..self.pos + 4).is_some_and(|digits| digits.iter().all(char::is_ascii_hexdigit))
    }

    fn peek_class_shorthand(&self) -> Option<ClassMember> {
        if self.peek() != Some('\\') {
            return None;
        }
        let ch = *self.chars.get(self.pos + 1)?;
        match ch {
            'd' | 'D' => Some(ClassMember::Digit(ch == 'd')),
            'w' | 'W' => Some(ClassMember::Word(ch == 'w')),
            's' | 'S' => Some(ClassMember::Space(ch == 's')),
            _ => None,
        }
    }

    /// The braces after `\p`. Unknown names are an early error.
    fn parse_property(&mut self) -> Option<UnicodeSet> {
        let length = self.chars.get(self.pos + 1..)?.iter().position(|c| *c == '}')?;
        let name: String = self.chars[self.pos + 1..self.pos + 1 + length].iter().collect();
        let set = (self.peek() == Some('{')).then(|| UnicodeSet::find(&name)).flatten();
        match set {
            Some(_) => self.pos += length + 2,
            None => self.invalid = Some("Invalid property name"),
        }
        set
    }

    fn parse_char_class(&mut self) -> Node {
        self.advance(); // skip [
        let negated = self.eat('^');
        let members = self.parse_class_members();
        Node::CharClass { members, negated }
    }

    fn parse_class_members(&mut self) -> Vec<ClassMember> {
        let mut members = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == ']' {
                self.advance();
                return members;
            }
            if self.flags.unicode_sets {
                if ch == '[' {
                    self.advance();
                    let negated = self.eat('^');
                    let nested = self.parse_class_members();
                    members.push(ClassMember::Nested(nested, negated));
                    continue;
                }
                if matches!(ch, '-' | '&') && self.chars.get(self.pos + 1) == Some(&ch) {
                    self.pos += 2;
                    // Operators of one kind associate to the left.
                    let mut right = Vec::new();
                    while !matches!(self.peek(), None | Some(']'))
                        && !(self.peek() == Some(ch) && self.chars.get(self.pos + 1) == Some(&ch))
                    {
                        self.parse_class_member(&mut right);
                    }
                    let left = core::mem::take(&mut members);
                    members.push(ClassMember::Combined(left, right, ch == '-'));
                    continue;
                }
            }
            self.parse_class_member(&mut members);
        }
        self.invalid = Some("Unterminated character class");
        members
    }

    fn parse_class_member(&mut self, members: &mut Vec<ClassMember>) {
        if self.flags.unicode_sets && self.eat('[') {
            let negated = self.eat('^');
            let nested = self.parse_class_members();
            members.push(ClassMember::Nested(nested, negated));
            return;
        }
        if let Some(shorthand) = self.peek_class_shorthand() {
            self.pos += 2;
            members.push(shorthand);
            return;
        }
        if self.flags.unicode && self.peek() == Some('\\') {
            if let Some(kind @ ('p' | 'P')) = self.chars.get(self.pos + 1).copied() {
                self.pos += 2;
                if let Some(set) = self.parse_property() {
                    members.push(ClassMember::Unicode(set, kind == 'p'));
                }
                return;
            }
        }
        let start = self.parse_class_char();
        let subtracts = self.flags.unicode_sets && self.chars.get(self.pos + 1) == Some(&'-');
        let end = if !subtracts && self.eat('-') {
            // In a non-Unicode pattern [a-\d] includes a literal hyphen.
            if matches!(self.peek(), None | Some(']')) || self.peek_class_shorthand().is_some() {
                members.push(ClassMember::Range('-', '-'));
                start
            } else {
                self.parse_class_char()
            }
        } else {
            start
        };
        members.push(ClassMember::Range(start, end));
        if self.flags.ignore_case {
            members.push(ClassMember::Range(to_lower(start), to_lower(end)));
            members.push(ClassMember::Range(to_upper(start), to_upper(end)));
        }
    }

    fn parse_class_char(&mut self) -> char {
        if self.eat('\\') {
            let ch = self.advance().unwrap_or('\\');
            match ch {
                'b' => '\u{0008}',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'f' => '\u{000C}',
                'v' => '\u{000B}',
                '0' => '\0',
                'x' => {
                    let h = self.advance().unwrap_or('0');
                    let l = self.advance().unwrap_or('0');
                    let val = hex_val(h) * 16 + hex_val(l);
                    crate::units::point_char(val).unwrap_or('\u{FFFD}')
                }
                'u' => {
                    if self.eat('{') {
                        let mut val = 0u32;
                        while let Some(d) = self.peek() {
                            if d == '}' {
                                self.advance();
                                break;
                            }
                            val = val * 16 + hex_val(d);
                            self.advance();
                        }
                        crate::units::point_char(val).unwrap_or('\u{FFFD}')
                    } else {
                        let mut val = 0u32;
                        for _ in 0..4 {
                            let d = self.advance().unwrap_or('0');
                            val = val * 16 + hex_val(d);
                        }
                        crate::units::point_char(val).unwrap_or('\u{FFFD}')
                    }
                }
                _ => ch,
            }
        } else {
            self.advance().unwrap_or('\0')
        }
    }

    fn parse_quantifier(&mut self, node: Node) -> Node {
        // Quantifiers don't apply to anchors
        match &node {
            Node::AnchorStart | Node::AnchorEnd | Node::WordBoundary | Node::NotWordBoundary => {
                return node
            }
            _ => {}
        }
        let (min, max) = match self.peek() {
            Some('*') => {
                self.advance();
                (0u32, None)
            }
            Some('+') => {
                self.advance();
                (1u32, None)
            }
            Some('?') => {
                self.advance();
                (0u32, Some(1u32))
            }
            Some('{') => {
                let saved = self.pos;
                self.advance();
                if let Some((mn, mx)) = self.parse_braces() {
                    (mn, mx)
                } else {
                    self.pos = saved;
                    return node;
                }
            }
            _ => return node,
        };
        let lazy = self.eat('?');
        Node::Quantifier {
            min,
            max,
            lazy,
            child: vec![node],
        }
    }

    fn parse_braces(&mut self) -> Option<(u32, Option<u32>)> {
        let mut n = 0u32;
        let mut has_digit = false;
        while let Some(d) = self.peek() {
            if d >= '0' && d <= '9' {
                n = n * 10 + (d as u32 - '0' as u32);
                self.advance();
                has_digit = true;
            } else {
                break;
            }
        }
        if !has_digit {
            return None;
        }

        if self.eat('}') {
            return Some((n, Some(n)));
        }
        if self.eat(',') {
            if self.eat('}') {
                return Some((n, None));
            }
            let mut m = 0u32;
            let mut has_m = false;
            while let Some(d) = self.peek() {
                if d >= '0' && d <= '9' {
                    m = m * 10 + (d as u32 - '0' as u32);
                    self.advance();
                    has_m = true;
                } else {
                    break;
                }
            }
            if has_m && self.eat('}') {
                return Some((n, Some(m)));
            }
        }
        None
    }
}

// ── Public API ──

impl Regex {
    /// Compile a regex pattern with flags.
    pub fn new(pattern: &str, flags_str: &str) -> Result<Self, String> {
        let flags = RegexFlags::from_str(flags_str);
        let mut parser = RegexParser::new(pattern, flags);
        let nodes = parser.parse();
        if let Some(message) = parser.invalid {
            return Err(alloc::format!("Invalid regular expression: /{pattern}/{flags_str}: {message}"));
        }
        Ok(Regex {
            start: Start::of(&nodes, flags),
            program: Program::new(&nodes, flags, &parser.named_groups),
            spare: Spare::default(),
            source: String::from(pattern),
            flags,
            group_count: parser.group_count,
            named_groups: parser.named_groups,
        })
    }

    /// Test if the pattern matches anywhere in the input string.
    pub fn test(&self, input: &str, start_index: usize) -> bool {
        self.exec(input, start_index).is_some()
    }

    /// Execute the regex against the input, returning the first match from `start_index`.
    pub fn exec(&self, input: &str, start_index: usize) -> Option<Match> {
        self.exec_on(&Subject::new(input.into(), self.flags.unicode), start_index)
    }

    /// `exec` on text that was taken apart before.
    pub fn exec_on(&self, subject: &Subject, start_index: usize) -> Option<Match> {
        let len = subject.len();
        let start_index = match &subject.offsets {
            // An index inside a pair starts at that pair.
            Some(map) if start_index <= map[len] => map.partition_point(|&at| at <= start_index) - 1,
            _ => start_index,
        };
        if start_index > len {
            return None;
        }
        let last = if self.flags.sticky { start_index } else { len };
        let mut found = None;
        self.search(subject, start_index, last, |start, end, groups| {
            found = Some(self.found(subject, start, end, groups));
            None
        });
        found
    }

    /// Look for matches that start between two places. `found` gets each of
    /// them, and tells where to go on.
    fn search(
        &self,
        subject: &Subject,
        from: usize,
        last: usize,
        found: impl FnMut(usize, usize, &mut dyn Iterator<Item = Option<(usize, usize)>>) -> Option<usize>,
    ) {
        match &subject.chars {
            Some(chars) => self.search_text(&chars[..], from, last, found),
            None => self.search_text(subject.text.as_bytes(), from, last, found),
        }
    }

    fn search_text<T: Text>(
        &self,
        text: T,
        from: usize,
        last: usize,
        mut found: impl FnMut(usize, usize, &mut dyn Iterator<Item = Option<(usize, usize)>>) -> Option<usize>,
    ) {
        let last = if self.start.anchored { last.min(from) } else { last };
        let mut at = from;
        let mut matcher = None;
        loop {
            // Most positions end here. That should not take a call.
            while at <= last && !self.start.fits(text, at) {
                at += 1;
            }
            if at > last {
                return;
            }
            let matcher = matcher.get_or_insert_with(|| {
                Matcher::new(&self.program, &self.spare, text, self.flags.ignore_case, self.group_count as usize + 1)
            });
            match matcher.match_at(at) {
                Some(end) => match found(at, end, &mut matcher.groups()) {
                    Some(next) => at = next,
                    None => return,
                },
                None if matcher.gave_up() => return,
                None => at += 1,
            }
        }
    }

    fn found(
        &self,
        subject: &Subject,
        start: usize,
        end: usize,
        groups: &mut dyn Iterator<Item = Option<(usize, usize)>>,
    ) -> Match {
        let mut all = Vec::with_capacity(self.group_count as usize + 1);
        all.push(Some((start, end)));
        if self.group_count > 0 {
            all.extend(groups);
        }
        let found = Match { start, end, groups: all, named_groups: self.named_groups.clone() };
        to_units(found, subject.offsets.as_deref())
    }

    /// Scan a split delimiter at each candidate position.
    pub(crate) fn split_matches(
        &self,
        subject: &Subject,
        mut emit: impl FnMut(usize, usize, &mut dyn Iterator<Item = Option<(usize, usize)>>) -> bool,
    ) {
        let Some(last) = subject.len().checked_sub(1) else { return };
        let mut previous = 0;
        self.search(subject, 0, last, |start, end, groups| {
            if end == previous {
                return Some(start + 1);
            }
            previous = end;
            emit(start, end, groups).then_some(end)
        });
    }

    /// Find all non-overlapping matches (for global flag).
    pub fn exec_all(&self, input: &str) -> Vec<Match> {
        self.all_in(&Subject::new(input.into(), self.flags.unicode))
    }

    /// `exec_all` on text that was taken apart before.
    pub(crate) fn all_in(&self, subject: &Subject) -> Vec<Match> {
        let mut results = Vec::new();
        self.search(subject, 0, subject.len(), |start, end, groups| {
            results.push(self.found(subject, start, end, groups));
            Some(if end == start { end + 1 } else { end })
        });
        results
    }
}

// ── Helpers ──

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

pub(crate) fn is_whitespace(c: char) -> bool {
    matches!(
        c,
        ' ' | '\t'..='\r' | '\u{00A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}'
            | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

fn to_lower(c: char) -> char {
    if c >= 'A' && c <= 'Z' {
        (c as u8 + 32) as char
    } else {
        c
    }
}

fn to_upper(c: char) -> char {
    if c >= 'a' && c <= 'z' {
        (c as u8 - 32) as char
    } else {
        c
    }
}

fn hex_val(c: char) -> u32 {
    match c {
        '0'..='9' => c as u32 - '0' as u32,
        'a'..='f' => c as u32 - 'a' as u32 + 10,
        'A'..='F' => c as u32 - 'A' as u32 + 10,
        _ => 0,
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn skipped_positions_never_hold_a_match() {
    let patterns = [
        "a", "^a", "^a|b", "(?:^a)b", "^", "$", "a*", "a*b", "(a|)c", "(?:a|b)+c", "[^a]", "\\W", "\\bb",
        "(?=b)", "(?=b)b", "(?!a)[ab]", "(?<=a)b", "(a)?\\1b", "(b)\\1", "é", "[é-ü]x", ".b", "a{0}b",
        "(?:a{2,3}|\\d)c", "(?<n>x)?\\k<n>b", "[\\s\\S]b", "\\S+$", "<|&#?\\w+;", "(^|\\s)b", "b??a",
    ];
    let inputs = ["", "a", "b", "aab", "ba\nab", "xx b", "éx aac", "1c &amp; <b>", "abcabc", "  \u{fc}x"];
    for pattern in patterns {
        for flags in ["", "i", "m", "s", "u", "y", "g"] {
            let fast = Regex::new(pattern, flags).unwrap();
            let mut plain = fast.clone();
            plain.start = Start { any: true, ..Start::default() };
            for input in inputs {
                let spans = |found: Vec<Match>| found.into_iter().map(|m| m.groups).collect::<Vec<_>>();
                assert_eq!(spans(fast.exec_all(input)), spans(plain.exec_all(input)), "/{pattern}/{flags} {input:?}");
                for start in 0..=input.chars().count() {
                    assert_eq!(
                        fast.exec(input, start).map(|m| m.groups),
                        plain.exec(input, start).map(|m| m.groups),
                        "/{pattern}/{flags} {input:?} from {start}"
                    );
                }
            }
        }
    }
}
