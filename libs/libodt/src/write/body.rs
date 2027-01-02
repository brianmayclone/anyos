// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The text.

use super::page::{columns, Plan};
use super::props::{self, Break};
use super::{frame, mark, table, Out};
use crate::kept::{end_tag, start_tag, Mark};
use crate::NAMES;
use alloc::{collections::BTreeMap, format, rc::Rc, string::String, string::ToString, vec::Vec};
use libdocument::list::LEVELS;
use libdocument::text::{LINE_BREAK, OBJECT};
use libdocument::{Block, Field, FieldKind, Item, Letters, NoteKind, Object, Paragraph, Span, StyleId};
use libopc::xml::{Reader, Writer};

/// The whole text, each part of it with its pages.
pub fn text(out: &mut Out, xml: &mut Writer, plans: &[Plan]) {
    let body = &out.doc.body;
    let mut rest = &body[..];
    let whole = whole(body, plans);
    let (mut open, mut at) = (Vec::new(), 0);
    for plan in plans {
        let end = rest.iter().position(|block| matches!(block, Block::Paragraph(one) if one.section.is_some()));
        let (own, next) = rest.split_at(end.map_or(rest.len(), |end| end + 1));
        rest = next;
        out.begins = Plan { first: at == 0, ..plan.clone() };
        if let Some(own_columns) = &plan.columns {
            let (attrs, sources) = plan.old.as_deref().map(parts).unwrap_or_default();
            let value = |name: &str| attrs.iter().find(|(own, _)| own == name).map(|(_, value)| value);
            let old = value("text:style-name").filter(|name| out.origin.is_some_and(|o| o.columns.get(*name) == Some(own_columns)));
            let style = match old {
                Some(name) => {
                    out.need_name(name, 1);
                    name.clone()
                }
                None => {
                    let content = out.piece(|_, xml| {
                        xml.start("style:section-properties");
                        xml.attr("text:dont-balance-text-columns", if plan.balanced { "false" } else { "true" });
                        columns(xml, own_columns);
                        xml.end();
                    });
                    out.automatic("section", "Columns", "", &content)
                }
            };
            // A part that the user has divided gets a new name for its second half.
            let mut name = value("text:name").cloned().filter(|name| !out.section_names.contains(name));
            while name.is_none() {
                out.sections += 1;
                name = Some(format!("anySection{}", out.sections)).filter(|name| !out.section_names.contains(name));
            }
            let name = name.unwrap_or_default();
            xml.start("text:section");
            xml.attr("text:style-name", &style);
            xml.attr("text:name", &name);
            out.section_names.insert(name);
            for (name, value) in attrs.iter().filter(|(name, _)| !matches!(&**name, "text:style-name" | "text:name" | "xml:id")) {
                xml.attr(name, value);
            }
            xml.raw(sources);
            blocks(out, xml, own, &whole[at..at + own.len()], &mut open);
            xml.end();
        } else {
            blocks(out, xml, own, &whole[at..at + own.len()], &mut open);
        }
        at += own.len();
    }
}

/// Attributes of a start tag, and what stands behind it.
fn parts(head: &str) -> (Vec<(String, String)>, &str) {
    let Some(start) = start_tag(head) else { return Default::default() };
    let xml = format!("{start}{}", end_tag(start));
    let mut attrs = Vec::new();
    if let Ok(tag) = Reader::new(&xml, NAMES).root() {
        let known = tag.attrs.iter().filter(|attr| matches!(attr.key.0, "text" | "xml" | "xlink"));
        attrs = known.map(|attr| (format!("{}:{}", attr.key.0, attr.key.1), attr.value.to_string())).collect();
    }
    (attrs, &head[start.len()..])
}

/// Text outside of the body. There is always a paragraph in it.
pub fn story(out: &mut Out, xml: &mut Writer, list: &[Block]) {
    let begins = core::mem::take(&mut out.begins);
    blocks(out, xml, list, &whole(list, &[]), &mut Vec::new());
    if list.is_empty() {
        xml.empty("text:p", &[]);
    }
    out.begins = begins;
}

/// Which starts and ends of kept elements belong together. The user may have taken
/// away one of the two. A part with columns is an element of its own, so both have to
/// stand in it, or both outside of all such parts.
fn whole(list: &[Block], plans: &[Plan]) -> Vec<bool> {
    let (mut plan, mut within) = (0, Vec::with_capacity(list.len()));
    for block in list {
        within.push(plans.get(plan).and_then(|own| own.columns.map(|_| plan)));
        plan += usize::from(!plans.is_empty() && matches!(block, Block::Paragraph(one) if one.section.is_some()));
    }
    let mut whole = alloc::vec![false; list.len()];
    let mut open = Vec::new();
    for (number, block) in list.iter().enumerate() {
        let Block::Kept(kept) = block else { continue };
        match mark(kept) {
            Some(Mark::Open(_)) => open.push(number),
            Some(Mark::Close) => {
                if let Some(start) = open.pop().filter(|start| within[*start] == within[number]) {
                    (whole[start], whole[number]) = (true, true);
                }
            }
            _ => {}
        }
    }
    whole
}

/// A paragraph that only ends a part of the text after a table
fn is_glue(one: &Paragraph) -> bool {
    matches!(one.objects(), [Object::Kept(kept)] if one.text().chars().count() == 1 && mark(kept) == Some(Mark::Xml(String::new())))
}

/// `ends` are the ends of the kept elements that are open.
fn blocks(out: &mut Out, xml: &mut Writer, list: &[Block], whole: &[bool], ends: &mut Vec<String>) {
    let mut open = OpenList::default();
    for (number, block) in list.iter().enumerate() {
        match block {
            Block::Paragraph(one) if is_glue(one) => {}
            Block::Paragraph(one) => {
                let item = item(out, one);
                let heading = outline(out, one).is_some_and(|level| item.is_some_and(|item| item.level == level));
                let own = item.filter(|item| !(heading && out.origin.is_some_and(|o| o.outline == Some(item.list))));
                match own {
                    Some(item) => open.item(out, xml, item),
                    None => open.close(xml),
                }
                paragraph(out, xml, one, item);
            }
            Block::Table(one) => {
                open.close(xml);
                table::write(out, xml, one);
            }
            Block::Kept(kept) => {
                open.close(xml);
                match mark(kept) {
                    Some(Mark::Xml(raw)) => out.raw(xml, &raw),
                    Some(Mark::Open(start)) if whole[number] => {
                        let end = end_tag(&start);
                        xml.raw(&start);
                        out.need(&format!("{start}{end}"), out.part);
                        if !start.starts_with("<text:section") {
                            xml.raw("<text:index-body>");
                            ends.push(format!("</text:index-body>{end}"));
                        } else {
                            ends.push(end);
                        }
                    }
                    Some(Mark::Close) if whole[number] => {
                        if let Some(end) = ends.pop() {
                            xml.raw(&end);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    open.close(xml);
}

fn item(out: &Out, one: &Paragraph) -> Option<Item> {
    let item = one.own.item.unwrap_or_else(|| out.doc.styles.shape(one.style).item);
    item.filter(|item| out.doc.lists.level(*item).is_some())
}

/// The level of a heading.
fn outline(out: &Out, one: &Paragraph) -> Option<u8> {
    let level = one.own.outline.unwrap_or_else(|| out.doc.styles.shape(one.style).outline);
    (level < 9).then_some(level)
}

/// The `text:list` elements around the place that is being written
#[derive(Default)]
struct OpenList {
    list: Option<usize>,
    depth: usize,
}

impl OpenList {
    fn close(&mut self, xml: &mut Writer) {
        (0..2 * self.depth).for_each(|_| xml.end());
        *self = Self::default();
    }

    /// Begins an item. Its paragraph comes next.
    fn item(&mut self, out: &mut Out, xml: &mut Writer, item: Item) {
        let level = usize::from(item.level);
        let list = &out.doc.lists.lists[item.list];
        if self.list != Some(item.list) {
            self.close(xml);
        }
        while self.depth > level + 1 {
            xml.end();
            xml.end();
            self.depth -= 1;
        }
        let mut goes_on = false;
        if self.depth == level + 1 {
            xml.end();
            xml.start("text:list-item");
        }
        while self.depth <= level {
            xml.start("text:list");
            if self.depth == 0 {
                let own = out.list_ids.get(&item.list).cloned();
                let new = own.is_none();
                let before = own.or_else(|| {
                    // Lists of one kind go on counting for each other, unless they say otherwise.
                    let other = out.last_lists.get(&list.shape).filter(|_| list.starts.iter().any(Option::is_none))?;
                    out.list_ids.get(other).cloned()
                });
                out.lists += 1;
                let id = format!("anyList{}", out.lists);
                xml.attr("xml:id", &id);
                if let Some(before) = &before {
                    xml.attr("text:continue-list", before);
                }
                goes_on = new && before.is_some();
                xml.attr("text:style-name", &out.list_names[list.shape]);
                out.list_ids.insert(item.list, id);
                out.last_lists.insert(list.shape, item.list);
                let part = out.part;
                out.pools[part].shapes.insert(list.shape);
            }
            xml.start("text:list-item");
            self.depth += 1;
        }
        self.list = Some(item.list);
        if level < LEVELS && out.begun.insert((item.list, level)) {
            let usual = out.doc.lists.level(item).map_or(1, |level| level.start);
            if let Some(start) = list.starts[level].filter(|start| goes_on || *start != usual) {
                xml.attr("text:start-value", &start.to_string());
            }
        }
    }
}

/// One paragraph of the document. A break in it makes several of the file.
fn paragraph(out: &mut Out, xml: &mut Writer, one: &Paragraph, item: Option<Item>) {
    let begins = core::mem::take(&mut out.begins);
    let mut before = if begins.new_column { Break::Column } else { Break::None };
    let breaks = one.objects().iter().any(|object| matches!(object, Object::PageBreak | Object::ColumnBreak));
    if !breaks {
        piece(out, xml, one, item, before, &begins);
        return;
    }
    // Where a page begins anyway, a break at the start leaves that page empty.
    let begins_page = begins.first || begins.master.is_some() || begins.new_column || out.doc.styles.shape(one.style).page_before || one.own.page_before == Some(true);
    let mut begins = Some(begins);
    let (mut start, mut objects) = (0, one.objects().iter());
    for (at, letter) in one.text().match_indices(OBJECT) {
        let next = match objects.next() {
            Some(Object::PageBreak) => Break::Page,
            Some(Object::ColumnBreak) => Break::Column,
            _ => continue,
        };
        // At the start it is a property of the paragraph itself.
        if at == 0 && begins_page {
            let mut empty = Paragraph::default();
            empty.own.page_before = one.own.page_before;
            piece(out, xml, &empty, None, before, &begins.take().unwrap_or_default());
        } else if at > 0 {
            piece(out, xml, &one.slice(start..at), item, before, &begins.take().unwrap_or_default());
        }
        (before, start) = (next, at + letter.len());
    }
    piece(out, xml, &one.slice(start..one.text().len()), item, before, &begins.take().unwrap_or_default());
}

fn piece(out: &mut Out, xml: &mut Writer, one: &Paragraph, item: Option<Item>, before: Break, begins: &Plan) {
    let level = outline(out, one);
    let below = paragraph_letters(out, one);
    let style = paragraph_style(out, one, &below, item, before, begins);
    xml.start(if level.is_some() { "text:h" } else { "text:p" });
    if let Some(style) = style {
        xml.attr("text:style-name", &style);
    }
    if let Some(level) = level {
        xml.attr("text:outline-level", &(level + 1).to_string());
        if item.is_none() && out.origin.is_some_and(|o| o.outline.is_some()) {
            xml.attr("text:is-list-header", "true");
        }
    }
    let mut space = true;
    let mut objects = one.objects().iter();
    for (range, span) in one.runs() {
        run(out, xml, &one.text()[range], span, &below, &mut objects, &mut space);
    }
    xml.end();
}

/// Objects that show nothing and have no formatting
fn is_mark(object: &Object) -> bool {
    match object {
        Object::BookmarkStart(_) | Object::BookmarkEnd(_) => true,
        Object::Kept(kept) => kept.label.is_empty(),
        _ => false,
    }
}

/// Formatting of the whole paragraph: that of its end, where no letter would be
/// changed by it.
fn paragraph_letters(out: &Out, one: &Paragraph) -> Letters {
    let mut letters = one.mark.clone();
    let mut objects = one.objects().iter();
    for (range, span) in one.runs() {
        if letters.is_empty() {
            break;
        }
        let text = &one.text()[range];
        let own: Vec<&Object> = objects.by_ref().take(text.matches(OBJECT).count()).collect();
        if own.iter().all(|object| is_mark(object)) && text.chars().all(|c| c == OBJECT) {
            continue;
        }
        props::keep_set(&mut letters, &span.own, &set_by(out, span.style));
    }
    letters
}

fn set_by(out: &Out, id: Option<StyleId>) -> Letters {
    let mut all = Letters::default();
    let mut next = id;
    for _ in 0..24 {
        let Some(style) = next.and_then(|id| out.doc.styles.get(id)) else { break };
        let mut letters = style.letters.clone();
        letters.put(&all);
        all = letters;
        next = style.parent;
    }
    all
}

pub fn attribute(name: &str, value: &str) -> String {
    let mut xml = Writer::fragment();
    xml.empty("a", &[(name, value)]);
    let all = String::from_utf8(xml.finish()).unwrap_or_default();
    all.trim_start_matches("<a").trim_end_matches("/>").into()
}

fn paragraph_style(out: &mut Out, one: &Paragraph, letters: &Letters, item: Option<Item>, before: Break, begins: &Plan) -> Option<String> {
    let usual = if out.origin.is_none() { out.doc.styles.usual } else { None };
    let parent = one.style.or(usual).and_then(|id| out.style_names.get(id.0 as usize)).cloned();
    let list_left = item.and_then(|item| out.doc.lists.level(item)).map(|level| level.left);
    let left = one.own.left.or(list_left).unwrap_or_else(|| out.doc.styles.shape(one.style).left);
    let mut own = one.own.clone();
    if begins.master.is_some() {
        own.page_before = None;
    }
    let content = out.piece(|out, xml| {
        props::para(xml, &own, out.tabs_from_indent.then_some(left), before, begins.number);
        out.use_font(letters);
        props::element(xml, "style:text-properties", &props::letters(letters));
    });
    if content.is_empty() && begins.master.is_none() {
        return parent;
    }
    let mut head = parent.map(|name| attribute("style:parent-style-name", &name)).unwrap_or_default();
    if let Some(name) = &begins.master {
        head += &attribute("style:master-page-name", name);
    }
    Some(out.automatic("paragraph", "P", &head, &content))
}

fn run<'a>(
    out: &mut Out, xml: &mut Writer, text: &str, span: &Span, below: &Letters, objects: &mut impl Iterator<Item = &'a Object>, space: &mut bool,
) {
    let parent = span.style.and_then(|id| out.style_names.get(id.0 as usize)).cloned();
    let mut own = (*span.own).clone();
    props::drop_same(&mut own, below, &set_by(out, span.style));
    out.use_font(&own);
    let content = out.piece(|_, xml| props::element(xml, "style:text-properties", &props::letters(&own)));
    let style = if content.is_empty() {
        parent.clone()
    } else {
        let head = parent.as_ref().map(|name| attribute("style:parent-style-name", name)).unwrap_or_default();
        Some(out.automatic("text", "T", &head, &content))
    };
    let link = span.link.as_ref();
    if let Some(address) = link {
        xml.start("text:a");
        xml.attr("xlink:type", "simple");
        xml.attr("xlink:href", address);
        // Without a name programs would take their usual style for links.
        for name in ["text:style-name", "text:visited-style-name"] {
            xml.attr(name, parent.as_deref().unwrap_or(""));
        }
    }
    let spanned = style.as_ref().filter(|_| link.is_none() || !content.is_empty());
    if let Some(style) = spanned {
        xml.start("text:span");
        xml.attr("text:style-name", style);
    }
    for piece in text.split_inclusive(OBJECT) {
        let words = piece.strip_suffix(OBJECT);
        say(xml, words.unwrap_or(piece), space);
        if words.is_some() {
            if let Some(object) = objects.next() {
                object_in(out, xml, object, space);
            }
        }
    }
    if spanned.is_some() {
        xml.end();
    }
    if link.is_some() {
        xml.end();
    }
}

/// Text, with more than one space, tabs and new lines as elements.
fn say(xml: &mut Writer, words: &str, space: &mut bool) {
    let mut plain = String::new();
    let mut letters = words.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter == ' ' && *space {
            let mut count = 1;
            while letters.next_if_eq(&' ').is_some() {
                count += 1;
            }
            xml.text(&core::mem::take(&mut plain));
            xml.start("text:s");
            if count > 1 {
                xml.attr("text:c", &format!("{count}"));
            }
            xml.end();
            *space = false;
            continue;
        }
        if matches!(letter, '\t' | LINE_BREAK) {
            xml.text(&core::mem::take(&mut plain));
            xml.empty(if letter == '\t' { "text:tab" } else { "text:line-break" }, &[]);
            *space = letter == LINE_BREAK;
            continue;
        }
        plain.push(letter);
        *space = letter == ' ';
    }
    if !plain.is_empty() {
        xml.text(&plain);
    }
}

fn field(out: &mut Out, xml: &mut Writer, Field { kind, shown }: &Field) {
    match kind {
        FieldKind::PageNumber => {
            xml.start("text:page-number");
            xml.attr("text:select-page", "current");
        }
        FieldKind::PageCount => xml.start("text:page-count"),
        FieldKind::Date(pattern) => {
            let style = date_style(out, pattern);
            xml.start("text:date");
            if let Some(style) = style {
                xml.attr("style:data-style-name", &style);
            }
        }
        FieldKind::PageOf(name) | FieldKind::TextOf(name) => {
            xml.start("text:bookmark-ref");
            xml.attr("text:reference-format", if let FieldKind::PageOf(_) = kind { "page" } else { "text" });
            xml.attr("text:ref-name", name);
        }
        FieldKind::Other(raw) if raw.starts_with('<') => return out.raw(xml, raw),
        // A field of another format: its last text stays.
        FieldKind::Other(_) => return say(xml, shown, &mut false),
    }
    xml.text(shown);
    xml.end();
}

/// The style of a date with this pattern, such as "dd.MM.yyyy".
fn date_style(out: &mut Out, pattern: &str) -> Option<String> {
    if pattern.is_empty() {
        return None;
    }
    let content = out.piece(|_, xml| {
        let mut rest = pattern;
        while let Some(letter) = rest.chars().next() {
            let count = rest.chars().take_while(|c| *c == letter).count();
            let long: &[(&str, &str)] = &[("number:style", "long")];
            let some = |long_from: usize| if count >= long_from { long } else { &[] };
            let mut used = count * letter.len_utf8();
            match letter {
                'd' | 'D' if count > 2 => xml.empty("number:day-of-week", some(4)),
                'd' | 'D' => xml.empty("number:day", some(2)),
                'M' if count > 2 => {
                    let long: &[(&str, &str)] = if count > 3 { &[("number:style", "long"), ("number:textual", "true")] } else { &[("number:textual", "true")] };
                    xml.empty("number:month", long);
                }
                'M' => xml.empty("number:month", some(2)),
                'y' | 'Y' => xml.empty("number:year", some(3)),
                'H' | 'h' => xml.empty("number:hours", some(2)),
                'm' => xml.empty("number:minutes", some(2)),
                's' => xml.empty("number:seconds", some(2)),
                'A' | 'a' if rest.get(..5).is_some_and(|word| word.eq_ignore_ascii_case("AM/PM")) => {
                    used = 5;
                    xml.empty("number:am-pm", &[]);
                }
                _ => {
                    let quoted = rest.strip_prefix('\'').and_then(|inner| inner.split_once('\'')).map(|(text, _)| text);
                    let end = rest.find(|c| matches!(c, 'd' | 'D' | 'M' | 'y' | 'Y' | 'H' | 'h' | 'm' | 's' | 'A' | 'a' | '\'')).unwrap_or(rest.len());
                    let text = quoted.unwrap_or(&rest[..end.max(letter.len_utf8())]);
                    used = text.len() + if quoted.is_some() { 2 } else { 0 };
                    xml.start("number:text");
                    xml.text(text);
                    xml.end();
                }
            }
            rest = &rest[used..];
        }
    });
    Some(out.automatic_of("number:date-style", "Date", format!(">{content}")))
}

fn object_in(out: &mut Out, xml: &mut Writer, object: &Object, space: &mut bool) {
    *space &= is_mark(object) || matches!(object, Object::Note { kind: NoteKind::Comment, .. });
    match object {
        Object::Picture(picture) => frame::picture(out, xml, picture),
        // The program that edits it is not named in a way that others know.
        Object::Embedded(embedded) => frame::picture(out, xml, &embedded.picture),
        Object::Field(one) => field(out, xml, one),
        Object::PageBreak | Object::ColumnBreak => {}
        Object::Note { kind, story } => note(out, xml, *kind, *story),
        Object::BookmarkStart(name) => bookmark(out, xml, name, 0, "text:bookmark-start"),
        Object::BookmarkEnd(name) => bookmark(out, xml, name, 1, "text:bookmark-end"),
        Object::Kept(kept) => match mark(kept) {
            Some(Mark::Xml(raw)) => out.raw(xml, &raw),
            Some(Mark::CommentEnd(story)) if out.open_comments.remove(&story) => {
                xml.empty("office:annotation-end", &[("office:name", &format!("anyComment{story}"))]);
            }
            _ => {}
        },
    }
}

fn bookmark(out: &mut Out, xml: &mut Writer, name: &Rc<str>, from: u8, element: &str) {
    if let Some(state) = out.bookmarks.get_mut(name).filter(|state| **state == from) {
        *state += 1;
        xml.empty(element, &[("text:name", name)]);
    }
}

fn note(out: &mut Out, xml: &mut Writer, kind: NoteKind, number: usize) {
    let doc = out.doc;
    let Some(one) = doc.stories.get(number) else { return };
    if kind == NoteKind::Comment {
        if core::mem::replace(&mut out.in_comment, true) {
            return;
        }
        xml.start("office:annotation");
        if out.ends.remove(&number) {
            xml.attr("office:name", &format!("anyComment{number}"));
            out.open_comments.insert(number);
        }
        for (name, value) in [("dc:creator", &one.author), ("dc:date", &one.date)] {
            if !value.is_empty() && (name != "dc:date" || super::is_date(value)) {
                xml.start(name);
                xml.text(value);
                xml.end();
            }
        }
        story(out, xml, &one.blocks);
        xml.end();
        out.in_comment = false;
        return;
    }
    // Headers, notes and comments have no notes of their own.
    if out.part == 0 || out.in_comment || core::mem::replace(&mut out.in_note, true) {
        return;
    }
    out.notes += 1;
    xml.start("text:note");
    xml.attr("text:id", &format!("anyNote{}", out.notes));
    xml.attr("text:note-class", if kind == NoteKind::Foot { "footnote" } else { "endnote" });
    xml.start("text:note-citation");
    xml.text(&out.notes.to_string());
    xml.end();
    xml.start("text:note-body");
    story(out, xml, &one.blocks);
    xml.end();
    xml.end();
    out.in_note = false;
}

/// Looks for bookmarks with both ends and comments with an end.
pub fn find_pairs(out: &mut Out) {
    let mut names: BTreeMap<Rc<str>, u8> = BTreeMap::new();
    let mut each = |object: &Object| match object {
        Object::BookmarkStart(name) => drop(names.entry(name.clone()).or_insert(1)),
        Object::BookmarkEnd(name) => {
            if let Some(state) = names.get_mut(name) {
                *state = 2;
            }
        }
        Object::Kept(kept) => {
            if let Some(Mark::CommentEnd(story)) = mark(kept) {
                out.ends.insert(story);
            }
        }
        _ => {}
    };
    let doc = out.doc;
    each_object(&doc.body, &mut each);
    doc.stories.iter().for_each(|story| each_object(&story.blocks, &mut each));
    out.bookmarks = names.into_iter().filter(|(_, state)| *state == 2).map(|(name, _)| (name, 0)).collect();
}

pub fn each_object<'a>(blocks: &'a [Block], each: &mut impl FnMut(&'a Object)) {
    for block in blocks {
        match block {
            Block::Paragraph(one) => one.objects().iter().for_each(&mut *each),
            Block::Table(table) => table.rows.iter().flat_map(|row| &row.cells).for_each(|cell| each_object(&cell.blocks, each)),
            Block::Kept(_) => {}
        }
    }
}
