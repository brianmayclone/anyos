// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Layout into pages. [`Layout::update`] lays a document out and keeps the lines of
//! paragraphs that have not changed. The pages know where each letter is, so they
//! are drawn, clicked and searched without the document being laid out again.

mod builder;
mod find;
mod flow;
mod line;
mod measure;
mod page;
mod rules;
mod table;

pub use builder::{each_paragraph, shape};
pub use find::Caret;
pub use flow::MOST_PAGES;
pub use line::{Break, Broken, Content, Line, Piece};
pub use measure::{Face, Measure, Paper, Rect, Run, EM};
pub use page::{Address, CellArea, Item, Page};
pub use rules::{lines, Dash};
pub use table::edges;

use alloc::vec::Vec;

use crate::model::Document;

#[derive(Default)]
pub struct Layout {
    pub pages: Vec<Page>,
    known: builder::Cache,
}

impl Layout {
    pub fn new(document: &Document, measure: &mut dyn Measure) -> Self {
        let mut new = Self::default();
        new.update(document, measure);
        new
    }

    /// After a change of the text. Styles, lists and fonts need `reset` before.
    pub fn update(&mut self, document: &Document, measure: &mut dyn Measure) {
        let mut builder = builder::Builder::new(document, measure, core::mem::take(&mut self.known));
        let sections = flow::sections(&builder);
        if !self.pages.is_empty() {
            // Fields in the text show the last known number.
            builder.pages = Some(alloc::format!("{}", self.pages.len()));
        }
        let mut pages = flow::Flow::run(&mut builder, &sections);
        if builder.pages.as_deref() != Some(alloc::format!("{}", pages.len()).as_str()) {
            builder.pages = Some(alloc::format!("{}", pages.len()));
            pages = flow::Flow::run(&mut builder, &sections);
        }
        flow::finish(&mut builder, &sections, &mut pages);
        self.known = builder.new;
        self.pages = pages;
    }

    /// Forgets all lines.
    pub fn reset(&mut self) {
        self.known.clear();
    }
}
