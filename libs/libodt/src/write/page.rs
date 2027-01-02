// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Page styles: which part of the text has which one, and the styles themselves.

use super::props::{self, Attrs};
use super::{body, Out};
use crate::kept::Mark;
use crate::origin::Layout;
use crate::value::{to_colour, to_length, to_number_kind};
use crate::Origin;
use alloc::{format, rc::Rc, string::String, string::ToString, vec::Vec};
use libdocument::{Block, Columns, Section, SectionStart};
use libopc::xml::Writer;

/// How one part of the text is written
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// The page style that begins here
    pub master: Option<String>,
    pub number: Option<i32>,
    /// The part stands in a `text:section` with these columns
    pub columns: Option<Columns>,
    /// The style of these columns in the old file
    pub old: Option<String>,
    /// The next part goes on below, so all columns end at the same height
    pub balanced: bool,
    pub new_column: bool,
    /// Nothing stands before it in the document
    pub first: bool,
}

/// Stories of the header or footer: usual, first and even pages
type Stories = [Option<usize>; 3];

#[derive(Clone, PartialEq)]
struct Look {
    layout: Layout,
    headers: Stories,
    footers: Stories,
}

pub struct Master {
    name: String,
    /// The page style of the old file that this one was
    old: Option<String>,
    look: Look,
}

/// The parts of the text in their order.
pub fn sections(out: &Out) -> Vec<Rc<Section>> {
    let ends = out.doc.body.iter().filter_map(|block| if let Block::Paragraph(one) = block { one.section.clone() } else { None });
    ends.chain([out.doc.section.clone()]).collect()
}

fn continues(section: &Section) -> bool {
    matches!(section.start, SectionStart::Continuous | SectionStart::NewColumn)
}

pub fn plan(out: &mut Out) -> Vec<Plan> {
    let sections = sections(out);
    let mut plans = Vec::new();
    let (mut headers, mut footers) = (Stories::default(), Stories::default());
    let mut at = 0;
    while at < sections.len() {
        let first = &sections[at];
        // All parts that share pages with this one
        let end = (at + 1..sections.len()).find(|n| !continues(&sections[*n])).unwrap_or(sections.len());
        let group = &sections[at..end];
        let same = group.iter().all(|section| section.columns == first.columns) && !(at == 0 && first.start == SectionStart::Continuous);
        let columns = if same { first.columns } else { Columns::default() };
        for (number, section) in group.iter().enumerate() {
            inherit(&mut headers, &section.headers);
            inherit(&mut footers, &section.footers);
            let mut plan = Plan { columns: Some(section.columns).filter(|own| !same && own.count > 1), ..Default::default() };
            plan.balanced = number + 1 < group.len();
            if let Some(Mark::Rest(attrs, _)) = section.kept.as_deref().and_then(Mark::of) {
                plan.old = attrs.into_iter().find(|(name, _)| name == "section").map(|(_, name)| name);
            }
            if number == 0 {
                let layout = Layout { page: section.page.clone(), columns, number_kind: section.number_kind };
                let look = Look { layout, headers: shown(out, headers, section), footers: shown(out, footers, section) };
                let name = master(out, look, section);
                plan.number = section.number;
                // The text begins with the usual pages by itself.
                plan.master = Some(name).filter(|name| at > 0 || name != "Standard" || plan.number.is_some());
            } else {
                plan.new_column = section.start == SectionStart::NewColumn;
            }
            plans.push(plan);
        }
        at = end;
    }
    plans
}

fn inherit(stories: &mut Stories, own: &libdocument::Margins) {
    for (story, own) in stories.iter_mut().zip([own.usual, own.first, own.even]) {
        *story = own.or(*story);
    }
}

/// Only the stories that this part of the text shows.
fn shown(out: &Out, stories: Stories, section: &Section) -> Stories {
    let [usual, first, even] = stories;
    [usual, first.filter(|_| section.first_differs), even.filter(|_| out.doc.even_differs)]
}

fn master(out: &mut Out, look: Look, section: &Section) -> String {
    let old = match section.kept.as_deref().and_then(Mark::of) {
        Some(Mark::Rest(attrs, _)) => attrs.into_iter().find(|(name, _)| name == "page").map(|(_, name)| name),
        _ => None,
    };
    let old = old.filter(|name| out.origin.is_some_and(|o| o.masters.contains_key(name)));
    if let Some(known) = out.masters.iter().find(|known| known.look == look && (known.old == old || old.is_none())) {
        return known.name.clone();
    }
    let taken = |name: &String| out.masters.iter().any(|known| known.name == *name);
    let strange = |name: &String| out.origin.is_some_and(|o| o.masters.contains_key(name) && !is_own(o, name)) || taken(name);
    let name = old.clone().filter(|name| !taken(name)).unwrap_or_else(|| {
        let first = Some(String::from("Standard")).filter(|name| !strange(name));
        first.unwrap_or_else(|| (2..).map(|n| format!("anyPage{n}")).find(|name| !strange(name)).unwrap_or_default())
    });
    out.masters.push(Master { name: name.clone(), old, look });
    name
}

/// A page style that was made here when the document was saved before, and that no other
/// one names. Such names are used again, or each time that it is saved adds one more.
fn is_own(origin: &Origin, name: &str) -> bool {
    let number = name.strip_prefix("anyPage").is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()));
    number && !origin.masters.values().any(|master| master.xml.contains(&format!("next-style-name=\"{name}\"")))
}

/// Whether a header has anything in it.
fn is_there(out: &Out, stories: &Stories) -> bool {
    stories.iter().flatten().any(|story| out.doc.stories.get(*story).is_some_and(|story| !story.blocks.is_empty()))
}

/// Page layouts for the automatic styles, and the page styles.
pub fn write(out: &mut Out) -> (String, String) {
    let masters = core::mem::take(&mut out.masters);
    let mut layouts = String::new();
    let mut written: Vec<String> = Vec::new();
    let mut pages = String::new();
    let origin = out.origin;
    for raw in origin.iter().flat_map(|o| &o.others_of_masters) {
        pages += raw;
        out.need(raw, 0);
    }
    for (number, master) in masters.iter().enumerate() {
        let known = out.origin.and_then(|o| {
            let name = &o.masters.get(master.old.as_ref()?)?.layout;
            let known = o.layouts.get(name).filter(|known| known.value == master.look.layout && o.ground_is(out.doc.ground))?;
            Some((name.clone(), known.xml.clone()))
        });
        let (layout, xml) = known.unwrap_or_else(|| {
            let name = format!("anyPage{}", number + 1);
            let name = if out.origin.is_some_and(|o| o.layouts.contains_key(&name)) { format!("{name}_new") } else { name };
            let xml = layout_xml(out, &name, &master.look);
            (name, xml)
        });
        if !written.contains(&layout) {
            layouts += &xml;
            out.need(&xml, 0);
            written.push(layout.clone());
        }
        pages += &out.piece(|out, xml| page(out, xml, master, &layout));
    }
    // Page styles that the text does not use belong to the user as well.
    if let Some(origin) = origin {
        for (name, old) in &origin.masters {
            if masters.iter().any(|master| master.name == *name) || is_own(origin, name) {
                continue;
            }
            pages += &old.xml;
            out.need(&old.xml, 0);
            if let Some(known) = origin.layouts.get(&old.layout).filter(|_| !written.contains(&old.layout)) {
                layouts += &known.xml;
                written.push(old.layout.clone());
            }
        }
    }
    (layouts, pages)
}

fn page(out: &mut Out, xml: &mut Writer, master: &Master, layout: &str) {
    xml.start("style:master-page");
    xml.attr("style:name", &master.name);
    if let Some(title) = out.origin.and_then(|o| o.masters.get(&master.name)?.title.as_ref()) {
        xml.attr("style:display-name", title);
    }
    xml.attr("style:page-layout-name", layout);
    for (kind, stories) in [("header", &master.look.headers), ("footer", &master.look.footers)] {
        if !is_there(out, stories) {
            continue;
        }
        let [usual, first, even] = *stories;
        // The usual one has to be there if one of the others is.
        let others = [("-left", even.filter(|even| Some(*even) != usual)), ("-first", first)];
        for (end, story) in [("", usual)].into_iter().chain(others) {
            if story.is_none() && !end.is_empty() {
                continue;
            }
            xml.start(&format!("style:{kind}{end}"));
            let doc = out.doc;
            if let Some(story) = story.and_then(|story| doc.stories.get(story)) {
                body::story(out, xml, &story.blocks);
            }
            xml.end();
        }
    }
    xml.end();
}

pub fn columns(xml: &mut Writer, columns: &Columns) {
    xml.start("style:columns");
    xml.attr("fo:column-count", &columns.count.max(1).to_string());
    xml.attr("fo:column-gap", &to_length(columns.gap));
    if columns.line {
        xml.empty("style:column-sep", &[("style:width", "0.018cm"), ("style:color", "#000000"), ("style:height", "100%"), ("style:style", "solid")]);
    }
    xml.end();
}

fn layout_xml(out: &mut Out, name: &str, look: &Look) -> String {
    let page = &look.layout.page;
    let there = [is_there(out, &look.headers), is_there(out, &look.footers)];
    let edges = [(there[0], page.header, page.top), (there[1], page.footer, page.bottom)];
    let [top, bottom] = edges.map(|(there, edge, text)| if there { edge.min(text) } else { text });
    let mut attrs: Attrs = [
        ("fo:page-width", page.width), ("fo:page-height", page.height), ("fo:margin-top", top), ("fo:margin-bottom", bottom),
        ("fo:margin-left", page.left), ("fo:margin-right", page.right),
    ].map(|(name, length)| (name, to_length(length))).to_vec();
    attrs.push(("style:print-orientation", if page.width > page.height { "landscape" } else { "portrait" }.into()));
    attrs.push(("style:num-format", to_number_kind(look.layout.number_kind).into()));
    if page.gutter > 0 {
        attrs.push(("loext:margin-gutter", to_length(page.gutter)));
    }
    if !page.borders.is_none() {
        props::borders(&mut attrs, &page.borders);
    }
    if out.doc.ground != libdocument::Colour::Auto {
        attrs.push(("fo:background-color", to_colour(out.doc.ground)));
    }
    let look_columns = look.layout.columns;
    out.piece(|_, xml| {
        xml.start("style:page-layout");
        xml.attr("style:name", name);
        xml.start("style:page-layout-properties");
        attrs.iter().for_each(|(name, value)| xml.attr(name, value));
        if look_columns.count > 1 {
            columns(xml, &look_columns);
        }
        xml.end();
        for (kind, margin, (there, edge, text)) in [("header", "fo:margin-bottom", edges[0]), ("footer", "fo:margin-top", edges[1])] {
            xml.start(&format!("style:{kind}-style"));
            if there {
                let height = to_length((text - edge).max(0));
                xml.empty("style:header-footer-properties", &[("fo:min-height", &height), (margin, "0cm"), ("style:dynamic-spacing", "true")]);
            }
            xml.end();
        }
        xml.end();
    })
}
