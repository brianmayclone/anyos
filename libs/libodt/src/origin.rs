// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The file that a document came from.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use libdocument::{About, Colour, Letters, Length, ListShape, PageSetup, Columns, NumberKind, Para, Style};
use libopc::Package;

/// What was read, together with how the file wrote it. As long as the first is
/// unchanged, the second goes back to the file.
pub(crate) struct Known<T> {
    pub value: T,
    pub xml: String,
}

/// What a page layout says about pages.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Layout {
    pub page: PageSetup,
    pub columns: Columns,
    pub number_kind: NumberKind,
}

pub(crate) struct Master {
    pub layout: String,
    /// The name that is shown, if it is another one
    pub title: Option<String>,
    /// The whole element, for a page style that the text does not use
    pub xml: String,
}

/// Keeps the file for [`crate::write`]. It belongs to the document that was read with it,
/// as that one refers to it by names and numbers, and stays with it after saving.
pub struct Origin {
    pub(crate) package: Package,
    /// By family and name
    pub(crate) styles: BTreeMap<(String, String), Known<Style>>,
    pub(crate) defaults: Option<Known<(Letters, Para)>>,
    /// Common styles that have no meaning here
    pub(crate) others: Vec<String>,
    /// Fonts by their name
    pub(crate) fonts: BTreeMap<String, String>,
    /// By the number in `Lists::shapes`: name, whether it is a common style, shape
    pub(crate) shapes: Vec<(String, bool, Known<ListShape>)>,
    /// The list that numbers headings
    pub(crate) outline: Option<usize>,
    /// Automatic styles of `styles.xml` and of `content.xml`, by family and name
    pub(crate) automatic: [BTreeMap<(String, String), String>; 2],
    pub(crate) layouts: BTreeMap<String, Known<Layout>>,
    pub(crate) masters: BTreeMap<String, Master>,
    /// What stands beside the page styles
    pub(crate) others_of_masters: Vec<String>,
    /// Scripts and declarations before the text
    pub(crate) before: Vec<String>,
    /// Columns by the automatic style of a part of the text
    pub(crate) columns: BTreeMap<String, Columns>,
    pub(crate) about: Known<About>,
    pub(crate) gaps_collapse: bool,
    pub(crate) tabs_from_indent: bool,
    pub(crate) tab: Length,
    pub(crate) ground: Colour,
}

impl Origin {
    /// The colour of the paper stands in the page layouts.
    pub(crate) fn ground_is(&self, colour: Colour) -> bool {
        self.ground == colour
    }

    /// The file has macros. They stay in it and need no other name for the file.
    pub fn has_macros(&self) -> bool {
        self.package.names().any(|name| name.starts_with("Basic/") || name.starts_with("Scripts/"))
    }
}
