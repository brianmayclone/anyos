//! What is typed into a cell, in a field on top of the cell or in the formula bar.
//! Both show the same text. While a formula wants a cell, a click or an arrow key
//! gives one.
use crate::{app, bar, changed, moved, question, ui};
use alloc::{string::{String, ToString}, vec::Vec};
use anyos_std::i18n::t;
use libsheet::{formula, Area, At, SheetId, Value, Workbook};
use libsheetview::Way;

/// Colours of the cells that a formula names, readable on light and dark.
const COLOURS: [u32; 6] = [0x2f7de1, 0xd9483b, 0x8a4fd3, 0x1f9d63, 0xd07a12, 0xc2408f];

pub struct Writing {
    pub sheet: SheetId,
    pub at: At,
    pub text: String,
    /// The user started to type at once: arrow keys leave the cell
    pub typed: bool,
    pub in_bar: bool,
    before: String,
    cursor: usize,
    pick: Option<Pick>,
}

/// The reference that arrow keys and the pointer still change.
struct Pick {
    /// Bytes of the text
    start: usize,
    end: usize,
    from: At,
    to: At,
}

/// Starts to write. `text` replaces what the cell has.
pub fn begin(text: Option<&str>, in_bar: bool) {
    let a = app();
    if a.writing.is_some() {
        return;
    }
    let at = a.active();
    let before = a.doc.typed(a.sheet, at, a.grammar);
    let now = text.map_or_else(|| before.clone(), String::from);
    let cursor = now.len();
    a.board.copied = None;
    a.board.reveal(at);
    a.writing = Some(Writing { sheet: a.sheet, at, text: now, typed: text.is_some(), in_bar, before, cursor, pick: None });
    show(!in_bar);
    moved();
}

fn field(w: &Writing) -> &'static ui::TextField {
    let a = app();
    if w.in_bar { &a.bar.formula } else { &a.board.field }
}

/// Brings the text into both fields. `focus` also moves the caret to its place.
fn show(focus: bool) {
    let a = app();
    let Some(w) = &a.writing else { return };
    for field in [&a.bar.formula, &a.board.field] {
        // Setting the text moves the caret
        if question::read(field) != w.text {
            field.set_text(&w.text);
        }
    }
    follow();
    if focus {
        field(w).focus();
        field(w).set_cursor(w.cursor as u32);
    }
}

/// One of the two fields was changed by hand.
pub fn typed(in_bar: bool) {
    let a = app();
    let text = question::read(if in_bar { &a.bar.formula } else { &a.board.field });
    let Some(w) = &mut a.writing else {
        if in_bar {
            begin(Some(&text), true);
            if let Some(w) = &mut app().writing {
                w.typed = false;
                w.cursor = a.bar.formula.cursor() as usize;
            }
        }
        return;
    };
    if text == w.text {
        return;
    }
    w.in_bar = in_bar;
    w.text = text;
    w.pick = None;
    w.cursor = field(w).cursor() as usize;
    if in_bar { a.board.field.set_text(&w.text) } else { a.bar.formula.set_text(&w.text) }
    follow();
    a.board.dirty = true;
}

/// Keeps the field on its cell and wide enough.
pub fn follow() {
    let a = app();
    let cell = &a.board.field;
    let Some(w) = a.writing.as_ref().filter(|w| w.sheet == a.sheet && !w.in_bar) else {
        return cell.set_visible(false);
    };
    let sheet = a.sheet();
    let area = sheet.merged_at(w.at).unwrap_or(Area::cell(w.at));
    let b = a.board.view.place(area);
    let head = a.board.view.head;
    let size = (a.style().font.size as i64 * a.board.zoom as i64 / 7500).clamp(9, 60) as u32;
    let (x, y) = (a.board.points(b.left), a.board.points(b.top));
    let (ox, oy) = a.board.offset();
    let (seen, height) = (a.board.points(a.board.view.size.0), a.board.points(b.height()).max(size as i32 + 8));
    let wide = ui::measure_text(&w.text, 0, size as u16).0 as i32 + 24;
    let width = wide.max(a.board.points(b.width())).min((seen - x).max(80));
    // Behind the headings there is no cell
    let hidden = b.right <= head.0 || b.bottom <= head.1;
    let c = ui::theme::colors();
    cell.set_color(c.input_bg);
    cell.set_text_color(c.text);
    cell.set_font_size(size);
    cell.set_position(ox + x - 1, oy + y - 1);
    cell.set_size(width as u32 + 1, height as u32 + 1);
    cell.set_visible(!hidden);
}

/// Takes over what was typed. `false` if it cannot be understood and stays open.
pub fn finish() -> bool {
    let a = app();
    let Some(w) = &a.writing else { return true };
    if w.text != w.before {
        // A column that becomes wider belongs to the same step
        let typed = a.doc.together(|doc| {
            doc.type_in(w.sheet, w.at, &w.text, a.grammar)?;
            widen(doc, w.sheet, w.at);
            Ok::<(), libsheet::formula::Wrong>(())
        });
        if let Err(wrong) = typed {
            question::complain(t("This formula is not complete or has a mistake. The caret stands where it could not be read."));
            if let Some(w) = &mut a.writing {
                // The place counts from behind the equals sign
                let mut place = (wrong.at + 1).min(w.text.len());
                while !w.text.is_char_boundary(place) {
                    place -= 1;
                }
                (w.cursor, w.typed, w.pick) = (place, false, None);
            }
            show(true);
            return false;
        }
        changed();
    }
    end();
    true
}

/// A number that does not fit makes its column wider, unless the user chose the width.
fn widen(doc: &mut libsheet::edit::Document, sheet: SheetId, at: At) {
    let a = app();
    let Some(cells) = doc.book().sheet(sheet).filter(|_| sheet == a.sheet) else { return };
    let chosen = cells.column(at.column).is_some_and(|c| c.width.is_some());
    if chosen || !matches!(cells.value(at), Value::Number(_)) {
        return;
    }
    if let Some(width) = crate::board::fitting_cell(doc.book(), cells, at).filter(|w| *w > cells.width(at.column)) {
        doc.set_widths(sheet, at.column, at.column, Some(width));
    }
}

pub fn cancel() {
    end();
}

fn end() {
    let a = app();
    let Some(w) = a.writing.take() else { return };
    if w.sheet != a.sheet {
        crate::tabs::show(w.sheet);
    }
    a.board.field.set_visible(false);
    a.board.canvas.focus();
    bar::refresh();
    moved();
}

/// Whether the text is a formula that can take a cell at the caret.
pub fn wants_cell() -> bool {
    let Some(w) = &app().writing else { return false };
    let Some(before) = w.text.get(..w.cursor) else { return false };
    w.text.starts_with('=') && (w.pick.as_ref().is_some_and(|p| p.end == w.cursor) || before.trim_end().ends_with(['=', '+', '-', '*', '/', '^', '&', '(', '<', '>', ';', ',', ':', '{']))
}

/// The pointer does not say where the caret went before it left the field.
pub fn read_cursor() {
    if let Some(w) = &mut app().writing {
        w.cursor = (field(w).cursor() as usize).min(w.text.len());
    }
}

/// Puts an area into the formula. `stretch` keeps where it began.
pub fn pick(at: At, stretch: bool) {
    let a = app();
    let from = a.writing.as_ref().and_then(|w| w.pick.as_ref()).map_or(at, |p| p.from);
    let from = if stretch { from } else { at };
    let area = libsheetview::select::whole(a.sheet(), Area::new(from, at));
    pick_area(area, from, at);
}
pub fn pick_area(area: Area, from: At, to: At) {
    let a = app();
    let shown = a.sheet;
    let name = quoted(a.sheet().name());
    let Some(w) = &mut a.writing else { return };
    // Merged cells are named by their first cell
    let area = if a.doc.book().sheet(shown).and_then(|s| s.merged_at(area.first)) == Some(area) { Area::cell(area.first) } else { area };
    let mut text = if shown == w.sheet { String::new() } else { name + "!" };
    text += &area.to_string();
    let (start, end) = w.pick.as_ref().map_or((w.cursor, w.cursor), |p| (p.start, p.end));
    if w.text.get(start..end).is_none() {
        return;
    }
    w.text.replace_range(start..end, &text);
    w.cursor = start + text.len();
    w.pick = Some(Pick { start, end: w.cursor, from, to });
    show(true);
    a.board.dirty = true;
}

/// Names with spaces and signs stand in quotes.
fn quoted(name: &str) -> String {
    let plain = name.chars().all(|c| c.is_alphanumeric() || c == '_') && !name.starts_with(|c: char| c.is_ascii_digit()) && At::parse(name).is_none();
    if plain { name.into() } else { alloc::format!("'{}'", name.replace('\'', "''")) }
}

/// An arrow key while the formula wants a cell.
pub fn pick_step(way: Way, far: bool, stretch: bool) {
    let a = app();
    let start = match a.writing.as_ref() {
        Some(Writing { pick: Some(p), .. }) => (p.from, p.to),
        Some(w) if w.sheet == a.sheet => (w.at, w.at),
        _ => (a.active(), a.active()),
    };
    let mut step = libsheetview::Selection::cell(start.0);
    step.stretch(a.sheet(), start.1);
    if !stretch {
        step.go(a.sheet(), start.1);
    }
    step.step(a.sheet(), &a.board.view.across, &a.board.view.down, way, far, stretch);
    let to = step.moving();
    a.board.reveal(to);
    pick(to, stretch);
}

/// Another key moved the caret, so the reference is done.
pub fn caret_moved() {
    if let Some(w) = &mut app().writing {
        w.pick = None;
        w.cursor = (field(w).cursor() as usize).min(w.text.len());
    }
    app().board.dirty = true;
}

/// The cells that the formula names, on the sheet that is shown.
pub fn named() -> Vec<(Area, u32)> {
    let a = app();
    let Some(w) = a.writing.as_ref().filter(|w| w.text.starts_with('=')) else { return Vec::new() };
    let mut found: Vec<(SheetId, Area)> = Vec::new();
    for word in words(&w.text) {
        if let Some(area) = read(a.doc.book(), w.sheet, word) {
            if !found.contains(&area) {
                found.push(area);
            }
        }
    }
    found.iter().enumerate().filter(|(_, f)| f.0 == a.sheet).map(|(n, f)| (f.1, COLOURS[n % COLOURS.len()])).collect()
}
fn read(book: &Workbook, sheet: SheetId, word: &str) -> Option<(SheetId, Area)> {
    formula::read_area(book, sheet, word, app().grammar)
}

/// The parts of a formula that could be cells.
fn words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut quote) = (None, None);
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        if c == '\'' {
            quote = Some(c);
            start.get_or_insert(at);
        } else if c.is_alphanumeric() || matches!(c, '$' | ':' | '!' | '.' | '_') {
            start.get_or_insert(at);
        } else {
            // A name before a bracket is a function such as LOG10
            if let Some(from) = start.take().filter(|_| c != '(') {
                out.push(&text[from..at]);
            }
            if c == '"' {
                quote = Some(c);
            }
        }
    }
    out
}

/// F4: fixes the reference at the caret, first both parts, then the row, then the column.
pub fn fix() {
    let a = app();
    read_cursor();
    let Some(w) = a.writing.as_mut().filter(|w| w.text.starts_with('=')) else { return };
    let start = |word: &str| word.as_ptr() as usize - w.text.as_ptr() as usize;
    let Some(word) = words(&w.text).into_iter().find(|x| (start(x)..=start(x) + x.len()).contains(&w.cursor)) else { return };
    let from = start(word);
    let place = word.rfind('!').map_or(0, |at| at + 1);
    let corners: Option<Vec<(libsheet::place::Point, &str)>> = word[place..].split(':').map(|c| libsheet::place::Point::read(c).filter(|p| p.1.is_empty())).collect();
    let Some(mut corners) = corners.filter(|c| !c.is_empty()) else { return };
    let (row, column) = match (corners[0].0.fixed_row, corners[0].0.fixed_column) {
        (false, false) => (true, true),
        (true, true) => (true, false),
        (true, false) => (false, true),
        (false, true) => (false, false),
    };
    let texts: Vec<String> = corners
        .iter_mut()
        .map(|(p, _)| {
            let (d, e) = (if column { "$" } else { "" }, if row { "$" } else { "" });
            alloc::format!("{d}{}{e}{}", libsheet::place::column_name(p.at.column), p.at.row + 1)
        })
        .collect();
    let new = String::from(&word[..place]) + &texts.join(":");
    let end = from + word.len();
    w.text.replace_range(from..end, &new);
    (w.cursor, w.pick) = (from + new.len(), None);
    show(true);
    a.board.dirty = true;
}
