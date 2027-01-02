//! `styles.xml`: how cells look.
use super::{colour::Palette, tag::{finite, flag, hundredths, number}, text, NAMES};
use crate::formats;
use alloc::{collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use libopc::{xml::{Event, Reader, Tag}, Error, Package};
use libsheet::{sheet::Look, style::{Across, Border, Borders, Colour, Down, Font, Stroke, Style, StyleId, Underline}, Workbook};

#[derive(Default)]
pub struct Styles {
    pub palette: Palette,
    /// The number in a cell is the place in this list
    pub cells: Vec<StyleId>,
    /// Looks of conditional formats
    pub looks: Vec<Look>,
    /// Something that the model has no place for: patterns, diagonals, fonts that shrink
    pub simplified: bool,
}

/// Only what the element names, so it fits cells and conditional formats.
#[derive(Clone, Default)]
struct FontPart {
    name: Option<Arc<str>>,
    size: Option<u32>,
    bold: Option<bool>,
    italic: Option<bool>,
    strike: Option<bool>,
    underline: Option<Underline>,
    colour: Option<Colour>,
}

impl FontPart {
    fn font(&self) -> Font {
        Font {
            name: self.name.clone().unwrap_or_default(),
            size: self.size.unwrap_or(1100),
            bold: self.bold.unwrap_or(false),
            italic: self.italic.unwrap_or(false),
            strike: self.strike.unwrap_or(false),
            underline: self.underline.unwrap_or_default(),
            colour: self.colour,
        }
    }
}

#[derive(Clone, Default)]
struct Fill {
    front: Option<Colour>,
    back: Option<Colour>,
    pattern: Option<bool>,
}

/// Lists of this length are no styles any more but an attack.
const MOST: usize = 65_536;

pub fn read(package: &Package, part: Option<&str>, palette: Palette, book: &mut Workbook) -> Result<Styles, Error> {
    let mut styles = Styles { palette, ..Styles::default() };
    let Some(part) = part else { return Ok(styles) };
    let text = text(package, part)?;
    read_indexed(&text, &mut styles.palette)?;
    let mut formats: BTreeMap<u32, Arc<str>> = BTreeMap::new();
    let (mut fonts, mut fills, mut borders) = (Vec::new(), Vec::new(), Vec::new());
    let mut reader = Reader::new(&text, NAMES);
    let mut list = "";
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        if reader.depth() <= 2 {
            list = tag.key().1;
            continue;
        }
        if fonts.len().max(fills.len()).max(borders.len()).max(styles.cells.len()).max(styles.looks.len()) > MOST {
            return Err(Error::TooLarge);
        }
        match (list, tag.key()) {
            ("numFmts", ("x", "numFmt")) => {
                if let (Some(id), Some(code)) = (number(&tag, "numFmtId"), tag.attr("", "formatCode")) {
                    formats.insert(id, Arc::from(code));
                }
            }
            ("fonts", ("x", "font")) => fonts.push(font(&mut reader, &styles.palette)?.font()),
            ("fills", ("x", "fill")) => fills.push(fill(&mut reader, &mut styles)?),
            ("borders", ("x", "border")) => borders.push(border(&tag, &mut reader, &mut styles)?),
            ("cellXfs", ("x", "xf")) => {
                let style = cell(&tag, &mut reader, &fonts, &fills, &borders, &formats)?;
                if styles.cells.is_empty() {
                    book.styles.set_default(style);
                    styles.cells.push(StyleId(0));
                } else {
                    styles.cells.push(book.styles.id(style));
                }
            }
            ("dxfs", ("x", "dxf")) => {
                let look = look(&mut reader, &mut styles)?;
                styles.looks.push(look);
            }
            _ => reader.skip()?,
        }
    }
    Ok(styles)
}

/// The list of own colours stands at the end but counts for everything before it.
fn read_indexed(text: &str, palette: &mut Palette) -> Result<(), Error> {
    if !text.contains("indexedColors") {
        return Ok(());
    }
    let mut reader = Reader::new(text, NAMES);
    while let Some(event) = reader.more()? {
        if let Event::Start(tag) = event {
            if tag.key() == ("x", "rgbColor") {
                palette.add_indexed(&tag);
            }
        }
    }
    Ok(())
}

/// The font of a part of a text, `rPr`.
pub fn run(reader: &mut Reader, palette: &Palette) -> Result<Font, Error> {
    Ok(font(reader, palette)?.font())
}

fn font(reader: &mut Reader, palette: &Palette) -> Result<FontPart, Error> {
    let outside = reader.depth() - 1;
    let mut font = FontPart::default();
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        match tag.key().1 {
            "name" | "rFont" => font.name = tag.attr("", "val").map(Arc::from),
            "sz" => font.size = finite(&tag, "val").map(hundredths).filter(|size| *size > 0),
            "b" => font.bold = Some(flag(&tag, "val", true)),
            "i" => font.italic = Some(flag(&tag, "val", true)),
            "strike" => font.strike = Some(flag(&tag, "val", true)),
            "u" => {
                font.underline = Some(match tag.attr("", "val") {
                    Some("none") => Underline::None,
                    Some("double" | "doubleAccounting") => Underline::Double,
                    _ => Underline::Single,
                });
            }
            "color" => font.colour = palette.colour(&tag),
            _ => {}
        }
    }
    Ok(font)
}

fn fill(reader: &mut Reader, styles: &mut Styles) -> Result<Fill, Error> {
    let outside = reader.depth() - 1;
    let mut fill = Fill::default();
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        match tag.key().1 {
            "patternFill" => match tag.attr("", "patternType") {
                None => {}
                Some("none") => fill.pattern = Some(false),
                Some("solid") => fill.pattern = Some(true),
                // The two places at the start of every list hold `none` and this one.
                Some("gray125") => {
                    fill.pattern = Some(false);
                    styles.simplified = styles.simplified || reader.depth() != outside + 2;
                }
                Some(_) => {
                    fill.pattern = Some(true);
                    styles.simplified = true;
                }
            },
            "fgColor" => fill.front = styles.palette.colour(&tag),
            "bgColor" => fill.back = styles.palette.colour(&tag),
            // A gradient becomes its first colour.
            "gradientFill" => styles.simplified = true,
            "color" if fill.front.is_none() => {
                fill.front = styles.palette.colour(&tag);
                fill.pattern = Some(true);
            }
            _ => {}
        }
    }
    Ok(fill)
}

fn border(tag: &Tag, reader: &mut Reader, styles: &mut Styles) -> Result<Borders, Error> {
    if flag(tag, "diagonalUp", false) || flag(tag, "diagonalDown", false) {
        styles.simplified = true;
    }
    let outside = reader.depth() - 1;
    let mut borders = Borders::default();
    let mut side = None;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        match tag.key().1 {
            "color" => {
                if let Some(border) = side.and_then(|side| self::side(&mut borders, side)).and_then(Option::as_mut) {
                    border.colour = styles.palette.colour(&tag);
                }
            }
            name => {
                side = Some(match name {
                    "start" => "left",
                    "end" => "right",
                    "left" => "left",
                    "right" => "right",
                    "top" => "top",
                    "bottom" => "bottom",
                    _ => "",
                });
                let stroke = tag.attr("", "style").and_then(|style| {
                    Some(match style {
                        "none" => return None,
                        "hair" => Stroke::Hair,
                        "medium" => Stroke::Medium,
                        "thick" => Stroke::Thick,
                        "dotted" => Stroke::Dotted,
                        "dashed" => Stroke::Dashed,
                        "double" => Stroke::Double,
                        "thin" => Stroke::Thin,
                        _ => {
                            styles.simplified = true;
                            Stroke::Dashed
                        }
                    })
                });
                if let Some(place) = side.and_then(|side| self::side(&mut borders, side)) {
                    *place = stroke.map(|stroke| Border { stroke, colour: None });
                }
            }
        }
    }
    Ok(borders)
}

fn side<'a>(borders: &'a mut Borders, name: &str) -> Option<&'a mut Option<Border>> {
    Some(match name {
        "left" => &mut borders.left,
        "right" => &mut borders.right,
        "top" => &mut borders.top,
        "bottom" => &mut borders.bottom,
        _ => return None,
    })
}

fn cell(tag: &Tag, reader: &mut Reader, fonts: &[Font], fills: &[Fill], borders: &[Borders], formats: &BTreeMap<u32, Arc<str>>) -> Result<Style, Error> {
    let mut style = Style::default();
    if let Some(font) = number(tag, "fontId").and_then(|n: usize| fonts.get(n)) {
        style.font = font.clone();
    }
    if let Some(fill) = number(tag, "fillId").and_then(|n: usize| fills.get(n)) {
        style.fill = fill.front.filter(|_| fill.pattern == Some(true));
    }
    if let Some(borders) = number(tag, "borderId").and_then(|n: usize| borders.get(n)) {
        style.borders = *borders;
    }
    if let Some(id) = number(tag, "numFmtId") {
        style.format = format(id, formats);
    }
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        match tag.key().1 {
            "alignment" => align(&tag, &mut style),
            "protection" => {
                style.locked = flag(&tag, "locked", true);
                style.hide_formula = flag(&tag, "hidden", false);
            }
            _ => {}
        }
    }
    Ok(style)
}

fn format(id: u32, formats: &BTreeMap<u32, Arc<str>>) -> Arc<str> {
    formats.get(&id).cloned().unwrap_or_else(|| Arc::from(formats::built_in(id).unwrap_or("General")))
}

fn align(tag: &Tag, style: &mut Style) {
    style.align.across = match tag.attr("", "horizontal") {
        Some("left" | "fill") => Across::Left,
        Some("center" | "centerContinuous") => Across::Centre,
        Some("right") => Across::Right,
        Some("justify" | "distributed") => Across::Justify,
        _ => Across::General,
    };
    style.align.down = match tag.attr("", "vertical") {
        Some("top") => Down::Top,
        Some("center" | "justify" | "distributed") => Down::Middle,
        _ => Down::Bottom,
    };
    style.align.wrap = flag(tag, "wrapText", false);
    style.align.shrink = flag(tag, "shrinkToFit", false);
    style.align.indent = number(tag, "indent").unwrap_or(0);
    // 91 to 180 turn downwards, 255 is one letter below the other.
    style.align.turn = match number(tag, "textRotation").unwrap_or(0u8) {
        up @ 0..=90 => up as i8,
        down @ 91..=180 => (90 - down as i16) as i8,
        _ => 0,
    };
}

fn look(reader: &mut Reader, styles: &mut Styles) -> Result<Look, Error> {
    let outside = reader.depth() - 1;
    let mut look = Look::default();
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        match tag.key() {
            ("x", "font") => {
                let font = font(reader, &styles.palette)?;
                (look.bold, look.italic, look.strike, look.colour) = (font.bold, font.italic, font.strike, font.colour);
                look.underline = font.underline.map(|u| u != Underline::None);
            }
            ("x", "fill") => {
                let fill = fill(reader, styles)?;
                // Here the colour of a full area is the one behind the pattern.
                look.fill = if fill.pattern == Some(false) { None } else { fill.back.or(fill.front) };
            }
            ("x", "border") => look.borders = Some(border(&tag, reader, styles)?),
            ("x", "numFmt") => look.format = tag.attr("", "formatCode").map(Arc::from),
            _ => reader.skip()?,
        }
    }
    Ok(look)
}

/// The looks of conditional formats in a file, their XML, and that of its own table styles.
pub fn looks(package: &Package, part: &str, palette: Palette) -> Result<(Vec<Look>, Vec<String>, Option<String>), Error> {
    // Only for the looks: the styles go into a workbook that nobody sees.
    let looks = read(package, Some(part), palette, &mut Workbook::new())?.looks;
    let text = text(package, part)?;
    let mut reader = Reader::new(&text, NAMES);
    let (mut xml, mut tables) = (Vec::new(), None);
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        match tag.key() {
            ("x", "dxf") => xml.push(reader.capture()?),
            ("x", "tableStyles") => tables = Some(reader.capture()?),
            ("x", "dxfs" | "styleSheet") => {}
            _ => reader.skip()?,
        }
    }
    Ok((looks, xml, tables))
}
