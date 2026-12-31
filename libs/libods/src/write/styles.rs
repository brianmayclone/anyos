//! Styles of cells, columns, rows and sheets.
use super::{number, points};
use crate::number;
use alloc::{collections::BTreeMap, format, string::{String, ToString}, sync::Arc, vec::Vec};
use libopc::xml::Writer;
use libsheet::{sheet::Look, style::{Across, Border, Borders, Down, Font, Stroke, Style, Underline}, Workbook};

/// Equal things once, in the order in which they come.
pub struct Once<T> {
    pub list: Vec<T>,
    find: BTreeMap<T, usize>,
}

impl<T> Default for Once<T> {
    fn default() -> Self {
        Once { list: Vec::new(), find: BTreeMap::new() }
    }
}

impl<T: Ord + Clone> Once<T> {
    pub fn place(&mut self, item: T) -> usize {
        if let Some(&place) = self.find.get(&item) {
            return place;
        }
        self.find.insert(item.clone(), self.list.len());
        self.list.push(item);
        self.list.len() - 1
    }
}

/// Styles that turn up while the cells are written.
#[derive(Default)]
pub struct Found {
    pub fonts: Once<Font>,
    pub columns: Once<u32>,
    /// Height, and whether it follows the text
    pub rows: Once<(u32, bool)>,
}

pub fn colour(rgb: u32) -> String {
    format!("#{:06x}", rgb & 0xFF_FFFF)
}

/// Names of the fonts, which stand at the start of both files.
pub fn faces(out: &mut Writer, book: &Workbook, more: &[Font]) {
    let mut names = Once::<Arc<str>>::default();
    for font in book.styles.all().map(|style| &style.font).chain(more) {
        names.place(font.name.clone());
    }
    out.start("office:font-face-decls");
    for name in names.list.iter().filter(|name| !name.is_empty()) {
        let quoted = if name.contains(' ') { format!("'{name}'") } else { name.to_string() };
        out.empty("style:font-face", &[("style:name", name), ("svg:font-family", &quoted)]);
    }
    out.end();
}

fn font(out: &mut Writer, font: &Font) {
    out.start("style:text-properties");
    match font.colour {
        Some(own) => out.attr("fo:color", &colour(own.rgb)),
        None => out.attr("style:use-window-font-color", "true"),
    }
    if !font.name.is_empty() {
        out.attr("style:font-name", &font.name);
    }
    out.attr("fo:font-size", &format!("{}pt", number(f64::from(font.size) / 100.0)));
    out.attr("fo:font-weight", if font.bold { "bold" } else { "normal" });
    out.attr("fo:font-style", if font.italic { "italic" } else { "normal" });
    underline(out, font.underline);
    out.attr("style:text-line-through-style", if font.strike { "solid" } else { "none" });
    out.end();
}

fn underline(out: &mut Writer, line: Underline) {
    out.attr("style:text-underline-style", if line == Underline::None { "none" } else { "solid" });
    if line != Underline::None {
        if line == Underline::Double {
            out.attr("style:text-underline-type", "double");
        }
        out.attr("style:text-underline-width", "auto");
        out.attr("style:text-underline-color", "font-color");
    }
}

fn borders(out: &mut Writer, borders: &Borders) {
    for (name, side) in [("fo:border-left", &borders.left), ("fo:border-right", &borders.right), ("fo:border-top", &borders.top), ("fo:border-bottom", &borders.bottom)] {
        out.attr(name, &side.as_ref().map_or_else(|| "none".into(), border));
    }
}

fn border(border: &Border) -> String {
    let line = match border.stroke {
        Stroke::Hair => "0.06pt solid",
        Stroke::Thin => "0.74pt solid",
        Stroke::Medium => "1.76pt solid",
        Stroke::Thick => "2.49pt solid",
        Stroke::Dotted => "0.74pt dotted",
        Stroke::Dashed => "0.74pt dashed",
        Stroke::Double => "1.76pt double-thin",
    };
    format!("{line} {}", colour(border.colour.map_or(0, |own| own.rgb)))
}

/// Number formats by their place, each kind of name in its own file.
pub fn formats(out: &mut Writer, formats: &Once<Arc<str>>, letter: char) {
    for (place, code) in formats.list.iter().enumerate() {
        number::write(out, &format!("{letter}{place}"), code);
    }
}

/// One style of cells with everything it says.
pub fn cell(out: &mut Writer, name: &str, format: &str, style: &Style) {
    out.start("style:style");
    out.attr("style:name", name);
    out.attr("style:family", "table-cell");
    if name != "Default" {
        out.attr("style:parent-style-name", "Default");
    }
    out.attr("style:data-style-name", format);
    let align = &style.align;
    out.start("style:table-cell-properties");
    out.attr("fo:background-color", &style.fill.map_or_else(|| "transparent".into(), |fill| colour(fill.rgb)));
    borders(out, &style.borders);
    out.attr("style:cell-protect", match (style.locked, style.hide_formula) {
        (true, true) => "protected formula-hidden",
        (true, false) => "protected",
        (false, true) => "formula-hidden",
        (false, false) => "none",
    });
    out.attr("style:text-align-source", if align.across == Across::General { "value-type" } else { "fix" });
    out.attr("style:vertical-align", match align.down {
        Down::Top => "top",
        Down::Middle => "middle",
        Down::Bottom => "bottom",
    });
    out.attr("fo:wrap-option", if align.wrap { "wrap" } else { "no-wrap" });
    out.attr("style:shrink-to-fit", if align.shrink { "true" } else { "false" });
    let turn = i32::from(align.turn);
    out.attr("style:rotation-angle", &(if turn < 0 { turn + 360 } else { turn }).to_string());
    out.end();
    out.start("style:paragraph-properties");
    // Also beside "value-type", LibreOffice would take a direction as fixed.
    if let Some(side) = match align.across {
        Across::General => None,
        Across::Left => Some("start"),
        Across::Centre => Some("center"),
        Across::Right => Some("end"),
        Across::Justify => Some("justify"),
    } {
        out.attr("fo:text-align", side);
    }
    out.attr("fo:margin-left", &format!("{}pt", u32::from(align.indent) * 10));
    out.end();
    font(out, &style.font);
    out.end();
}

/// The look of a conditional format: only what it changes.
pub fn look(out: &mut Writer, name: &str, format: Option<usize>, look: &Look) {
    out.start("style:style");
    out.attr("style:name", name);
    out.attr("style:family", "table-cell");
    out.attr("style:parent-style-name", "Default");
    if let Some(format) = format {
        out.attr("style:data-style-name", &format!("L{format}"));
    }
    if look.fill.is_some() || look.borders.is_some() {
        out.start("style:table-cell-properties");
        if let Some(fill) = look.fill {
            out.attr("fo:background-color", &colour(fill.rgb));
        }
        if let Some(own) = &look.borders {
            borders(out, own);
        }
        out.end();
    }
    out.start("style:text-properties");
    if let Some(own) = look.colour {
        out.attr("fo:color", &colour(own.rgb));
    }
    if let Some(bold) = look.bold {
        out.attr("fo:font-weight", if bold { "bold" } else { "normal" });
    }
    if let Some(italic) = look.italic {
        out.attr("fo:font-style", if italic { "italic" } else { "normal" });
    }
    if let Some(on) = look.underline {
        underline(out, if on { Underline::Single } else { Underline::None });
    }
    if let Some(strike) = look.strike {
        out.attr("style:text-line-through-style", if strike { "solid" } else { "none" });
    }
    out.end();
    out.end();
}

/// The styles of everything but cells, found while writing them.
pub fn found(out: &mut Writer, found: &Found) {
    let start = |out: &mut Writer, name: &str, family: &str, properties: &str| {
        out.start("style:style");
        out.attr("style:name", name);
        out.attr("style:family", family);
        out.start(properties);
    };
    for (place, width) in found.columns.list.iter().enumerate() {
        start(out, &format!("co{place}"), "table-column", "style:table-column-properties");
        out.attr("style:column-width", &points(*width));
        out.end();
        out.end();
    }
    for (place, (height, automatic)) in found.rows.list.iter().enumerate() {
        start(out, &format!("ro{place}"), "table-row", "style:table-row-properties");
        out.attr("style:row-height", &points(*height));
        out.attr("style:use-optimal-row-height", if *automatic { "true" } else { "false" });
        out.end();
        out.end();
    }
    for (place, own) in found.fonts.list.iter().enumerate() {
        out.start("style:style");
        out.attr("style:name", &format!("T{place}"));
        out.attr("style:family", "text");
        font(out, own);
        out.end();
    }
}
