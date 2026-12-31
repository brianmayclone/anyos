// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! From blocks to HTML that browsers, mail and office programs understand.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::length::HALF_POINT;
use libdocument::list::LEVELS;
use libdocument::{
    Align, Block, Border, Colour, Document, Item, Length, Level, LineHeight, Look, Merge, NumberKind, Object, Paragraph, Picture, Shape, Shift, Table,
    Underline, Upright, LINE_BREAK, OBJECT,
};

use crate::image;
use crate::words::escape;

/// The clipboard takes 16 MB.
const MOST_PICTURES: usize = 12 << 20;

struct Open {
    list: usize,
    level: u8,
    kind: NumberKind,
    tag: &'static str,
    in_item: bool,
}

struct Writer<'a> {
    document: &'a Document,
    out: String,
    lists: Vec<Open>,
    /// The last number of each level by shape.
    counts: BTreeMap<usize, [Option<i32>; LEVELS]>,
    pictures: usize,
}

pub fn run(blocks: &[Block], document: &Document) -> String {
    let mut writer = Writer { document, out: String::new(), lists: Vec::new(), counts: BTreeMap::new(), pictures: 0 };
    writer.blocks(blocks);
    writer.out
}

/// A length in points, with as many places as it needs.
fn points(length: Length) -> String {
    let thousandths = (length * 10 + if length < 0 { -63 } else { 63 }) / 127;
    let sign = if thousandths < 0 { "-" } else { "" };
    let (whole, part) = (thousandths.abs() / 1000, thousandths.abs() % 1000);
    let part = format!("{part:03}");
    let part = part.trim_end_matches('0');
    if part.is_empty() { format!("{sign}{whole}pt") } else { format!("{sign}{whole}.{part}pt") }
}

fn colour(out: &mut String, name: &str, colour: Colour) {
    if let Colour::Rgb(rgb) = colour {
        *out += &format!("{name}:#{:06x};", rgb & 0xFF_FFFF);
    }
}

fn border(out: &mut String, side: &str, line: Border) {
    if line.width > 0 {
        let Colour::Rgb(rgb) = line.colour else {
            *out += &format!("border-{side}:{} solid;", points(line.width));
            return;
        };
        *out += &format!("border-{side}:{} solid #{:06x};", points(line.width), rgb & 0xFF_FFFF);
    }
}

fn mark(level: &Level) -> &'static str {
    match level.kind {
        NumberKind::Decimal => "decimal",
        NumberKind::DecimalZero => "decimal-leading-zero",
        NumberKind::LowerLetter => "lower-alpha",
        NumberKind::UpperLetter => "upper-alpha",
        NumberKind::LowerRoman => "lower-roman",
        NumberKind::UpperRoman => "upper-roman",
        NumberKind::None => "none",
        NumberKind::Bullet => match level.text.as_str() {
            "◦" | "o" | "○" => "circle",
            "▪" | "■" | "§" => "square",
            _ => "disc",
        },
    }
}

/// What `<b>` and the like say. The rest is CSS.
fn letters(look: &Look, below: Option<&Look>) -> String {
    let mut css = String::new();
    let other = |same: fn(&Look, &Look) -> bool| below.is_none_or(|b| !same(look, b));
    if other(|a, b| a.font == b.font) && !look.font.is_empty() {
        let name: String = look.font.chars().filter(|c| !matches!(c, '\'' | ';' | '"' | '\\') && !c.is_control()).collect();
        css += "font-family:'";
        escape(&name, &mut css);
        css += "';";
    }
    if other(|a, b| a.size == b.size) {
        css += &format!("font-size:{};", points(Length::from(look.size) * HALF_POINT));
    }
    if other(|a, b| a.bold == b.bold) {
        css += if look.bold { "font-weight:bold;" } else { "font-weight:normal;" };
    }
    if other(|a, b| a.italic == b.italic) {
        css += if look.italic { "font-style:italic;" } else { "font-style:normal;" };
    }
    if below.is_some_and(|b| b.colour != look.colour) && look.colour == Colour::Auto {
        css += "color:#000000;";
    } else if other(|a, b| a.colour == b.colour) {
        colour(&mut css, "color", look.colour);
    }
    // Below lie only the letters of the paragraph, and it paints nothing for them.
    if below.is_some() {
        colour(&mut css, "background-color", look.ground);
        let line = match look.underline {
            Underline::None => "",
            Underline::Double => "underline double",
            Underline::Dotted => "underline dotted",
            Underline::Dashed => "underline dashed",
            Underline::Wave => "underline wavy",
            _ => "underline",
        };
        let both = [line, if look.strike { "line-through" } else { "" }].join(" ");
        if !both.trim().is_empty() {
            css += &format!("text-decoration:{};", both.trim());
        }
        if look.caps {
            css += "text-transform:uppercase;";
        }
        if look.small_caps {
            css += "font-variant:small-caps;";
        }
        if look.spacing != 0 {
            css += &format!("letter-spacing:{};", points(look.spacing));
        }
    }
    css
}

fn shape(shape: &Shape, item: bool) -> String {
    let mut css = format!("margin-top:{};margin-bottom:{};", points(shape.before), points(shape.after));
    if !item {
        for (name, length) in [("margin-left", shape.left), ("margin-right", shape.right), ("text-indent", shape.first)] {
            if length != 0 {
                css += &format!("{name}:{};", points(length));
            }
        }
    }
    match shape.align {
        Align::Left => {}
        Align::Centre => css += "text-align:center;",
        Align::Right => css += "text-align:right;",
        Align::Justify => css += "text-align:justify;",
    }
    match shape.line {
        LineHeight::Factor(factor) => {
            let factor = factor.clamp(48, 2400) * 5;
            css += &format!("line-height:{}.{:03};", factor / 1000, factor % 1000);
        }
        LineHeight::AtLeast(height) => css += &format!("line-height:{};mso-line-height-rule:at-least;", points(height)),
        LineHeight::Exactly(height) => css += &format!("line-height:{};mso-line-height-rule:exactly;", points(height)),
    }
    colour(&mut css, "background-color", shape.ground);
    let borders = &shape.borders;
    for (side, line) in [("top", borders.top), ("right", borders.right), ("bottom", borders.bottom), ("left", borders.left)] {
        border(&mut css, side, line);
    }
    if shape.page_before {
        css += "page-break-before:always;";
    }
    css
}

/// Would a browser take spaces away?
fn needs_spaces(text: &str) -> bool {
    let mut before = ' ';
    let doubled = text.chars().any(|c| {
        let gone = c == '\t' || (c == ' ' || c == LINE_BREAK) && before == ' ' || c == ' ' && before == LINE_BREAK;
        before = c;
        gone
    });
    doubled || before == ' ' && !text.is_empty()
}

impl Writer<'_> {
    fn blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            match block {
                Block::Paragraph(paragraph) => self.paragraph(paragraph),
                Block::Table(table) => {
                    self.end_lists(0);
                    self.table(table);
                }
                Block::Kept(_) => {}
            }
        }
        self.end_lists(0);
    }

    // ── Lists ────────────────────────────────────────────────────────

    fn end_lists(&mut self, keep: usize) {
        while self.lists.len() > keep {
            let open = self.lists.pop().unwrap();
            if open.in_item {
                self.out += "</li>";
            }
            self.out += &format!("</{}>\n", open.tag);
        }
    }

    fn count(&mut self, item: Item) -> i32 {
        let lists = &self.document.lists;
        let Some(list) = lists.lists.get(item.list) else { return 1 };
        let at = item.level as usize;
        let start = list.starts[at].or(lists.level(item).map(|l| l.start)).unwrap_or(1);
        let counts = self.counts.entry(list.shape).or_default();
        let number = counts[at].map_or(start, |n| n.saturating_add(1));
        counts[at] = Some(number);
        counts[at + 1..].fill(None);
        number
    }

    fn begin_item(&mut self, item: Item) {
        let number = self.count(item);
        let document = self.document;
        let kind = |level: u8| document.lists.level(Item { level, ..item }).map_or(NumberKind::Bullet, |l| l.kind);
        while self.lists.last().is_some_and(|o| o.level > item.level) {
            self.end_lists(self.lists.len() - 1);
        }
        if self.lists.last().is_some_and(|o| o.level == item.level && (o.list != item.list || o.kind != kind(item.level))) {
            self.end_lists(self.lists.len() - 1);
        }
        while self.lists.last().is_none_or(|o| o.level < item.level) {
            let level = self.lists.last().map_or(0, |o| o.level + 1);
            let tag = if matches!(kind(level), NumberKind::Bullet | NumberKind::None) { "ul" } else { "ol" };
            let name = document.lists.level(Item { level, ..item }).map_or("disc", mark);
            let start = if tag == "ol" && level == item.level && number != 1 { format!(" start=\"{number}\"") } else { String::new() };
            self.out += &format!("<{tag}{start} style=\"list-style-type:{name}\">\n");
            self.lists.push(Open { list: item.list, level, kind: kind(level), tag, in_item: false });
        }
        let open = self.lists.last_mut().unwrap();
        if core::mem::replace(&mut open.in_item, true) {
            self.out += "</li>\n";
        }
    }

    // ── Text ─────────────────────────────────────────────────────────

    fn paragraph(&mut self, paragraph: &Paragraph) {
        let styles = &self.document.styles;
        let (mut form, mut look) = (styles.shape(paragraph.style), styles.look(paragraph.style));
        form.put(&paragraph.own);
        if paragraph.is_empty() {
            look.put(&paragraph.mark);
        }
        let item = form.item.filter(|i| (i.level as usize) < LEVELS && self.document.lists.level(*i).is_some());
        match item {
            Some(item) => self.begin_item(item),
            None => self.end_lists(0),
        }
        let head = ["h1", "h2", "h3", "h4", "h5", "h6"].get(form.outline as usize).copied();
        let mut css = shape(&form, item.is_some()) + &letters(&look, None);
        if needs_spaces(paragraph.text()) {
            css += "white-space:pre-wrap;";
        }
        let tag = match (item, head) {
            (Some(_), None) => "li",
            (Some(_), Some(head)) => {
                self.out += "<li>";
                head
            }
            (None, head) => head.unwrap_or("p"),
        };
        self.out += &format!("<{tag} style=\"{css}\">");
        self.runs(paragraph, &look);
        // An empty block has no height, and its last break is not seen.
        if paragraph.is_empty() || paragraph.text().ends_with(LINE_BREAK) {
            self.out += "<br>";
        }
        if tag != "li" {
            self.out += &format!("</{tag}>");
        }
        if item.is_none() {
            self.out.push('\n');
        }
    }

    fn runs(&mut self, paragraph: &Paragraph, base: &Look) {
        let mut objects = paragraph.objects().iter();
        for (range, span) in paragraph.runs() {
            let text = &paragraph.text()[range];
            let mut look = base.clone();
            self.document.styles.over(&mut look, span.style);
            look.put(&span.own);
            if look.hidden {
                objects.by_ref().take(text.matches(OBJECT).count()).for_each(drop);
                continue;
            }
            let mut ends = Vec::new();
            if let Some(link) = &span.link {
                self.out += "<a href=\"";
                escape(link, &mut self.out);
                self.out += "\">";
                ends.push("</a>");
            }
            let css = letters(&look, Some(base));
            let language = (!look.language.is_empty() && look.language.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then_some(&look.language);
            if !css.is_empty() || language.is_some() {
                self.out += "<span";
                if let Some(language) = language {
                    self.out += &format!(" lang=\"{language}\"");
                }
                self.out += &format!(" style=\"{css}\">");
                ends.push("</span>");
            }
            match look.shift {
                Shift::None => {}
                Shift::Super => {
                    self.out += "<sup>";
                    ends.push("</sup>");
                }
                Shift::Sub => {
                    self.out += "<sub>";
                    ends.push("</sub>");
                }
            }
            let mut rest = text;
            while let Some(at) = rest.find([OBJECT, LINE_BREAK]) {
                escape(&rest[..at], &mut self.out);
                if rest[at..].starts_with(LINE_BREAK) {
                    self.out += "<br>";
                } else if let Some(object) = objects.next() {
                    self.object(object);
                }
                // Both take three bytes.
                rest = &rest[at + OBJECT.len_utf8()..];
            }
            escape(rest, &mut self.out);
            ends.iter().rev().for_each(|end| self.out += end);
        }
    }

    fn object(&mut self, object: &Object) {
        match object {
            Object::Picture(picture) => self.picture(picture),
            Object::Embedded(embedded) => self.picture(&embedded.picture),
            Object::Field(field) => escape(&field.shown, &mut self.out),
            Object::PageBreak => self.out += "<br style=\"page-break-before:always\">",
            _ => {}
        }
    }

    fn picture(&mut self, picture: &Picture) {
        let media = self.document.media.get(picture.media).filter(|m| matches!(m.kind.as_str(), "png" | "jpeg" | "jpg"));
        let Some(media) = media.filter(|m| self.pictures + m.data.len() / 3 * 4 <= MOST_PICTURES) else {
            return escape(&picture.about, &mut self.out);
        };
        self.pictures += media.data.len() / 3 * 4;
        let kind = if media.kind == "png" { "png" } else { "jpeg" };
        self.out += &format!("<img src=\"data:image/{kind};base64,");
        image::encode(&media.data, &mut self.out);
        let [width, height] = [picture.width, picture.height].map(|l| (l / crate::css::DOT).max(1));
        self.out += &format!("\" width=\"{width}\" height=\"{height}\" style=\"width:{};height:{}\" alt=\"", points(picture.width), points(picture.height));
        escape(&picture.about, &mut self.out);
        self.out += "\">";
    }

    // ── Tables ───────────────────────────────────────────────────────

    fn table(&mut self, table: &Table) {
        let format = &table.format;
        self.out += &format!("<table style=\"border-collapse:collapse;width:{};", points(table.grid.iter().sum()));
        if format.left != 0 && format.align == Align::Left {
            self.out += &format!("margin-left:{};", points(format.left));
        }
        // Office programs look at the old attributes.
        let dots = |length: Length| (length / crate::css::DOT).max(1);
        self.out += &format!("\" width=\"{}\"", dots(table.grid.iter().sum()));
        match format.align {
            Align::Centre => self.out += " align=\"center\"",
            Align::Right => self.out += " align=\"right\"",
            _ => {}
        }
        self.out.push('>');
        for width in &table.grid {
            self.out += &format!("<col width=\"{}\" style=\"width:{}\">", dots(*width), points(*width));
        }
        let headers = table.rows.iter().take_while(|r| r.header).count();
        for (number, row) in table.rows.iter().enumerate() {
            if number == 0 && headers > 0 {
                self.out += "<thead>";
            }
            self.out += "\n<tr";
            if row.height > 0 {
                self.out += &format!(" style=\"height:{}\"", points(row.height));
            }
            self.out.push('>');
            if row.skip > 0 {
                self.out += &format!("<td colspan=\"{}\"></td>", row.skip);
            }
            for (start, cell) in table.starts(number) {
                if cell.merge == Merge::Above && number > 0 && self.covered(table, number, start) {
                    continue;
                }
                let below = if cell.merge == Merge::None { number + 1 } else { table.reach(number, start) };
                self.out += "<td";
                if cell.span > 1 {
                    self.out += &format!(" colspan=\"{}\"", cell.span);
                }
                if below > number + 1 {
                    self.out += &format!(" rowspan=\"{}\"", below - number);
                }
                let mut css = String::new();
                let end = start + cell.span.max(1) as usize;
                let outer = |edge: bool, line: Border, between: Border| if edge { line } else { between };
                let borders = &format.borders;
                for (side, own, usual) in [
                    ("top", cell.top, outer(number == 0, borders.top, format.between_rows)),
                    ("right", cell.right, outer(end >= table.grid.len(), borders.right, format.between_columns)),
                    ("bottom", cell.bottom, outer(below >= table.rows.len(), borders.bottom, format.between_rows)),
                    ("left", cell.left, outer(start == row.skip as usize, borders.left, format.between_columns)),
                ] {
                    border(&mut css, side, own.unwrap_or(usual));
                }
                let [top, left, bottom, right] = cell.padding.unwrap_or(format.padding).map(points);
                css += &format!("padding:{top} {right} {bottom} {left};");
                css += match cell.upright {
                    Upright::Top => "vertical-align:top;",
                    Upright::Middle => "vertical-align:middle;",
                    Upright::Bottom => "vertical-align:bottom;",
                };
                colour(&mut css, "background-color", cell.ground);
                self.out += &format!(" style=\"{css}\">");
                self.blocks(&cell.blocks);
                self.out += "</td>";
            }
            self.out += "</tr>";
            if number + 1 == headers {
                self.out += "</thead>";
            }
        }
        self.out += "</table>\n";
    }

    /// Whether a cell above really reaches down to here.
    fn covered(&self, table: &Table, number: usize, start: usize) -> bool {
        table.starts(number - 1).any(|(at, c)| at == start && c.merge != Merge::None)
    }
}
