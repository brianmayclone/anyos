//! Text of drawings (SVG 2, 11). The libraries that draw SVG know shapes only,
//! so text reaches them as the outlines of its letters.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::inline_svg::signed_length;

/// Marks elements of the page in the markup of an inline drawing.
pub(crate) const NODE: &str = "data-page-node";
const LIMIT: usize = 1024 * 1024;
const DEPTH: usize = 128;
/// What a shape in place of the text needs of its own attributes.
const PAINTS: [&str; 14] = [
    "fill", "fill-opacity", "stroke", "stroke-width", "stroke-opacity", "stroke-linejoin", "stroke-linecap", "stroke-dasharray",
    "opacity", "visibility", "display", "color", "mask", "clip-path",
];

/// The font properties that count for text.
#[derive(Clone, PartialEq)]
pub(crate) struct Look {
    pub family: String,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    pub spacing: f32,
    anchor: Anchor,
    baseline: Baseline,
    keeps_spaces: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy, PartialEq)]
enum Baseline {
    Letters,
    Middle,
    Central,
    Hanging,
    Top,
    Bottom,
}

impl Look {
    pub fn new(family: &str, size: f32, weight: u16, italic: bool, spacing: f32) -> Self {
        Self {
            family: family.into(), size, weight, italic, spacing,
            anchor: Anchor::Start, baseline: Baseline::Letters, keeps_spaces: false,
        }
    }

    /// Take over what the style sheets of the page changed on an element,
    /// compared with the element around it.
    fn follow(&mut self, own: &Look, around: &Look) {
        if own.family != around.family {
            self.family = own.family.clone();
        }
        if own.size != around.size {
            self.size = own.size;
        }
        if own.weight != around.weight {
            self.weight = own.weight;
        }
        if own.italic != around.italic {
            self.italic = own.italic;
        }
        if own.spacing != around.spacing {
            self.spacing = own.spacing;
        }
    }

    fn set(&mut self, name: &str, value: &str, em: f32) {
        let value = value.trim();
        match name {
            "font-family" if value != "inherit" => self.family = value.into(),
            "font-size" => {
                if let Some(size) = value.strip_suffix('%').and_then(|part| part.trim().parse::<f32>().ok()) {
                    self.size = em * size / 100.0;
                } else if let Some(size) = signed_length(value, em).filter(|size| *size >= 0.0) {
                    self.size = size;
                }
            }
            "font-weight" => match value {
                "normal" => self.weight = 400,
                "bold" => self.weight = 700,
                "bolder" => self.weight = if self.weight < 350 { 400 } else if self.weight < 550 { 700 } else { 900 },
                "lighter" => self.weight = if self.weight < 550 { 100 } else if self.weight < 750 { 400 } else { 700 },
                _ => self.weight = value.parse().unwrap_or(self.weight),
            },
            "font-style" if value != "inherit" => self.italic = value.starts_with("italic") || value.starts_with("oblique"),
            "font" => self.set_font(value, em),
            "letter-spacing" => self.spacing = signed_length(value, self.size).unwrap_or(0.0),
            "text-anchor" => match value {
                "start" => self.anchor = Anchor::Start,
                "middle" => self.anchor = Anchor::Middle,
                "end" => self.anchor = Anchor::End,
                _ => {}
            },
            "dominant-baseline" | "alignment-baseline" => match value {
                "middle" => self.baseline = Baseline::Middle,
                "central" => self.baseline = Baseline::Central,
                "hanging" => self.baseline = Baseline::Hanging,
                "text-before-edge" | "before-edge" | "text-top" => self.baseline = Baseline::Top,
                "text-after-edge" | "after-edge" | "text-bottom" | "ideographic" => self.baseline = Baseline::Bottom,
                "auto" | "alphabetic" | "baseline" => self.baseline = Baseline::Letters,
                _ => {}
            },
            "xml:space" => self.keeps_spaces = value == "preserve",
            "white-space" => self.keeps_spaces = value.starts_with("pre") || value == "break-spaces",
            _ => {}
        }
    }

    /// `font: italic bold 12px/30px Georgia, serif`
    fn set_font(&mut self, value: &str, em: f32) {
        let (mut weight, mut italic) = (400, false);
        let mut rest = value;
        while let Some(word) = rest.split_ascii_whitespace().next() {
            let after = rest.trim_start()[word.len()..].trim_start();
            match word {
                "bold" => weight = 700,
                "italic" | "oblique" => italic = true,
                _ => {
                    if let Ok(number) = word.parse::<u16>() {
                        weight = number;
                    } else if word.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
                        if after.is_empty() {
                            return;
                        }
                        (self.weight, self.italic, self.family) = (weight, italic, after.into());
                        self.set("font-size", word.split('/').next().unwrap_or(word), em);
                        return;
                    }
                }
            }
            rest = after;
        }
    }
}

struct Rule {
    /// Ancestors first, the element itself last.
    selector: Vec<Compound>,
    order: usize,
    body: String,
}

#[derive(Default)]
struct Compound {
    tag: String,
    id: String,
    classes: Vec<String>,
}

/// An open element.
struct Frame {
    name: String,
    id: String,
    classes: Vec<String>,
    look: Look,
}

impl Compound {
    fn parse(text: &str) -> Option<Self> {
        let mut made = Self::default();
        let mut rest = text;
        while !rest.is_empty() {
            let kind = rest.chars().next().filter(|c| matches!(c, '.' | '#'));
            let from = kind.map_or(0, char::len_utf8);
            let end = rest[from..].find(['.', '#']).map_or(rest.len(), |at| from + at);
            let name = &rest[from..end];
            if name.is_empty() || name.contains([':', '[', '+', '~']) {
                return None;
            }
            match kind {
                Some('.') => made.classes.push(name.into()),
                Some(_) => made.id = name.into(),
                None if name == "*" => {}
                None => made.tag = name.to_ascii_lowercase(),
            }
            rest = &rest[end..];
        }
        Some(made)
    }

    fn matches(&self, element: &Frame) -> bool {
        (self.tag.is_empty() || self.tag == element.name) && (self.id.is_empty() || self.id == element.id)
            && self.classes.iter().all(|class| element.classes.contains(class))
    }
}

impl Rule {
    fn matches(&self, element: &Frame, around: &[Frame]) -> bool {
        let Some((own, before)) = self.selector.split_last() else { return false };
        if !own.matches(element) {
            return false;
        }
        let mut left = around.iter().rev();
        before.iter().rev().all(|wanted| left.any(|frame| wanted.matches(frame)))
    }
}

/// The rules of the drawing's own style sheets, weakest first.
fn rules(svg: &str) -> Vec<Rule> {
    let mut rules = Vec::new();
    let mut rest = svg;
    while let Some(at) = rest.find("<style") {
        rest = &rest[at..];
        let Some(from) = rest.find('>') else { break };
        let end = rest.find("</style").unwrap_or(rest.len());
        if from < end {
            read_rules(&rest[from + 1..end], &mut rules);
        }
        rest = &rest[end.max(6)..];
    }
    rules.sort_by_key(|rule| rule.order);
    rules
}

fn read_rules(css: &str, rules: &mut Vec<Rule>) {
    let css = css.replace("<![CDATA[", "").replace("]]>", "");
    let mut plain = String::with_capacity(css.len());
    let mut rest = &css[..];
    while let Some((before, after)) = rest.split_once("/*") {
        plain.push_str(before);
        rest = after.split_once("*/").map_or("", |parts| parts.1);
    }
    plain.push_str(rest);
    let mut rest = &plain[..];
    while let Some(open) = rest.find('{') {
        let mut depth = 0;
        let close = rest[open..].bytes().position(|byte| {
            depth += match byte { b'{' => 1, b'}' => -1, _ => 0 };
            depth == 0
        }).map_or(rest.len(), |at| open + at);
        let prelude = rest[..open].trim();
        if !prelude.contains('@') {
            for selector in prelude.split(',') {
                let parts: Option<Vec<_>> = selector.split(|c: char| c.is_ascii_whitespace() || c == '>')
                    .filter(|part| !part.is_empty()).map(Compound::parse).collect();
                let Some(selector) = parts.filter(|parts| !parts.is_empty()) else { continue };
                let strength: usize = selector.iter()
                    .map(|part| part.id.len().min(1) * 10_000 + part.classes.len() * 100 + part.tag.len().min(1)).sum();
                rules.push(Rule { selector, order: strength, body: rest[open + 1..close].into() });
            }
        }
        rest = rest.get(close + 1..).unwrap_or("");
    }
}

/// An element inside of a text, with positions for its letters.
struct Span {
    name: String,
    look: Look,
    /// Attributes for the shapes of its letters.
    paints: String,
    places: [Vec<f32>; 4],
    seen: usize,
}

struct Letter {
    letter: char,
    /// x, y, dx, dy
    places: [Option<f32>; 4],
    span: usize,
}

type Known = BTreeMap<(u32, char), Option<libfont_client::Outline>>;

/// The drawing with shapes in place of its texts, or nothing if there are
/// none. `around` holds for the root; `page` tells the look of an element of
/// the page and that of the element around it.
pub(crate) fn outlined(svg: &str, around: Look, page: &dyn Fn(usize) -> Option<(Look, Look)>) -> Option<String> {
    if svg.len() > LIMIT || !svg.contains("<text") {
        return None;
    }
    let rules = rules(svg);
    let mut out = String::with_capacity(svg.len() * 2);
    let (mut copied, mut pos) = (0, 0);
    let mut open: Vec<Frame> = Vec::new();
    let mut known = Known::new();
    let mut viewport = (100.0, 100.0);
    while let Some(at) = svg[pos..].find('<') {
        let start = pos + at;
        pos = start + 1;
        if let Some(end) = skipped(svg, start) {
            pos = end;
            continue;
        }
        if svg[pos..].starts_with('/') {
            pos += svg[pos..].find('>')? + 1;
            open.pop();
            continue;
        }
        let (name, attrs, closed) = open_tag(svg, &mut pos)?;
        if open.is_empty() {
            let view_box = attribute(&attrs, "viewbox").map(numbers).filter(|numbers| numbers.len() == 4);
            let size = |name| attribute(&attrs, name).and_then(|value| signed_length(value, 16.0));
            viewport = view_box.map_or_else(|| (size("width").unwrap_or(300.0), size("height").unwrap_or(150.0)), |v| (v[2], v[3]));
        }
        let look = open.last().map_or(&around, |frame| &frame.look).clone();
        let frame = frame(name, &attrs, look, &rules, &open, page, &mut |_, _| {});
        if frame.name != "text" {
            if !closed {
                if open.len() >= DEPTH {
                    return None;
                }
                open.push(frame);
            }
            continue;
        }
        let end = if closed { pos } else { end_of(svg, pos)? };
        out.push_str(&svg[copied..start]);
        if !closed {
            draw(svg, start, end, &open, &around, &rules, page, viewport, &mut known, &mut out);
        }
        (copied, pos) = (end, end);
        if out.len() > 4 * LIMIT {
            return None;
        }
    }
    out.push_str(&svg[copied..]);
    Some(out)
}

/// End of a comment, a processing instruction or a style sheet at `start`.
fn skipped(svg: &str, start: usize) -> Option<usize> {
    let rest = &svg[start..];
    let end = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>"), ("<!", ">"), ("<style", "</style>"), ("<script", "</script>")]
        .iter().find(|(begin, _)| rest.starts_with(begin))?.1;
    let tag = rest.find('>').map_or(rest.len(), |at| at + 1);
    if rest.starts_with("<s") && rest[..tag].ends_with("/>") {
        return Some(start + tag);
    }
    Some(rest.find(end).map_or(svg.len(), |at| start + at + end.len()))
}

fn open_tag(svg: &str, pos: &mut usize) -> Option<(String, Vec<(String, String)>, bool)> {
    let end = svg[*pos..].find(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>'))?;
    let name = svg[*pos..*pos + end].to_ascii_lowercase();
    *pos += end;
    let (attrs, closed) = crate::html::parse_attrs(svg.as_bytes(), pos);
    Some((name.strip_prefix("svg:").map_or(name.clone(), String::from), attrs, closed))
}

/// Position behind the end tag of the text whose content starts at `pos`.
fn end_of(svg: &str, pos: usize) -> Option<usize> {
    let mut from = pos;
    loop {
        let at = from + svg[from..].find("</")?;
        let rest = svg[at + 2..].strip_prefix("svg:").unwrap_or(&svg[at + 2..]);
        from = at + 2;
        if rest.strip_prefix("text").is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric())) {
            return Some(at + svg[at..].find('>')? + 1);
        }
    }
}

fn attribute<'a>(attrs: &'a [(String, String)], wanted: &str) -> Option<&'a str> {
    attrs.iter().find(|(name, _)| name == wanted).map(|(_, value)| value.as_str())
}

fn numbers(text: &str) -> Vec<f32> {
    text.split([' ', ',', '\n', '\t', '\r']).filter_map(|part| part.parse().ok()).collect()
}

/// The element with its look. `visit` gets all declarations, weakest first.
fn frame(
    name: String, attrs: &[(String, String)], look: Look, rules: &[Rule], around: &[Frame],
    page: &dyn Fn(usize) -> Option<(Look, Look)>, visit: &mut dyn FnMut(&str, &str),
) -> Frame {
    let em = look.size;
    let mut frame = Frame {
        name, look,
        id: attribute(attrs, "id").unwrap_or_default().into(),
        classes: attribute(attrs, "class").unwrap_or_default().split_ascii_whitespace().map(String::from).collect(),
    };
    let mut look = frame.look.clone();
    let mut set = |name: &str, value: &str| {
        look.set(name, value, em);
        visit(name, value);
    };
    for (name, value) in attrs {
        set(name, value);
    }
    let mut declare = |text: &str| crate::css::visit_declarations(text, |name, value| {
        set(&name.to_ascii_lowercase(), crate::css::strip_important(value).0);
    });
    for rule in rules.iter().filter(|rule| rule.matches(&frame, around)) {
        declare(&rule.body);
    }
    if let Some(style) = attribute(attrs, "style") {
        declare(style);
    }
    if let Some((own, outer)) = attribute(attrs, NODE).and_then(|id| page(id.parse().ok()?)) {
        look.follow(&own, &outer);
    }
    frame.look = look;
    frame
}

/// Append the shapes of the text element between `start` and `end`.
fn draw(
    svg: &str, start: usize, end: usize, open: &[Frame], around: &Look, rules: &[Rule],
    page: &dyn Fn(usize) -> Option<(Look, Look)>, viewport: (f32, f32), known: &mut Known, out: &mut String,
) {
    let mut pos = start;
    let mut spans: Vec<Span> = Vec::new();
    let mut nested: Vec<usize> = Vec::new();
    let mut letters: Vec<Letter> = Vec::new();
    let mut transform = String::new();
    while pos < end {
        let rest = &svg[pos..end];
        if !rest.starts_with('<') {
            let until = rest.find('<').unwrap_or(rest.len());
            if let Some(&span) = nested.last() {
                read_letters(&rest[..until], span, &nested, &mut spans, &mut letters);
            }
            pos += until;
            continue;
        }
        if let Some(cdata) = rest.strip_prefix("<![CDATA[") {
            let until = cdata.find("]]>").unwrap_or(cdata.len());
            if let Some(&span) = nested.last() {
                for letter in cdata[..until].chars() {
                    add_letter(letter, span, &nested, &mut spans, &mut letters);
                }
            }
            pos += 9 + until + 3;
            continue;
        }
        if let Some(behind) = skipped(svg, pos) {
            pos = behind;
            continue;
        }
        if rest.starts_with("</") {
            pos += rest.find('>').unwrap_or(rest.len()) + 1;
            nested.pop();
            continue;
        }
        pos += 1;
        let Some((name, attrs, closed)) = open_tag(svg, &mut pos) else { return };
        // Text along a path is not laid out. Descriptions never show.
        if !closed && matches!(name.as_str(), "textpath" | "title" | "desc") {
            pos = svg[pos..end].find("</").map_or(end, |at| pos + at);
            pos += svg[pos..end].find('>').map_or(0, |at| at + 1);
            continue;
        }
        let outer = nested.last().map(|&span| &spans[span]);
        let look = outer.map_or_else(|| open.last().map_or(around, |frame| &frame.look), |span| &span.look).clone();
        let mut paints: Vec<(&str, String)> = Vec::new();
        let made = frame(name, &attrs, look, rules, open, page, &mut |name, value| {
            if let Some(name) = PAINTS.into_iter().find(|paint| *paint == name) {
                paints.retain(|(known, _)| *known != name);
                paints.push((name, value.into()));
            }
        });
        let mut text = outer.filter(|span| span.name != "text").map(|span| span.paints.clone()).unwrap_or_default();
        for (name, value) in &paints {
            // The innermost element counts, and XML allows a name only once.
            if let Some(at) = text.find(&format!(" {name}=\"")) {
                let end = text[at..].match_indices('"').nth(1).map_or(text.len(), |(quote, _)| at + quote + 1);
                text.replace_range(at..end, "");
            }
            text.push_str(&format!(" {name}=\""));
            crate::inline_svg::escape_xml(value, &mut text);
            text.push('"');
        }
        if made.name == "text" {
            transform = attribute(&attrs, "transform").unwrap_or_default().into();
        }
        let em = made.look.size;
        let places = [("x", viewport.0), ("y", viewport.1), ("dx", viewport.0), ("dy", viewport.1)].map(|(name, whole)| {
            attribute(&attrs, name).unwrap_or_default().split([' ', ',', '\n', '\t', '\r']).filter(|part| !part.is_empty())
                .map(|part| match part.strip_suffix('%') {
                    Some(percent) => percent.parse::<f32>().unwrap_or(0.0) * whole / 100.0,
                    None => signed_length(part, em).unwrap_or(0.0),
                }).collect::<Vec<_>>()
        });
        if !closed {
            nested.push(spans.len());
        }
        spans.push(Span { name: made.name, look: made.look, paints: text, places, seen: 0 });
    }
    if letters.last().is_some_and(|last| last.letter == ' ' && !spans[last.span].look.keeps_spaces) {
        letters.pop();
    }
    let Some(whole) = spans.first().filter(|_| !letters.is_empty()) else { return };
    out.push_str("<g");
    out.push_str(&whole.paints);
    if !transform.is_empty() {
        out.push_str(" transform=\"");
        crate::inline_svg::escape_xml(&transform, out);
        out.push('"');
    }
    out.push('>');
    place(&spans, &letters, known, out);
    out.push_str("</g>");
}

fn read_letters(text: &str, span: usize, nested: &[usize], spans: &mut [Span], letters: &mut Vec<Letter>) {
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let (letter, len) = if first == '&' {
            let (letter, len) = crate::html::decode_entity(&rest.as_bytes()[1..], false);
            (letter, len + 1)
        } else {
            (first, first.len_utf8())
        };
        rest = rest.get(len..).unwrap_or("");
        add_letter(letter, span, nested, spans, letters);
    }
}

fn add_letter(letter: char, span: usize, nested: &[usize], spans: &mut [Span], letters: &mut Vec<Letter>) {
    let letter = if matches!(letter, '\n' | '\r' | '\t') { ' ' } else { letter };
    if letter == ' ' && !spans[span].look.keeps_spaces && letters.last().is_none_or(|last| last.letter == ' ') {
        return;
    }
    let mut places = [None; 4];
    for &at in nested {
        let span = &mut spans[at];
        for (place, given) in places.iter_mut().zip(&span.places) {
            *place = given.get(span.seen).copied().or(*place);
        }
        span.seen += 1;
    }
    letters.push(Letter { letter, places, span });
}

/// Set the letters one after the other and write their outlines.
fn place(spans: &[Span], letters: &[Letter], known: &mut Known, out: &mut String) {
    let fonts: Vec<(u32, bool, f32)> = spans.iter().map(|span| {
        let look = &span.look;
        let font = Some(look.family.as_str()).filter(|family| !family.is_empty())
            .and_then(|family| crate::lookup_web_font_variant(family, u32::from(look.weight), look.italic)).unwrap_or(0);
        let bold = look.weight >= 600;
        let id = crate::layout::resolve_font_id(font, bold, look.italic);
        (id, crate::font_synthesis(font, bold, look.italic).italic, baseline(look, font))
    }).collect();
    let mut advance = |letter: &Letter| {
        let (font, _, _) = fonts[letter.span];
        let look = &spans[letter.span].look;
        let width = [font, 0].into_iter().find_map(|font| {
            outline(known, font, letter.letter).map(|shape| shape.advance as f32 / shape.units_per_em.max(1) as f32)
        });
        width.unwrap_or(0.5) * look.size + look.spacing
    };
    let mut positions: Vec<(f32, f32)> = Vec::with_capacity(letters.len());
    let (mut x, mut y) = (0.0, 0.0);
    let (mut chunk, mut chunk_x) = (0, 0.0);
    let mut align = |from: usize, positions: &mut [(f32, f32)], width: f32| {
        let Some(first) = letters.get(from) else { return };
        let shift = match spans[first.span].look.anchor {
            Anchor::Start => return,
            Anchor::Middle => width / 2.0,
            Anchor::End => width,
        };
        for position in &mut positions[from..] {
            position.0 -= shift;
        }
    };
    for (index, letter) in letters.iter().enumerate() {
        let [at_x, at_y, dx, dy] = letter.places;
        if at_x.is_some() || at_y.is_some() {
            align(chunk, &mut positions, x - chunk_x);
            x = at_x.unwrap_or(x);
            y = at_y.unwrap_or(y);
            (chunk, chunk_x) = (index, x);
        }
        x += dx.unwrap_or(0.0);
        y += dy.unwrap_or(0.0);
        positions.push((x, y));
        x += advance(letter);
    }
    align(chunk, &mut positions, x - chunk_x);
    let mut from = 0;
    while from < letters.len() {
        let span = letters[from].span;
        let count = letters[from..].iter().take_while(|letter| letter.span == span).count();
        let (font, slanted, shift) = fonts[span];
        let size = spans[span].look.size;
        let mut path = String::new();
        for (letter, (x, y)) in letters[from..from + count].iter().zip(&positions[from..]) {
            for font in [font, 0] {
                if let Some(shape) = outline(known, font, letter.letter) {
                    write_shape(shape, (*x, *y + shift), size, slanted, &mut path);
                    break;
                }
            }
        }
        from += count;
        if path.is_empty() {
            continue;
        }
        out.push_str("<path");
        if spans[span].name != "text" {
            out.push_str(&spans[span].paints);
        }
        out.push_str(" d=\"");
        out.push_str(&path);
        out.push_str("\"/>");
    }
}

fn outline(known: &mut Known, font: u32, letter: char) -> Option<&libfont_client::Outline> {
    known.entry((font, letter)).or_insert_with(|| libfont_client::outline(font, letter)).as_ref()
}

/// How far the letters go down so that their chosen line is at the position.
fn baseline(look: &Look, font: u32) -> f32 {
    if look.baseline == Baseline::Letters {
        return 0.0;
    }
    let (height, ascent) = crate::layout::font_metrics(crate::style::FontSize::pixels(100), font, look.weight >= 600, look.italic);
    let (ascent, descent) = (ascent as f32 / 100.0, (height - ascent) as f32 / 100.0);
    look.size * match look.baseline {
        Baseline::Letters => 0.0,
        // Half the height of an `x`.
        Baseline::Middle => 0.26,
        Baseline::Central => (ascent - descent) / 2.0,
        Baseline::Hanging => ascent * 0.8,
        Baseline::Top => ascent,
        Baseline::Bottom => -descent,
    }
}

/// Curves of a font: a point off the curve bends the line between the points
/// before and after it; between two of them the middle is on the curve.
fn write_shape(shape: &libfont_client::Outline, at: (f32, f32), size: f32, slanted: bool, path: &mut String) {
    let scale = size / shape.units_per_em.max(1) as f32;
    let digits = if size < 4.0 { 4 } else { 2 };
    let mut write = |command: char, points: &[(f32, f32)]| {
        path.push(command);
        for (n, (x, y)) in points.iter().enumerate() {
            let lean = if slanted { y * 0.2 } else { 0.0 };
            if n > 0 {
                path.push(' ');
            }
            path.push_str(&format!("{:.*} {:.*}", digits, at.0 + (x + lean) * scale, digits, at.1 - y * scale));
        }
    };
    let middle = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    for contour in shape.points.split_inclusive(|point| point[2] & 2 != 0) {
        let point = |n: usize| {
            let [x, y, flags] = contour[n % contour.len()];
            ((x as f32, y as f32), flags & 1 != 0)
        };
        if contour.len() < 2 {
            continue;
        }
        let begin = (0..contour.len()).find(|&n| point(n).1);
        let (first, from) = match begin {
            Some(n) => (point(n).0, n + 1),
            None => (middle(point(contour.len() - 1).0, point(0).0), 0),
        };
        write('M', &[first]);
        let count = contour.len() - usize::from(begin.is_some());
        let mut n = 0;
        while n < count {
            let (here, on) = point(from + n);
            n += 1;
            if on {
                write('L', &[here]);
                continue;
            }
            let end = if n == count {
                first
            } else {
                let (next, on) = point(from + n);
                if on {
                    n += 1;
                    next
                } else {
                    middle(here, next)
                }
            };
            write('Q', &[here, end]);
        }
        write('Z', &[]);
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    /// The letters of the tests are boxes, half as wide as high.
    fn shapes(svg: &str) -> String {
        outlined(svg, Look::new("", 16.0, 400, false, 0.0), &|_| None).unwrap_or_default()
    }

    fn starts(svg: &str) -> Vec<String> {
        shapes(svg).split('M').skip(1).map(|part| part.split('L').next().unwrap_or("").into()).collect()
    }

    #[test]
    fn letters_become_shapes_at_their_place() {
        assert_eq!(starts("<svg><text x='10' y='20' font-size='10'> a \n b </text></svg>"), ["10.00 20.00", "20.00 20.00"]);
        assert_eq!(starts("<svg><text x='10 30' y='20' font-size='10'>ab<tspan x='5' dy='1em'>c</tspan></text></svg>"),
            ["10.00 20.00", "30.00 20.00", "5.00 30.00"]);
    }

    #[test]
    fn the_anchor_counts_for_each_chunk() {
        assert_eq!(starts("<svg viewBox='0 0 200 100'><g text-anchor='middle' font-size='10'><text x='50%' y='7'>ab</text></g></svg>"),
            ["95.00 7.00", "100.00 7.00"]);
        assert_eq!(starts("<svg><style>.e{text-anchor:end;font:10px serif}</style><text class='e' x='100'>ab</text></svg>"),
            ["90.00 0.00", "95.00 0.00"]);
    }

    #[test]
    fn paints_and_transforms_stay_with_the_shapes() {
        let svg = shapes("<svg><style>text{fill:red}</style><text transform='scale(2)'>a<tspan fill='blue'>b</tspan></text><rect/></svg>");
        assert!(svg.contains("<g fill=\"red\" transform=\"scale(2)\"><path d="), "{svg}");
        assert!(svg.contains("<path fill=\"blue\" d="), "{svg}");
        assert!(svg.ends_with("</g><rect/></svg>"), "{svg}");
        assert!(outlined("<svg><rect/></svg>", Look::new("", 16.0, 400, false, 0.0), &|_| None).is_none());
    }
}
