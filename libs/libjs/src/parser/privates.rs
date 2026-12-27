//! Private names, https://tc39.es/ecma262/#sec-private-names
//!
//! `#a` of a class and `#a` of the class it extends are different members of
//! the same object. Every class body therefore gets a number, and its names
//! carry it behind an `@`, which no name of a program contains.
use super::*;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU32, Ordering};

static CLASSES: AtomicU32 = AtomicU32::new(1);

/// The names of the classes around a place in the program, inner ones last.
/// Functions that are compiled later keep it, also on another thread.
#[derive(Clone, Default)]
pub(crate) struct Scope(Option<Arc<Vec<(Box<str>, u32)>>>);

impl Scope {
    /// A name nobody declared stays as it is, so using it fails.
    pub(super) fn resolve(&self, name: &str) -> String {
        match self.0.iter().flat_map(|names| names.iter().rev()).find(|(known, _)| **known == *name) {
            Some((_, class)) => format!("{name}@{class}").into(),
            None => name.into(),
        }
    }
}

/// The name as the program wrote it.
pub(crate) fn written(name: &str) -> &str {
    match name.split_once('@') {
        Some((written, _)) if written.starts_with('#') => written,
        _ => name,
    }
}

/// `text` with every private name in it as the program wrote it.
pub(crate) fn without_numbers(text: &str) -> alloc::string::String {
    let mut parts = text.split('#');
    let mut plain: alloc::string::String = parts.next().unwrap_or_default().into();
    for part in parts {
        plain.push('#');
        match part.split_once('@') {
            Some((name, rest)) if name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$') => {
                plain.push_str(name);
                plain.push_str(rest.trim_start_matches(|c: char| c.is_ascii_digit()));
            }
            _ => plain.push_str(part),
        }
    }
    plain
}

impl Parser {
    /// Take in the names that the class body starting here declares, also
    /// those further down. Returns the scope to restore after it.
    pub(super) fn enter_class(&mut self) -> Scope {
        let around = self.privates.clone();
        let Some(end) = self.find_matching_rbrace(self.pos) else { return around };
        let mut names: Vec<Box<str>> = Vec::new();
        let (mut at, mut brackets) = (self.pos + 1, 0usize);
        while at < end {
            match &self.tokens[at].kind {
                TokenKind::LBrace => at = self.find_matching_rbrace(at).unwrap_or(end),
                TokenKind::LParen | TokenKind::LBracket => brackets += 1,
                TokenKind::RParen | TokenKind::RBracket => brackets = brackets.saturating_sub(1),
                TokenKind::PrivateIdent(name)
                    if brackets == 0
                        && !matches!(self.tokens[at - 1].kind, TokenKind::Dot | TokenKind::QuestionDot)
                        && !matches!(self.tokens[at + 1].kind, TokenKind::In)
                        && !names.iter().any(|known| **known == **name) => names.push((&**name).into()),
                _ => {}
            }
            at += 1;
        }
        if !names.is_empty() {
            let class = CLASSES.fetch_add(1, Ordering::Relaxed);
            let mut all = around.0.as_deref().cloned().unwrap_or_default();
            all.extend(names.into_iter().map(|name| (name, class)));
            self.privates = Scope(Some(Arc::new(all)));
        }
        around
    }
}
