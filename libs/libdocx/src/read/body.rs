// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The text: paragraphs, their runs and what stands between them.

use super::fields::{Fields, Step};
use super::{drawing, letters, section, table, State};
use crate::kept::{Mark, Place, Raw};
use crate::value::{attr_number, on};
use crate::Error;
use alloc::{format, rc::Rc, string::String, vec::Vec};
use libdocument::text::LINE_BREAK;
use libdocument::{Block, Letters, Loss, NoteKind, Object, Paragraph, Span, StyleId};
use libopc::xml::{Reader, Tag};

/// Reads the children of the element that was just started as blocks.
pub fn story(reader: &mut Reader, state: &mut State) -> Result<Vec<Block>, Error> {
    let outside = core::mem::take(&mut state.fields);
    let mut blocks = Vec::new();
    reader.children(|reader, tag| block(reader, &tag, state, &mut blocks))?;
    settle(state, &mut blocks);
    state.fields = outside;
    Ok(blocks)
}

/// Puts marks that came after the last paragraph into it.
pub fn settle(state: &mut State, blocks: &mut [Block]) {
    if let Some(Block::Paragraph(last)) = blocks.last_mut() {
        let last = Rc::make_mut(last);
        state.waiting.drain(..).for_each(|object| last.push_object(object, Span::default()));
    }
}

/// Notes what is lost with an element that only wraps others or is left out.
pub fn note_wrapper(tag: &Tag, state: &mut State) {
    if let ("w", "ins" | "del" | "moveFrom" | "moveTo") = tag.key() {
        state.lose(Loss::TrackedChanges);
    }
}

pub fn block(reader: &mut Reader, tag: &Tag, state: &mut State, out: &mut Vec<Block>) -> Result<(), Error> {
    match tag.key() {
        ("w", "p") => {
            let paragraph = paragraph(reader, state)?;
            out.push(Block::Paragraph(Rc::new(paragraph)));
        }
        ("w", "tbl") => table::read(reader, state, out)?,
        ("w", "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo") => {
            note_wrapper(tag, state);
            reader.children(|reader, tag| block(reader, &tag, state, out))?;
        }
        ("w", "sdtPr") => control(reader, state)?,
        ("w", "sectPr") => state.doc.section = Rc::new(section::read(reader, state)?),
        ("w", "bookmarkStart" | "bookmarkEnd" | "commentRangeStart" | "commentRangeEnd") => state.waiting_mark(tag),
        ("w", "altChunk") => out.push(kept_block(reader, state, "Inserted file")?),
        ("m", "oMathPara" | "oMath") => out.push(kept_block(reader, state, "Formula")?),
        ("mc", "AlternateContent") => out.push(kept_block(reader, state, "Shape")?),
        ("w", "permStart" | "permEnd") => state.lose_named("Protected parts"),
        _ => note_wrapper(tag, state),
    }
    Ok(())
}

fn kept_block(reader: &mut Reader, state: &mut State, label: &str) -> Result<Block, Error> {
    Ok(Block::Kept(Mark::Xml(Place::Block, Raw::capture(reader, &state.links)?).keep(label)))
}

/// `w:sdtPr`: the text of a control stays, its function does not.
fn control(reader: &mut Reader, state: &mut State) -> Result<(), Error> {
    reader.children(|_, tag| {
        let name = tag.key().1;
        if matches!(name, "checkbox" | "comboBox" | "dropDownList" | "date" | "dataBinding" | "repeatingSection" | "picture") {
            state.lose(Loss::Forms);
        }
        Ok(())
    })
}

/// The paragraph that is being read
struct Line {
    out: Paragraph,
    style: Option<StyleId>,
    own: Rc<Letters>,
    link: Option<Rc<str>>,
}

impl Line {
    fn span(&self, fields: &Fields) -> Span {
        let link = self.link.clone().or_else(|| fields.link());
        Span { end: 0, style: self.style, own: self.own.clone(), link }
    }
}

fn paragraph(reader: &mut Reader, state: &mut State) -> Result<Paragraph, Error> {
    let mut line = Line { out: Paragraph::default(), style: None, own: Rc::default(), link: None };
    for object in core::mem::take(&mut state.waiting) {
        line.out.push_object(object, Span::default());
    }
    reader.children(|reader, tag| {
        if tag.key() != ("w", "pPr") {
            return inline(reader, &tag, state, &mut line);
        }
        let mut found_section = None;
        let found = letters::para(reader, state, |reader, state| {
            found_section = Some(Rc::new(section::read(reader, state)?));
            Ok(())
        })?;
        (line.out.style, line.out.own, line.out.mark, line.out.section) = (found.style, found.own, found.mark, found_section);
        Ok(())
    })?;
    // A field with a value of its own does not go on in the next paragraph.
    let span = line.span(&state.fields);
    for field in state.fields.end_line() {
        line.out.push_object(Object::Field(field), span.clone());
    }
    Ok(line.out)
}

fn inline(reader: &mut Reader, tag: &Tag, state: &mut State, line: &mut Line) -> Result<(), Error> {
    match tag.key() {
        ("w", "r") => run(reader, state, line)?,
        ("w", "hyperlink") => {
            if tag.attr("w", "tooltip").is_some_and(|tip| !tip.is_empty()) {
                state.lose_named("Tips at links");
            }
            let place = tag.attr("w", "anchor").map(|name| format!("#{name}"));
            let address = tag.attr("r", "id").and_then(|id| state.links.get(id)).map(|link| link.target.clone());
            let link = match (address, place) {
                (Some(address), Some(place)) => Some(address + &place),
                (address, place) => address.or(place),
            };
            let outside = core::mem::replace(&mut line.link, link.map(Rc::from));
            reader.children(|reader, tag| inline(reader, &tag, state, line))?;
            line.link = outside;
        }
        ("w", "fldSimple") => {
            let instruction = String::from(tag.attr("w", "instr").unwrap_or(""));
            for step in [Step::Begin, Step::Instruction(&instruction), Step::Separate] {
                field_step(state, line, step);
            }
            reader.children(|reader, tag| inline(reader, &tag, state, line))?;
            field_step(state, line, Step::End);
        }
        ("w", "sdtPr") => control(reader, state)?,
        ("w", "sdt" | "sdtContent" | "customXml" | "smartTag" | "ins" | "moveTo" | "dir" | "bdo") => {
            note_wrapper(tag, state);
            reader.children(|reader, tag| inline(reader, &tag, state, line))?;
        }
        ("w", "bookmarkStart" | "bookmarkEnd" | "commentRangeStart" | "commentRangeEnd") => {
            if let Some(object) = state.mark(tag) {
                line.out.push_object(object, Span::default());
            }
        }
        ("m", "oMath" | "oMathPara") => keep(reader, state, line, Place::Line, "Formula")?,
        ("mc", "AlternateContent") => keep(reader, state, line, Place::Line, "Shape")?,
        ("w", "permStart" | "permEnd") => state.lose_named("Protected parts"),
        _ => note_wrapper(tag, state),
    }
    Ok(())
}

fn keep(reader: &mut Reader, state: &mut State, line: &mut Line, place: Place, label: &str) -> Result<(), Error> {
    let kept = Mark::Xml(place, Raw::capture(reader, &state.links)?).keep(label);
    put(state, line, Object::Kept(kept));
    Ok(())
}

fn put(state: &mut State, line: &mut Line, object: Object) {
    if state.fields.takes_text() {
        // The value of a page number and the like is text only.
        state.lose_named("Pictures in fields");
        return;
    }
    let span = line.span(&state.fields);
    line.out.push_object(object, span);
}

fn say(state: &mut State, line: &mut Line, text: &str) {
    if !state.fields.take(text) {
        let span = line.span(&state.fields);
        line.out.push(text, span);
    }
}

fn field_step(state: &mut State, line: &mut Line, step: Step) {
    let span = line.span(&state.fields);
    let (objects, lost) = state.fields.step(step);
    objects.into_iter().for_each(|object| line.out.push_object(object, span.clone()));
    if lost {
        state.lose_named("Fields inside of fields");
    }
}

fn run(reader: &mut Reader, state: &mut State, line: &mut Line) -> Result<(), Error> {
    (line.style, line.own) = (None, Rc::default());
    let mut font: Option<Rc<str>> = None;
    reader.children(|reader, tag| {
        match tag.key() {
            ("w", "rPr") => {
                let (own, style) = letters::letters(reader, state)?;
                font = own.font.clone();
                (line.own, line.style) = (Rc::new(own), style);
            }
            ("w", "t") => {
                let keeps = tag.attr("xml", "space") == Some("preserve");
                let text = reader.text()?;
                let text = if keeps { &*text } else { text.trim_matches([' ', '\n', '\t']) };
                // A line feed in the file is a space.
                say(state, line, &plain(text, font.as_deref()).replace(['\n', '\t'], " "));
            }
            ("w", "tab") => say(state, line, "\t"),
            ("w", "cr") => say(state, line, LINE_BREAK.encode_utf8(&mut [0; 4])),
            ("w", "br") => match tag.attr("w", "type") {
                Some("page") => put(state, line, Object::PageBreak),
                Some("column") => put(state, line, Object::ColumnBreak),
                _ => say(state, line, LINE_BREAK.encode_utf8(&mut [0; 4])),
            },
            ("w", "noBreakHyphen") => say(state, line, "\u{2011}"),
            ("w", "softHyphen") => say(state, line, "\u{AD}"),
            ("w", "sym") => {
                let letter = tag.attr("w", "char").and_then(|c| u32::from_str_radix(c, 16).ok()).and_then(char::from_u32);
                match letter.and_then(|c| crate::value::symbol(tag.attr("w", "font").unwrap_or(""), c)) {
                    Some(letter) => say(state, line, letter.encode_utf8(&mut [0; 4])),
                    None => keep(reader, state, line, Place::Run, "Symbol")?,
                }
            }
            ("w", "fldChar") => {
                let step = match tag.attr("w", "fldCharType") {
                    Some("begin") => Step::Begin,
                    Some("separate") => Step::Separate,
                    _ => Step::End,
                };
                field_step(state, line, step);
                reader.children(|_, tag| {
                    if tag.key() == ("w", "ffData") {
                        state.lose(Loss::Forms);
                    }
                    Ok::<(), Error>(())
                })?;
            }
            ("w", "instrText") => {
                let text = reader.text()?;
                field_step(state, line, Step::Instruction(&text));
            }
            ("w", "pgNum") => {
                for step in [Step::Begin, Step::Instruction("PAGE"), Step::End] {
                    field_step(state, line, step);
                }
            }
            ("w", "drawing") => {
                let object = drawing::read(reader, state)?;
                put(state, line, object);
            }
            ("w", "pict") => keep(reader, state, line, Place::Run, "Shape")?,
            ("w", "object") => {
                let object = drawing::object(reader, state)?;
                put(state, line, object);
            }
            ("w", "ruby") => keep(reader, state, line, Place::Run, "Text with reading help")?,
            ("w", "ptab") => keep(reader, state, line, Place::Run, "")?,
            ("mc", "AlternateContent") => {
                let object = drawing::choice(reader, state)?;
                put(state, line, object);
            }
            ("w", name @ ("footnoteReference" | "endnoteReference" | "commentReference")) => {
                let kind = match name {
                    "footnoteReference" => NoteKind::Foot,
                    "endnoteReference" => NoteKind::End,
                    _ => NoteKind::Comment,
                };
                if tag.attr("w", "customMarkFollows").is_some() && on(&tag) {
                    state.lose_named("Own marks of notes");
                }
                let story = attr_number(&tag, "id").and_then(|id| state.note(kind, id));
                match story {
                    Some(story) => put(state, line, Object::Note { kind, story }),
                    // The file lacks what it refers to.
                    None => state.lose(if kind == NoteKind::Comment { Loss::Comments } else { Loss::Notes }),
                }
            }
            ("w", "delText") => state.lose(Loss::TrackedChanges),
            _ => {}
        }
        Ok(())
    })
}

/// Letters of symbol fonts as ordinary ones, where that is known.
fn plain(text: &str, font: Option<&str>) -> String {
    match font {
        Some(font @ ("Symbol" | "Wingdings")) => text.chars().map(|c| crate::value::symbol(font, c).unwrap_or(c)).collect(),
        _ => text.into(),
    }
}
