// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Styles: named formatting that paragraphs and letters refer to.

use alloc::string::String;
use alloc::vec::Vec;

use crate::format::{Letters, Look, Para, Shape};

/// Parents that are followed. A circle in a file ends here.
const DEPTH: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StyleId(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StyleKind {
    #[default]
    Paragraph,
    Letters,
    Table,
    List,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    /// The name in the file, which never changes.
    pub key: String,
    /// The name that is shown.
    pub name: String,
    pub kind: StyleKind,
    pub parent: Option<StyleId>,
    /// The style of the paragraph after this one.
    pub next: Option<StyleId>,
    pub letters: Letters,
    pub para: Para,
    /// Listed for the user.
    pub shown: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Styles {
    /// Below all styles.
    pub letters: Letters,
    pub para: Para,
    pub list: Vec<Style>,
    /// For paragraphs that name none.
    pub usual: Option<StyleId>,
}

impl Styles {
    pub fn get(&self, id: StyleId) -> Option<&Style> {
        self.list.get(id.0 as usize)
    }

    pub fn by_key(&self, key: &str, kind: StyleKind) -> Option<StyleId> {
        self.list.iter().position(|s| s.kind == kind && s.key == key).map(|n| StyleId(n as u32))
    }

    pub fn by_name(&self, name: &str) -> Option<StyleId> {
        self.list.iter().position(|s| s.name.eq_ignore_ascii_case(name)).map(|n| StyleId(n as u32))
    }

    pub fn add(&mut self, style: Style) -> StyleId {
        self.list.push(style);
        StyleId(self.list.len() as u32 - 1)
    }

    /// The style and its parents, the farthest one first.
    fn line(&self, id: Option<StyleId>) -> impl Iterator<Item = &Style> {
        let mut found: Vec<&Style> = Vec::new();
        let mut next = id;
        while let Some(style) = next.and_then(|id| self.get(id)) {
            if found.len() == DEPTH {
                break;
            }
            found.push(style);
            next = style.parent;
        }
        found.into_iter().rev()
    }

    pub fn shape(&self, id: Option<StyleId>) -> Shape {
        let mut shape = Shape::default();
        shape.put(&self.para);
        self.line(id.or(self.usual)).for_each(|s| shape.put(&s.para));
        shape
    }

    /// Letters of a paragraph with this style.
    pub fn look(&self, id: Option<StyleId>) -> Look {
        let mut look = Look::default();
        look.put(&self.letters);
        self.line(id.or(self.usual)).for_each(|s| look.put(&s.letters));
        look
    }

    /// Lays a style for letters over the look of the paragraph.
    pub fn over(&self, look: &mut Look, id: Option<StyleId>) {
        self.line(id).for_each(|s| look.put(&s.letters));
    }

    /// Would `parent` make the style its own ancestor?
    pub fn circular(&self, id: StyleId, parent: StyleId) -> bool {
        let mut next = Some(parent);
        for _ in 0..=self.list.len() {
            match next {
                Some(at) if at == id => return true,
                Some(at) => next = self.get(at).and_then(|s| s.parent),
                None => return false,
            }
        }
        true
    }
}
