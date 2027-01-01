// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The text: paragraphs, lists and what stands between the letters.

use super::lists::Open;
use super::styles::{self, Automatic};
use super::{fields, frame, props, table, State};
use crate::kept::{start_tag, Mark};
use crate::value::number;
use crate::{Error, NAMES};
use alloc::{rc::Rc, string::String, vec::Vec};
use libdocument::text::LINE_BREAK;
use libdocument::{Block, Item, Letters, Loss, NoteKind, Object, Paragraph, Section, Span, StyleId};
use libopc::xml::{Event, Reader, Tag};

/// The whole text, with its pages.
pub fn text(reader: &mut Reader, state: &mut State) -> Result<Vec<Block>, Error> {
    state.room = room(&state.section);
    let mut out = Vec::new();
    reader.children(|reader, tag| match tag.key() {
        ("text", "tracked-changes") => {
            state.lose(Loss::TrackedChanges);
            Ok(())
        }
        ("office", "forms")
        | ("text", "sequence-decls" | "variable-decls" | "user-field-decls" | "dde-connection-decls" | "alphabetical-index-auto-mark-file")
        | ("table", "calculation-settings" | "content-validations" | "label-ranges") => {
            state.before.push(reader.capture()?);
            Ok(())
        }
        _ => block(reader, &tag, state, None, &mut out),
    })?;
    Ok(out)
}

fn room(section: &Section) -> i64 {
    let count = i64::from(section.columns.count.max(1));
    let width = section.page.width - section.page.left - section.page.right - section.page.gutter;
    ((width - (count - 1) * section.columns.gap) / count).max(0)
}

/// Text outside of the body, or in a cell. It has no pages of its own.
pub fn story(reader: &mut Reader, state: &mut State) -> Result<Vec<Block>, Error> {
    let mut out = Vec::new();
    let from = core::mem::replace(&mut state.section_from, usize::MAX);
    let waits = core::mem::take(&mut state.page_waits);
    reader.children(|reader, tag| block(reader, &tag, state, None, &mut out))?;
    (state.section_from, state.page_waits) = (from, waits);
    Ok(out)
}

/// What begins with a paragraph or table: new pages, or a new page of the same kind.
pub fn begin(state: &mut State, style: &Automatic, out: &mut Vec<Block>) -> bool {
    let waits = core::mem::take(&mut state.page_waits);
    if state.section_from == usize::MAX {
        return false;
    }
    if let Some(name) = &style.master {
        let mut section = state.page(Some(name));
        let other = style.others.get("style", "page-number").and_then(number).map(|n| n.clamp(0, 1_000_000) as i32);
        section.number = style.breaks.number.or(other);
        state.room = room(&section);
        state.new_section(section, out);
        return false;
    }
    waits || style.others.get("fo", "break-before") == Some("page")
}

pub fn block(reader: &mut Reader, tag: &Tag, state: &mut State, list: Option<&mut Open>, out: &mut Vec<Block>) -> Result<(), Error> {
    match tag.key() {
        ("text", "p" | "h") => paragraph(reader, tag, state, list, out),
        ("text", "list") => {
            let open = state.open_list(tag, list.as_deref());
            let id = tag.attrs.iter().find(|a| a.key.1 == "id").map(|a| String::from(&*a.value));
            read_list(reader, state, open, id, list, out)
        }
        ("table", "table") => table::read(reader, tag, state, out),
        ("text", "section") => section(reader, tag, state, out),
        ("text", name) if name.ends_with("-index") || matches!(name, "table-of-content" | "bibliography") => {
            wrapped(reader, state, out)
        }
        ("text", "index-body" | "index-title" | "numbered-paragraph") => {
            if tag.key().1 == "numbered-paragraph" {
                state.lose_named("Numbers of single paragraphs");
            }
            reader.children(|reader, tag| block(reader, &tag, state, None, out))
        }
        ("text", "change" | "change-start" | "change-end") => {
            state.lose(Loss::TrackedChanges);
            Ok(())
        }
        ("text", "soft-page-break") => Ok(()),
        _ if frame::is_drawing(tag) => {
            let label = match frame::read(reader, tag, state)? {
                Object::Kept(kept) => {
                    out.push(Block::Kept(kept));
                    return Ok(());
                }
                Object::Picture(picture) => match picture.kept.as_deref().and_then(Mark::of) {
                    Some(Mark::Picture(_, xml)) => Some(xml),
                    _ => None,
                },
                _ => None,
            };
            // A picture that is fixed to a page and not to a paragraph.
            out.extend(label.map(|xml| Block::Kept(Mark::Xml(xml).keep("Picture"))));
            Ok(())
        }
        ("text", "number") => Ok(()),
        // Not known here, perhaps with text in it
        _ => {
            out.push(Block::Kept(Mark::Xml(reader.capture()?).keep("Unknown part")));
            Ok(())
        }
    }
}

fn read_list(
    reader: &mut Reader, state: &mut State, mut open: Open, id: Option<String>, outside: Option<&mut Open>, out: &mut Vec<Block>,
) -> Result<(), Error> {
    let shape = open.shape();
    reader.children(|reader, tag| {
        let numbered = match tag.key() {
            ("text", "list-item") => true,
            ("text", "list-header") => false,
            _ => return Ok(()),
        };
        let start = tag.attr("text", "start-value").and_then(number).map(|n| n.clamp(0, 1_000_000) as i32);
        let mut own = tag.attr("text", "style-override").and_then(|name| state.override_list(name, &open));
        let overridden = own.is_some();
        let list = own.as_mut().unwrap_or(&mut open);
        list.begin(numbered, start);
        reader.children(|reader, tag| block(reader, &tag, state, Some(&mut *list), out))?;
        if !overridden {
            if let (Some(id), Some(number)) = (&id, open.list()) {
                state.list_ids.insert(id.clone(), number);
            }
        }
        Ok::<(), Error>(())
    })?;
    if let Some(outside) = outside.filter(|outside| outside.shape() == shape) {
        // The outer list goes on with what the inner one began.
        outside.join(&open);
    }
    Ok(())
}

/// A table of contents: its rules stay, its text is ordinary text.
fn wrapped(reader: &mut Reader, state: &mut State, out: &mut Vec<Block>) -> Result<(), Error> {
    let xml = reader.capture()?;
    let Some(start) = start_tag(&xml) else { return Ok(()) };
    let mut inner = Reader::new(&xml, NAMES);
    inner.root()?;
    let mut head = String::from(start);
    let mut blocks = Vec::new();
    // The positions of pages are those of the whole text.
    let from = state.section_from;
    state.section_from = usize::MAX;
    inner.children(|reader, tag| {
        if tag.key() == ("text", "index-body") {
            return reader.children(|reader, tag| block(reader, &tag, state, None, &mut blocks));
        }
        head += &reader.capture()?;
        Ok(())
    })?;
    state.section_from = from;
    out.push(Block::Kept(Mark::Open(head).keep("")));
    out.append(&mut blocks);
    out.push(Block::Kept(Mark::Close.keep("")));
    Ok(())
}

fn section(reader: &mut Reader, tag: &Tag, state: &mut State, out: &mut Vec<Block>) -> Result<(), Error> {
    let style = state.named("section", tag.attr("text", "style-name"));
    let columns = style.columns.filter(|columns| columns.count > 1 && state.section_from != usize::MAX);
    let mut start = libopc::xml::Writer::fragment();
    start.start("text:section");
    start.attr("xmlns:text", NAMES[2].1);
    start.attr("xmlns:xlink", "http://www.w3.org/1999/xlink");
    for attr in &tag.attrs {
        if let ("text" | "xml" | "xlink", name) = attr.key {
            start.attr(&alloc::format!("{}:{name}", attr.key.0), &attr.value);
        }
    }
    start.raw("");
    let mut head = String::from_utf8(start.finish()).unwrap_or_default();
    head.truncate(head.len() - "</text:section>".len());
    if let Some(columns) = columns {
        let xml = reader.capture()?;
        let mut inner = Reader::new(&xml, NAMES);
        inner.root()?;
        // What stands before the text belongs to the start.
        inner.children(|reader, tag| {
            if let ("text", "section-source" | "section-source-dde") = tag.key() {
                head += &reader.capture()?;
            }
            Ok::<(), Error>(())
        })?;
        let outside = state.section.clone();
        let next = state.same_page(columns, Some(&head));
        state.new_section(next, out);
        state.room = room(&state.section);
        let mut inner = Reader::new(&xml, NAMES);
        inner.root()?;
        inner.children(|reader, tag| match tag.key() {
            ("text", "section-source" | "section-source-dde") => Ok(()),
            _ => block(reader, &tag, state, None, out),
        })?;
        let page = |section: &Section| match section.kept.as_deref().and_then(Mark::of) {
            Some(Mark::Rest(attrs, _)) => attrs,
            _ => Vec::new(),
        };
        // Back to what is around it, if the pages are still the same.
        let (before, now) = (page(&outside), page(&state.section));
        let same = |attrs: &[(String, String)]| attrs.iter().find(|(name, _)| name == "page").cloned();
        let (columns, start) = if same(&before) == same(&now) {
            (outside.columns, before.into_iter().find(|(name, _)| name == "section").map(|(_, xml)| xml))
        } else {
            (same(&now).map(|(_, name)| state.page(Some(&name)).columns).unwrap_or_default(), None)
        };
        let next = state.same_page(columns, start.as_deref());
        state.new_section(next, out);
        state.room = room(&state.section);
        return Ok(());
    }
    let mut opened = false;
    reader.children(|reader, tag| {
        if let ("text", "section-source" | "section-source-dde") = tag.key() {
            head += &reader.capture()?;
            return Ok(());
        }
        if !core::mem::replace(&mut opened, true) {
            out.push(Block::Kept(Mark::Open(head.clone()).keep("")));
        }
        block(reader, &tag, state, None, out)
    })?;
    if opened {
        out.push(Block::Kept(Mark::Close.keep("")));
    }
    Ok(())
}

/// Formatting at one place of a paragraph
#[derive(Clone, Default)]
struct Letter {
    style: Option<StyleId>,
    own: Letters,
    link: Option<Rc<str>>,
}

struct Line {
    out: Paragraph,
    /// The last letter was a space, or there is none yet
    space: bool,
}

impl Line {
    fn object(&mut self, object: Object, look: &Letter) {
        self.out.push_object(object, look.span());
        self.space = false;
    }

    fn letters(&mut self, text: &str, look: &Letter) {
        self.out.push(text, look.span());
        self.space = false;
    }
}

impl Letter {
    fn span(&self) -> Span {
        Span { end: 0, style: self.style, own: Rc::new(self.own.clone()), link: self.link.clone() }
    }

    /// The formatting inside of an element that names this style.
    fn inside(&self, name: Option<&str>, state: &State) -> Letter {
        let mut next = self.clone();
        let Some(name) = name.filter(|name| !name.is_empty()) else { return next };
        let style = state.named("text", Some(name));
        if style.parent.is_some() && style.parent != self.style {
            // Only one style fits. What the outer one says becomes own formatting.
            let mut own = styles::set_by(state, self.style);
            own.put(&self.own);
            styles::without(&mut own, &styles::set_by(state, style.parent));
            (next.style, next.own) = (style.parent, own);
        }
        next.own.put(&style.letters);
        next
    }
}

fn paragraph(reader: &mut Reader, tag: &Tag, state: &mut State, list: Option<&mut Open>, out: &mut Vec<Block>) -> Result<(), Error> {
    let style = state.named("paragraph", tag.attr("text", "style-name").or_else(|| tag.attr("text", "cond-style-name")));
    let page = begin(state, &style, out);
    let mut line = Line { out: Paragraph::default(), space: true };
    line.out.style = style.parent;
    let mut own = style.para.clone();
    let shape = state.doc.styles.shape(style.parent);
    let heading = tag.key().1 == "h";
    let level = heading.then(|| tag.attr("text", "outline-level").and_then(number).unwrap_or(1).clamp(1, 9) as u8 - 1);
    if let Some(level) = level.filter(|level| *level != shape.outline) {
        own.outline = Some(level);
    }
    // Where the text begins without an indent of its own.
    let mut left = shape.left;
    match list {
        Some(list) => {
            let first = list.first();
            let item = Item { list: state.item(list), level: list.level as u8 };
            if let Some(level) = state.doc.lists.level(item) {
                left = level.left;
                if !first {
                    // A further paragraph of the same item stands below its text.
                    own.left = own.left.or(Some(level.left));
                    own.first = own.first.or(Some(0));
                }
            }
            if first {
                own.item = Some(Some(item));
            }
        }
        None => {
            let free = tag.attr("text", "is-list-header") == Some("true");
            if let (Some(list), Some(level), false) = (state.outline, level, free) {
                let item = Item { list, level };
                let shown = state.doc.lists.level(item).is_some_and(|l| l.kind != libdocument::NumberKind::None || !l.text.is_empty());
                if shown {
                    own.item = Some(Some(item));
                }
            }
        }
    }
    if state.tabs_from_indent {
        let left = own.left.unwrap_or(left);
        props::move_tabs(&mut own, left);
    }
    if page {
        own.page_before = Some(true);
    }
    line.out.own = own;
    line.out.mark = style.letters.clone();
    let look = Letter { own: style.letters.clone(), ..Default::default() };
    if style.breaks.column_before {
        line.object(Object::ColumnBreak, &look);
        line.space = true;
    }
    inline(reader, state, &mut line, &look)?;
    if style.breaks.page_after && state.section_from != usize::MAX {
        state.page_waits = true;
    }
    out.push(Block::Paragraph(Rc::new(line.out)));
    Ok(())
}

/// The content of a paragraph or of an element in it
fn inline(reader: &mut Reader, state: &mut State, line: &mut Line, look: &Letter) -> Result<(), Error> {
    let inside = reader.depth();
    while reader.depth() >= inside {
        match reader.next()? {
            Event::Text(text) => {
                let mut plain = String::new();
                for letter in text.chars() {
                    let space = matches!(letter, ' ' | '\t' | '\n' | '\r');
                    if !space || !line.space {
                        plain.push(if space { ' ' } else { letter });
                    }
                    line.space = space;
                }
                let space = line.space;
                line.letters(&plain, look);
                line.space = space;
            }
            Event::Start(tag) => {
                let depth = reader.depth();
                element(reader, &tag, state, line, look)?;
                while reader.depth() >= depth {
                    reader.next()?;
                }
            }
            Event::Eof => return Err(libopc::Error::Damaged.into()),
            Event::End(_) => {}
        }
    }
    Ok(())
}

fn element(reader: &mut Reader, tag: &Tag, state: &mut State, line: &mut Line, look: &Letter) -> Result<(), Error> {
    let text = |name: &str| tag.attr("text", name);
    match tag.key() {
        ("text", "span") => {
            let look = look.inside(text("style-name"), state);
            inline(reader, state, line, &look)?;
        }
        ("text", "a") => {
            let mut look = look.inside(text("style-name").or(Some("Internet_20_link")), state);
            look.link = tag.attr("xlink", "href").map(Rc::from);
            let has = |name: &str| tag.attr("office", name).is_some_and(|value| !value.is_empty() && value != "_self");
            if ["title", "target-frame-name", "name"].into_iter().any(has) {
                state.lose_named("Tips, names and windows of links");
            }
            inline(reader, state, line, &look)?;
        }
        ("text", "s") => {
            let count = text("c").and_then(number).unwrap_or(1).clamp(0, 1 << 20) as usize;
            let spaces = " ".repeat(state.repeat(count)?);
            line.letters(&spaces, look);
        }
        ("text", "tab") => line.letters("\t", look),
        ("text", "line-break") => {
            line.letters(LINE_BREAK.encode_utf8(&mut [0; 4]), look);
            line.space = true;
        }
        ("text", "note") => {
            let kind = if text("note-class") == Some("endnote") { NoteKind::End } else { NoteKind::Foot };
            let mut blocks = Vec::new();
            reader.children(|reader, tag| {
                match tag.key() {
                    ("text", "note-body") => blocks = story(reader, state)?,
                    ("text", "note-citation") if tag.attr("text", "label").is_some() => state.lose_named("Own marks of notes"),
                    _ => {}
                }
                Ok::<(), Error>(())
            })?;
            let story = state.story(blocks, "", "");
            line.object(Object::Note { kind, story }, look);
        }
        ("office", "annotation") => {
            let name = tag.attr("office", "name").map(String::from);
            let (mut author, mut date, mut blocks) = (String::new(), String::new(), Vec::new());
            let from = core::mem::replace(&mut state.section_from, usize::MAX);
            reader.children(|reader, tag| {
                match tag.key() {
                    ("dc", "creator") => author = reader.text()?,
                    ("dc", "date") => date = reader.text()?,
                    ("text" | "table" | "draw", _) => block(reader, &tag, state, None, &mut blocks)?,
                    _ => {}
                }
                Ok::<(), Error>(())
            })?;
            state.section_from = from;
            let story = state.story(blocks, &author, &date);
            if let Some(name) = name {
                state.comments.insert(name, story);
            }
            let space = line.space;
            line.object(Object::Note { kind: NoteKind::Comment, story }, look);
            line.space = space;
        }
        ("office", "annotation-end") => {
            if let Some(story) = tag.attr("office", "name").and_then(|name| state.comments.get(name)).copied() {
                mark(line, Object::Kept(Mark::CommentEnd(story).keep("")));
            }
        }
        ("text", "bookmark-start") => mark_named(line, text("name"), &[Object::BookmarkStart]),
        ("text", "bookmark-end") => mark_named(line, text("name"), &[Object::BookmarkEnd]),
        ("text", "bookmark") => mark_named(line, text("name"), &[Object::BookmarkStart, Object::BookmarkEnd]),
        ("text", "change" | "change-start" | "change-end") => state.lose(Loss::TrackedChanges),
        ("text", "meta-field") => {
            state.lose_named("Fields of metadata");
            inline(reader, state, line, look)?;
        }
        ("text", "soft-page-break" | "number") => {}
        ("text", "ruby") => {
            let kept = Mark::Xml(reader.capture()?).keep("Text with reading help");
            line.object(Object::Kept(kept), look);
        }
        ("text", "script") => mark(line, Object::Kept(Mark::Xml(reader.capture()?).keep(""))),
        ("text", name) if name.contains("-mark") => mark(line, Object::Kept(Mark::Xml(reader.capture()?).keep(""))),
        _ if frame::is_drawing(tag) => {
            let object = frame::read(reader, tag, state)?;
            line.object(object, look);
        }
        _ => match fields::read(reader, tag, state)? {
            Some(field) => line.object(Object::Field(field), look),
            // Something that only stands around text.
            None => inline(reader, state, line, look)?,
        },
    }
    Ok(())
}

/// Things without a place in the line
fn mark(line: &mut Line, object: Object) {
    line.out.push_object(object, Span::default());
}

fn mark_named(line: &mut Line, name: Option<&str>, kinds: &[fn(Rc<str>) -> Object]) {
    if let Some(name) = name {
        kinds.iter().for_each(|kind| mark(line, kind(Rc::from(name))));
    }
}
