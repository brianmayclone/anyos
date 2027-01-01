//! Copy, cut and paste. Other programs get text and an HTML table, this one gets the
//! cells with formulas and formats.
use crate::{app, changed, charts, moved, pictures, question, ui};
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::i18n::t;
use libsheet::{edit::{Clip, What}, show, style::{Across, Underline}, Area, At, SheetId, Style};
use libsheetview::Selection;

/// More cells are not written as text for other programs.
const MOST: u64 = 2_000_000;
/// One copied cell fills larger areas only as far as the sheet is used.
const FILLED: u64 = 200_000;

pub struct Taken {
    cells: Clip,
    pub sheet: SheetId,
    area: Area,
    cut: bool,
    /// The clipboard still holds these cells while this number is the same.
    sequence: Option<u32>,
    text: String,
}

pub fn take(cut: bool) {
    let a = app();
    if a.board.chart.is_some() {
        return charts::take(cut);
    }
    if a.board.picture.is_some() {
        return pictures::take(cut);
    }
    (a.chart_clip, a.picture_clip) = (None, None);
    if a.board.selection.areas.len() > 1 {
        return question::complain(t("Several areas cannot be copied at once."));
    }
    let area = a.board.selection.last();
    // Whole columns end where the filled cells end
    let filled = if area.whole_columns() || area.whole_rows() { a.sheet().used().and_then(|u| u.common(&area)).unwrap_or(Area::cell(area.first)) } else { area };
    if filled.count() as u64 > MOST {
        return question::complain(t("These are too many cells for the clipboard."));
    }
    let (text, html) = (text(filled), html(filled));
    ui::clipboard_set(&text);
    ui::clipboard_set_html(&html);
    a.clip = Some(Taken { cells: a.doc.copy(a.sheet, area), sheet: a.sheet, area, cut, sequence: ui::clipboard_sequence(), text });
    a.board.copied = Some(area);
    moved();
}

pub fn paste(values: bool) {
    let a = app();
    if charts::paste() || pictures::paste() {
        return;
    }
    let target = a.board.selection.last().first;
    // A cut can be moved once
    let own = a.clip.as_ref().filter(|c| c.sequence == ui::clipboard_sequence() && (c.sequence.is_some() || c.text == read()));
    let pasted = if let Some(clip) = own.filter(|c| c.cut) {
        // Every formula follows the cells
        let moved = a.doc.move_cells(clip.sheet, clip.area, a.sheet, target);
        a.board.copied = None;
        a.clip = None;
        match moved {
            Ok(area) => Some(area),
            Err(_) => return question::complain(t("This is not possible here, because cells that belong together would be cut apart or lost.")),
        }
    } else if let Some(clip) = own {
        let cells = &clip.cells;
        // One copied cell fills everything that is selected
        let targets: Vec<Area> = if clip.area.count() == 1 { a.board.selection.areas.clone() } else { vec![Area::cell(target)] };
        let mut last = None;
        for area in targets {
            let area = if area.count() as u64 > FILLED { a.sheet().used().and_then(|u| u.common(&area)).unwrap_or(Area::cell(area.first)) } else { area };
            let what = if values { What::Values } else { What::All };
            let pasted = if clip.area.count() == 1 { a.doc.paste_each(a.sheet, area, cells, what).map(|_| area) } else { a.doc.paste(a.sheet, area.first, cells, what) };
            match pasted {
                Ok(pasted) => last = Some(pasted),
                Err(_) => {
                    // What went well before is a change too
                    changed();
                    return question::complain(t("This is not possible here, because cells that belong together would be cut apart or lost."));
                }
            }
        }
        last
    } else {
        a.board.copied = None;
        a.clip = None;
        let text = read();
        (!text.is_empty()).then(|| a.doc.paste_text(a.sheet, target, text.strip_suffix('\n').unwrap_or(&text), a.grammar))
    };
    if let Some(area) = pasted {
        a.board.selection = Selection::area(area);
        changed();
        a.board.reveal(area.first);
    }
}

fn read() -> String {
    let mut buffer = vec![0u8; 16 << 20];
    let length = (ui::clipboard_get(&mut buffer) as usize).min(buffer.len());
    buffer.truncate(length);
    String::from_utf8(buffer).unwrap_or_default()
}

/// Rows of an area without those that a filter or the user hides.
fn rows(area: Area) -> impl Iterator<Item = u32> {
    let sheet = app().sheet();
    (area.first.row..=area.last.row).filter(|&r| sheet.row(r).is_none_or(|row| !row.hidden && !row.filtered))
}

/// What is seen, with tabs between the cells.
fn text(area: Area) -> String {
    let a = app();
    let mut out = String::new();
    for row in rows(area) {
        for column in area.first.column..=area.last.column {
            if column > area.first.column {
                out.push('\t');
            }
            let text = show::cell(a.doc.book(), a.sheet(), At::new(row, column), a.language).text;
            if text.contains(['\t', '\n', '"']) {
                out.push('"');
                out += &text.replace('"', "\"\"");
                out.push('"');
            } else {
                out += &text;
            }
        }
        out.push('\n');
    }
    out
}

fn html(area: Area) -> String {
    let a = app();
    let (book, sheet) = (a.doc.book(), a.sheet());
    let mut out = String::from("<table cellpadding=\"2\" style=\"border-collapse:collapse\"><colgroup>");
    for column in area.first.column..=area.last.column {
        // 1/96 inch
        out += &format!("<col width=\"{}\">", sheet.width(column) / 9525);
    }
    out += "</colgroup>";
    for row in rows(area) {
        out += "<tr>";
        for column in area.first.column..=area.last.column {
            let at = At::new(row, column);
            let merged = sheet.merged_at(at);
            if merged.is_some_and(|m| m.first != at) {
                continue;
            }
            out += "<td";
            if let Some(m) = merged {
                out += &format!(" colspan=\"{}\" rowspan=\"{}\"", m.columns(), m.rows());
            }
            let shown = show::cell(book, sheet, at, a.language);
            let look = look(book.styles.get(sheet.style(at)), shown.number, shown.colour);
            if !look.is_empty() {
                out += &format!(" style=\"{look}\"");
            }
            out.push('>');
            for c in shown.text.chars() {
                match c {
                    '&' => out += "&amp;",
                    '<' => out += "&lt;",
                    '>' => out += "&gt;",
                    '\n' => out += "<br>",
                    c => out.push(c),
                }
            }
            out += "</td>";
        }
        out += "</tr>";
    }
    out += "</table>";
    out
}
fn look(style: &Style, number: bool, colour: Option<u32>) -> String {
    let mut out = String::new();
    let font = &style.font;
    out += &format!("font-size:{}pt;", font.size as f64 / 100.0);
    if !font.name.is_empty() && !font.name.contains(['"', '\'', ';', '<', '&']) {
        out += &format!("font-family:'{}';", font.name);
    }
    if font.bold {
        out += "font-weight:bold;";
    }
    if font.italic {
        out += "font-style:italic;";
    }
    match (font.underline != Underline::None, font.strike) {
        (true, true) => out += "text-decoration:underline line-through;",
        (true, false) => out += "text-decoration:underline;",
        (false, true) => out += "text-decoration:line-through;",
        _ => {}
    }
    if let Some(colour) = colour.or(font.colour.map(|c| c.rgb)) {
        out += &format!("color:#{:06x};", colour & 0xff_ffff);
    }
    if let Some(fill) = style.fill {
        out += &format!("background:#{:06x};", fill.rgb);
    }
    match style.align.across {
        Across::Right => out += "text-align:right;",
        Across::Centre => out += "text-align:center;",
        Across::General if number => out += "text-align:right;",
        _ => {}
    }
    let sides = [("left", style.borders.left), ("right", style.borders.right), ("top", style.borders.top), ("bottom", style.borders.bottom)];
    for (side, border) in sides {
        if let Some(border) = border {
            out += &format!("border-{side}:1px solid #{:06x};", border.colour.map_or(0, |c| c.rgb));
        }
    }
    out
}
