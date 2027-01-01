//! `styles.xml`.
use super::{number, strings::{flag, font_parts}, MAIN};
use crate::{formats, read};
use alloc::{collections::BTreeMap, format, string::{String, ToString}, sync::Arc, vec::Vec};
use libopc::{xml::Writer, Error, Package};
use libsheet::{sheet::Look, style::{Across, Border, Borders, Colour, Down, Font, Stroke, Style}, Workbook};

/// Looks of conditional formats. Those of the original file keep their numbers, because kept
/// parts such as tables name them.
#[derive(Default)]
pub struct Looks {
    old: Vec<Look>,
    /// The XML of `old`, and own styles of tables
    xml: Vec<String>,
    tables: Option<String>,
    new: Vec<Look>,
}

impl Looks {
    pub fn of(package: Option<&Package>) -> Result<Looks, Error> {
        let Some(package) = package else { return Ok(Looks::default()) };
        let (old, xml, tables) = read::looks(package)?;
        Ok(Looks { old, xml, tables, new: Vec::new() })
    }
    pub fn number(&mut self, look: &Look) -> Option<usize> {
        if *look == Look::default() {
            return None;
        }
        if let Some(place) = self.old.iter().chain(&self.new).position(|old| old == look) {
            return Some(place);
        }
        self.new.push(look.clone());
        Some(self.old.len() + self.new.len() - 1)
    }
}

/// Equal things once, in the order in which they come.
struct Once<T> {
    list: Vec<T>,
    find: BTreeMap<T, usize>,
}

impl<T: Ord + Clone> Once<T> {
    fn new() -> Self {
        Once { list: Vec::new(), find: BTreeMap::new() }
    }
    fn place(&mut self, item: &T) -> usize {
        if let Some(&place) = self.find.get(item) {
            return place;
        }
        self.find.insert(item.clone(), self.list.len());
        self.list.push(item.clone());
        self.list.len() - 1
    }
}

pub fn write(book: &Workbook, looks: &Looks) -> Vec<u8> {
    let (mut fonts, mut fills, mut borders, mut formats) = (Once::<Font>::new(), Once::<Colour>::new(), Once::<Borders>::new(), Once::<Arc<str>>::new());
    borders.place(&Borders::default());
    let cells: Vec<_> = book.styles.all().map(|style| {
        // Places 0 and 1 of the fills are fixed: none and a pattern of dots.
        let fill = style.fill.as_ref().map_or(0, |fill| fills.place(fill) + 2);
        (style, fonts.place(&style.font), fill, borders.place(&style.borders), format_number(&style.format, &mut formats))
    }).collect();
    let look_formats: Vec<_> = looks.new.iter().map(|look| look.format.as_ref().map(|f| format_number(f, &mut formats))).collect();

    let mut out = Writer::new();
    out.start("styleSheet");
    out.attr("xmlns", MAIN);
    if !formats.list.is_empty() {
        list(&mut out, "numFmts", formats.list.len());
        for (place, code) in formats.list.iter().enumerate() {
            out.empty("numFmt", &[("numFmtId", &(FIRST_OWN + place as u32).to_string()), ("formatCode", code)]);
        }
        out.end();
    }
    list(&mut out, "fonts", fonts.list.len());
    for font in &fonts.list {
        out.start("font");
        font_parts(&mut out, font, "name");
        out.end();
    }
    out.end();
    list(&mut out, "fills", fills.list.len() + 2);
    for pattern in ["none", "gray125"] {
        out.start("fill");
        out.empty("patternFill", &[("patternType", pattern)]);
        out.end();
    }
    for fill in &fills.list {
        out.start("fill");
        out.start("patternFill");
        out.attr("patternType", "solid");
        colour(&mut out, "fgColor", fill);
        out.empty("bgColor", &[("indexed", "64")]);
        out.end();
        out.end();
    }
    out.end();
    list(&mut out, "borders", borders.list.len());
    borders.list.iter().for_each(|b| border(&mut out, b, true));
    out.end();
    out.raw("<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>");
    list(&mut out, "cellXfs", cells.len());
    for (style, font, fill, border, format) in cells {
        cell(&mut out, style, [format as usize, font, fill, border]);
    }
    out.end();
    out.raw("<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>");
    list(&mut out, "dxfs", looks.xml.len() + looks.new.len());
    looks.xml.iter().for_each(|xml| out.raw(xml));
    for (look, format) in looks.new.iter().zip(look_formats) {
        self::look(&mut out, look, format);
    }
    out.end();
    if let Some(tables) = &looks.tables {
        out.raw(tables);
    }
    out.finish()
}

/// Lower numbers belong to Excel.
const FIRST_OWN: u32 = 164;

fn format_number(code: &Arc<str>, formats: &mut Once<Arc<str>>) -> u32 {
    formats::number(code).unwrap_or_else(|| FIRST_OWN + formats.place(code) as u32)
}

fn list(out: &mut Writer, name: &str, count: usize) {
    out.start(name);
    out.attr("count", &count.to_string());
}

pub fn colour(out: &mut Writer, name: &str, colour: &Colour) {
    match colour.theme {
        Some(theme) => {
            out.start(name);
            out.attr("theme", &theme.number.to_string());
            if theme.tint != 0 {
                out.attr("tint", &number(f64::from(theme.tint) / 10_000.0));
            }
            out.end();
        }
        None => out.empty(name, &[("rgb", &format!("FF{:06X}", colour.rgb & 0xFF_FFFF))]),
    }
}

/// `whole`: with the sides that have no line, as cells need it.
fn border(out: &mut Writer, borders: &Borders, whole: bool) {
    out.start("border");
    for (name, side) in [("left", &borders.left), ("right", &borders.right), ("top", &borders.top), ("bottom", &borders.bottom)] {
        let Some(Border { stroke, colour: own }) = side else {
            if whole {
                out.empty(name, &[]);
            }
            continue;
        };
        out.start(name);
        out.attr("style", match stroke {
            Stroke::Hair => "hair",
            Stroke::Thin => "thin",
            Stroke::Medium => "medium",
            Stroke::Thick => "thick",
            Stroke::Dotted => "dotted",
            Stroke::Dashed => "dashed",
            Stroke::Double => "double",
        });
        match own {
            Some(own) => colour(out, "color", own),
            None => out.empty("color", &[("auto", "1")]),
        }
        out.end();
    }
    if whole {
        out.empty("diagonal", &[]);
    }
    out.end();
}

fn cell(out: &mut Writer, style: &Style, numbers: [usize; 4]) {
    out.start("xf");
    for (name, number) in ["numFmtId", "fontId", "fillId", "borderId"].into_iter().zip(numbers) {
        out.attr(name, &number.to_string());
    }
    out.attr("xfId", "0");
    for (name, number) in ["applyNumberFormat", "applyFont", "applyFill", "applyBorder"].into_iter().zip(numbers) {
        flag(out, name, number != 0, false);
    }
    let align = &style.align;
    let aligned = *align != Default::default();
    let protected = !style.locked || style.hide_formula;
    flag(out, "applyAlignment", aligned, false);
    flag(out, "applyProtection", protected, false);
    if aligned {
        out.start("alignment");
        match align.across {
            Across::General => {}
            Across::Left => out.attr("horizontal", "left"),
            Across::Centre => out.attr("horizontal", "center"),
            Across::Right => out.attr("horizontal", "right"),
            Across::Justify => out.attr("horizontal", "justify"),
        }
        match align.down {
            Down::Top => out.attr("vertical", "top"),
            Down::Middle => out.attr("vertical", "center"),
            Down::Bottom => {}
        }
        if align.turn != 0 {
            let turn = i16::from(align.turn.clamp(-90, 90));
            out.attr("textRotation", &(if turn < 0 { 90 - turn } else { turn }).to_string());
        }
        flag(out, "wrapText", align.wrap, false);
        if align.indent != 0 {
            out.attr("indent", &align.indent.to_string());
        }
        flag(out, "shrinkToFit", align.shrink, false);
        out.end();
    }
    if protected {
        out.start("protection");
        flag(out, "locked", style.locked, true);
        flag(out, "hidden", style.hide_formula, false);
        out.end();
    }
    out.end();
}

fn look(out: &mut Writer, look: &Look, format: Option<u32>) {
    out.start("dxf");
    if look.bold.or(look.italic).or(look.strike).or(look.underline).is_some() || look.colour.is_some() {
        out.start("font");
        for (name, set) in [("b", look.bold), ("i", look.italic), ("strike", look.strike)] {
            if let Some(on) = set {
                out.empty(name, &[("val", super::bit(on))]);
            }
        }
        if let Some(on) = look.underline {
            out.empty("u", &[("val", if on { "single" } else { "none" })]);
        }
        if let Some(own) = &look.colour {
            colour(out, "color", own);
        }
        out.end();
    }
    if let (Some(id), Some(code)) = (format, &look.format) {
        out.empty("numFmt", &[("numFmtId", &id.to_string()), ("formatCode", code)]);
    }
    if let Some(fill) = &look.fill {
        out.start("fill");
        out.start("patternFill");
        colour(out, "bgColor", fill);
        out.end();
        out.end();
    }
    if let Some(borders) = &look.borders {
        border(out, borders, false);
    }
    out.end();
}
