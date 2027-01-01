//! Pivot tables: the window that chooses the fields, and the results after the source changed.
use crate::{app, changed, commands, question, rules::{buttons, close, label}, tabs, ui};
use alloc::{format, rc::Rc, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libsheet::{edit::{Document, NoRoom}, pivot::{How, Pivot, Trouble, Words}, place::column_name, Area, At, SheetId, Value, Workbook};

const WIDTH: u32 = 420;
const HEIGHT: u32 = 360;
const MARGIN: i32 = 20;
const FLAGS: u32 = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE;
/// Nothing is chosen
const NONE: &str = "–";
/// How many fields the window has for rows, columns and values
const PLACES: (usize, usize, usize) = (3, 2, 3);
/// EMU of a point of the display
const POINT: u32 = 9525;
/// Calls of [`step`] between a change and the look at the results, about a second
const PAUSE: u8 = 40;

/// The names in the list and the titles in the table
const HOWS: [(How, &str, &str); 7] = [
    (How::Sum, "Sum", "Sum: {}"),
    (How::Count, "Count", "Count: {}"),
    (How::Numbers, "Count of numbers", "Numbers: {}"),
    (How::Average, "Average", "Average: {}"),
    (How::Least, "Lowest value", "Lowest: {}"),
    (How::Most, "Highest value", "Highest: {}"),
    (How::Product, "Product", "Product: {}"),
];

/// Calls something with the words of the user's language.
fn with_words<T>(pivot: &Pivot, run: impl FnOnce(&Words) -> T) -> T {
    let a = app();
    let book = a.doc.book();
    let width = pivot.source.1.columns();
    let formats: Vec<_> = (0..width).map(|f| {
        let used = pivot.rows.contains(&f) || pivot.columns.contains(&f) || pivot.values.iter().any(|v| v.0 == f);
        used.then(|| pivot.format(book, f)).flatten()
    }).collect();
    // Only how dates are counted and numbers are written, while the book itself is changed
    let mut plain = Workbook::new();
    (plain.locale, plain.from_1904) = (book.locale, book.from_1904);
    let language = a.language;
    run(&Words {
        total: t("Total"),
        blank: &format!("({})", t("Empty").to_lowercase()),
        part: &|name| format!("{name} – {}", t("Total")),
        value: &|how, name| HOWS.iter().find(|h| h.0 == how).map_or_else(String::new, |h| tf(h.2, &[&name])),
        show: &|value, field| libsheet::show::value(&plain, value, formats.get(field as usize).and_then(|f| f.as_deref()).unwrap_or("General"), language).text,
    })
}

fn complain(why: NoRoom) {
    question::complain(&match why {
        NoRoom::Table(Trouble::Empty) => t("Select cells with titles and at least one row below them first.").into(),
        NoRoom::Table(Trouble::Fields) => t("Choose at least one field for the rows and one for the values. In rows and columns, each field can be used once.").into(),
        NoRoom::Table(Trouble::TooLarge) | NoRoom::Outside => t("This pivot table would be too large.").into(),
        NoRoom::Filled(area) => tf("There is no room for the pivot table. Nothing else may be in {}.", &[&area]),
    });
}

/// The pivot table at the active cell.
fn here() -> Option<usize> {
    let a = app();
    let at = a.active();
    a.sheet().pivots.iter().position(|p| p.area.contains(at))
}

/// From the menu: the table under the active cell, or a new one of the selected cells.
pub fn open() {
    let a = app();
    if let Some(number) = here() {
        let pivot = a.sheet().pivots[number].pivot.clone();
        return window(Some(number), pivot);
    }
    let area = if a.board.selection.is_single(a.sheet()) { commands::around(a.active()) } else { a.board.selection.last() };
    let filled = a.sheet().used().and_then(|u| u.common(&area)).filter(|a| a.rows() > 1);
    let Some(filled) = filled else { return complain(NoRoom::Table(Trouble::Empty)) };
    // Whole columns also take rows that are added later
    let area = if area.whole_columns() { Area { first: At::new(0, filled.first.column), last: At::new(area.last.row, filled.last.column) } } else { filled };
    let sheet = a.sheet();
    if (area.first.column..=area.last.column).any(|c| sheet.value(At::new(area.first.row, c)).is_empty()) {
        return question::complain(t("Every column needs a title in the first row."));
    }
    let numbers = |c: u32| (area.first.row + 1..=filled.last.row).take(100).any(|r| matches!(sheet.value(At::new(r, c)), Value::Number(_)));
    let texts = (area.first.column..=area.last.column).position(|c| !numbers(c)).unwrap_or(0) as u32;
    let value = (area.first.column..=area.last.column).rev().find(|c| numbers(*c)).map(|c| c - area.first.column);
    let value = value.map_or((texts, How::Count), |c| (c, How::Sum));
    window(None, Pivot { source: (a.sheet, area), rows: [texts].into(), columns: Vec::new(), values: [value].into() });
}

/// A list of all fields, with nothing chosen as the first line.
fn list(names: &str, chosen: Option<u32>, [x, y, width]: [i32; 3], win: &ui::Window) -> ui::DropDown {
    let list = ui::DropDown::new(names);
    list.set_position(x, y);
    list.set_size(width as u32, 30);
    list.set_selected_index(chosen.map_or(0, |f| f + 1));
    win.add(&list);
    list
}

fn window(number: Option<usize>, old: Pivot) {
    let a = app();
    let shown = a.sheet;
    let tc = ui::theme::colors();
    let Some(source) = a.doc.book().sheet(old.source.0) else { return };
    let area = old.source.1;
    let names = (area.first.column..=area.last.column).map(|c| {
        let title = libsheet::show::cell(a.doc.book(), source, At::new(area.first.row, c), a.language).text;
        if title.is_empty() { column_name(c) } else { title.replace(['|', '\n'], " ") }
    }).fold(String::from(NONE), |all, name| all + "|" + &name);
    let win = ui::Window::new_with_flags(t("Pivot Table"), -1, -1, WIDTH, HEIGHT, FLAGS);
    win.set_color(tc.window_bg);
    win.set_modal(&a.win);
    let inner = WIDTH as i32 - 2 * MARGIN;
    label(&tf("Cells: {}", &[&format!("{}, {area}", source.name())]), 13, tc.text, [MARGIN, 16, inner], &win);
    let third = (inner - 20) / 3;
    let line = |title: &str, y: i32, count: usize, fields: &[u32]| {
        label(title, 12, tc.text_secondary, [MARGIN, y, inner], &win);
        (0..count).map(|n| list(&names, fields.get(n).copied(), [MARGIN + n as i32 * (third + 10), y + 22, third], &win)).collect::<Vec<_>>()
    };
    let rows = line(t("Rows"), 46, PLACES.0, &old.rows);
    let columns = line(t("Columns"), 106, PLACES.1, &old.columns);
    label(t("Values"), 12, tc.text_secondary, [MARGIN, 166, inner], &win);
    let hows = HOWS.iter().map(|h| t(h.1)).collect::<Vec<_>>().join("|");
    let values: Vec<_> = (0..PLACES.2).map(|n| {
        let y = 188 + n as i32 * 36;
        let value = old.values.get(n);
        let how = ui::DropDown::new(&hows);
        how.set_position(MARGIN, y);
        how.set_size(170, 30);
        how.set_selected_index(value.and_then(|v| HOWS.iter().position(|h| h.0 == v.1)).unwrap_or(0) as u32);
        win.add(&how);
        (how, list(&names, value.map(|v| v.0), [MARGIN + 180, y, inner - 180], &win))
    }).collect();

    let [accept, cancel] = buttons(&win, HEIGHT, [t(if number.is_some() { "Apply" } else { "Create" }), t("Cancel")]);
    if let Some(number) = number {
        let delete = ui::Button::new(t("Delete"));
        delete.set_position(MARGIN, HEIGHT as i32 - 48);
        delete.set_size((ui::measure_text(t("Delete"), 0, 13).0 + 32).max(90), 30);
        win.add(&delete);
        delete.on_click(move |_| {
            close(win);
            app().doc.delete_pivot(shown, number);
            changed();
        });
    }
    let run = Rc::new(move || {
        let field = |list: &ui::DropDown| list.selected_index().checked_sub(1);
        // What has no place in the window stays
        let all = |lists: &[ui::DropDown], old: &[u32]| lists.iter().filter_map(field).chain(old.iter().skip(lists.len()).copied()).collect::<Vec<_>>();
        let chosen = values.iter().filter_map(|(how, list)| Some((field(list)?, HOWS.get(how.selected_index() as usize)?.0)));
        let pivot = Pivot { source: old.source, rows: all(&rows, &old.rows), columns: all(&columns, &old.columns), values: chosen.chain(old.values.iter().skip(PLACES.2).copied()).collect() };
        let done = if pivot.rows.is_empty() { Err(NoRoom::Table(Trouble::Fields)) } else {
            match number {
                Some(number) => with_words(&pivot, |w| app().doc.change_pivot(shown, number, pivot.clone(), w)).map(|_| shown),
                None => create(&pivot),
            }
        };
        match done {
            Ok(sheet) => {
                close(win);
                tabs::show(sheet);
                changed();
            }
            Err(why) => complain(why),
        }
    });
    cancel.on_click(move |_| close(win));
    let enter = run.clone();
    accept.on_click(move |_| run());
    win.on_key_down(move |k| match k.keycode {
        ui::KEY_ESCAPE => close(win),
        ui::KEY_ENTER => enter(),
        _ => {}
    });
}

/// Puts a new table on a sheet of its own, with columns that are wide enough.
fn create(pivot: &Pivot) -> Result<SheetId, NoRoom> {
    let a = app();
    with_words(pivot, |words| {
        let table = pivot.table(a.doc.book(), words).map_err(NoRoom::Table)?;
        let name = (1..).map(|n| if n == 1 { t("Pivot Table").into() } else { format!("{} {n}", t("Pivot Table")) }).find(|n| a.doc.book().sheet_named(n).is_none()).unwrap_or_default();
        let widths: Vec<u32> = (0..table.width).map(|column| {
            let texts = table.cells.iter().skip(column).step_by(table.width).take(5000);
            texts.map(|(value, _)| ui::measure_text(&(words.show)(value, u32::MAX), 1, 15).0).max().unwrap_or(0)
        }).collect();
        a.doc.together(|doc| {
            let sheet = doc.add_sheet(&name).ok_or(NoRoom::Outside)?;
            doc.add_pivot(sheet, At::new(0, 0), pivot.clone(), words)?;
            let usual = doc.book().sheet(sheet).map_or(0, |s| s.usual_width);
            for (column, width) in widths.iter().enumerate() {
                let width = (width + 14) * POINT;
                if width > usual {
                    doc.set_widths(sheet, column as u32, column as u32, Some(width));
                }
            }
            Ok(sheet)
        })
    })
}

/// Whether some table shows other numbers than its source has now.
fn old() -> bool {
    let a = app();
    let doc = &a.doc;
    let before = core::mem::take(&mut a.pivots.seen);
    for sheet in doc.book().sheets() {
        for (n, placed) in sheet.pivots.iter().enumerate() {
            // Calculating takes much longer than looking whether a cell is another one
            let mark = placed.mark(doc.book(), sheet.id());
            let right = before.iter().find(|s| s.0 == mark).map_or_else(|| with_words(&placed.pivot, |w| doc.pivot_is_current(sheet.id(), n, w)), |s| s.1);
            a.pivots.seen.push((mark, right));
        }
    }
    a.pivots.seen.iter().any(|s| !s.1)
}

/// Calculates all tables of the workbook again, as one step.
pub fn refresh() {
    let a = app();
    let all: Vec<(SheetId, usize, Pivot)> = a.doc.book().sheets().iter().flat_map(|s| s.pivots.iter().enumerate().map(|(n, p)| (s.id(), n, p.pivot.clone()))).collect();
    if all.is_empty() {
        return question::complain(t("This workbook has no pivot tables."));
    }
    let mut wrong = None;
    a.doc.together(|doc| for (sheet, number, pivot) in all {
        if let Err(why) = with_words(&pivot, |w| doc.change_pivot(sheet, number, pivot.clone(), w)) {
            wrong = wrong.or(Some(why));
        }
    });
    changed();
    if let Some(why) = wrong {
        complain(why);
    }
}

/// Takes the tables away that lie in the selected cells.
pub fn delete_selected(doc: &mut Document) {
    let (sheet, areas) = (app().sheet, app().areas());
    let inside = |area: Area| areas.iter().any(|s| s.covers(&area));
    let found: Vec<usize> = doc.book().sheet(sheet).into_iter().flat_map(|s| s.pivots.iter().enumerate()).filter(|(_, p)| inside(p.area)).map(|(n, _)| n).collect();
    found.into_iter().rev().for_each(|n| doc.delete_pivot(sheet, n));
}

/// Looks whether the results are still right, a moment after the last change.
pub struct Watch {
    due: u8,
    /// The marks of all tables at the last look, and which of them were right
    seen: Vec<(u64, bool)>,
    pub old: bool,
}

impl Watch {
    pub const fn new() -> Self {
        Watch { due: PAUSE, seen: Vec::new(), old: false }
    }
    pub fn changed(&mut self) {
        self.due = PAUSE;
    }
}

pub fn step() {
    let a = app();
    if a.pivots.due > 0 {
        a.pivots.due -= 1;
        if a.pivots.due == 0 && core::mem::replace(&mut a.pivots.old, old()) != a.pivots.old {
            a.bars_stale = true;
        }
    }
}
