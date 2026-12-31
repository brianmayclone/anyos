//! The filter of a table: its buttons in the titles and the window with the values.
use crate::{app, changed, commands, question, ui};
use alloc::{collections::BTreeSet, rc::Rc, string::String, sync::Arc, vec::Vec};
use anyos_std::i18n::{t, tf};
use core::cell::RefCell;
use libsheet::{place::column_name, sheet::{Filter, Test}, At};

/// More lines than this are found with the search field.
const SHOWN: usize = 300;
const WIDTH: u32 = 300;
const HEIGHT: u32 = 420;

/// Gives the table around the active cell a filter, or takes it away.
pub fn toggle() {
    let a = app();
    let filter = if a.sheet().filter.is_some() {
        None
    } else {
        let area = if a.board.selection.is_single(a.sheet()) { commands::around(a.active()) } else { a.board.selection.last() };
        let Some(area) = a.sheet().used().and_then(|u| u.common(&area)).filter(|a| a.rows() > 1) else {
            return question::complain(t("Select a table with titles first."));
        };
        Some(Filter { area, tests: Default::default() })
    };
    a.doc.set_filter(a.sheet, filter);
    changed();
}

/// `true` if the pointer was on a button.
pub fn down(x: i32, y: i32) -> bool {
    let a = app();
    let Some(filter) = &a.sheet().filter else { return false };
    let f = filter.area.first;
    let at = a.board.view.cell_at(x, y);
    // A frozen cell can cover the one with the button
    let hit = at.row == f.row && (f.column..=filter.area.last.column).contains(&at.column) && a.board.view.filter_button(at).contains(x, y);
    if hit {
        crate::charts::choose(None);
        a.board.selection = libsheetview::Selection::cell(at);
        crate::moved();
        open(at.column - f.column);
    }
    hit
}

struct List {
    /// Every text of the column, and whether it stays
    texts: Vec<(String, bool)>,
    empty: Option<bool>,
    /// The boxes on the screen and the texts they stand for. The last text is the empty one
    boxes: Vec<(ui::Checkbox, usize)>,
}

impl List {
    fn get(&mut self, n: usize) -> Option<&mut bool> {
        if n == self.texts.len() { self.empty.as_mut() } else { self.texts.get_mut(n).map(|t| &mut t.1) }
    }
}

fn open(column: u32) {
    let a = app();
    let Some(filter) = a.sheet().filter.clone() else { return };
    let area = filter.area;
    let texts = a.doc.filter_choices(a.sheet, area, column);
    let last = a.sheet().used().map_or(0, |u| u.last.row).min(area.last.row);
    let place = area.first.column + column;
    let has_empty = (area.first.row + 1..=last).any(|r| a.sheet().value(At::new(r, place)).is_empty());
    let (chosen, empty): (Option<BTreeSet<String>>, bool) = match filter.tests.get(&column) {
        Some(Test::OneOf(list, empty)) => (Some(list.iter().map(|t| t.to_lowercase()).collect()), *empty),
        _ => (None, true),
    };
    let is = |text: &String| chosen.as_ref().is_none_or(|c| c.contains(&text.to_lowercase()));
    let list = List { texts: texts.into_iter().map(|t| { let on = is(&t); (t, on) }).collect(), empty: has_empty.then_some(empty), boxes: Vec::new() };
    let list = Rc::new(RefCell::new(list));

    let name = libsheet::show::cell(a.doc.book(), a.sheet(), At::new(area.first.row, place), a.language).text;
    let name = if name.trim().is_empty() { column_name(place) } else { name };
    let tc = ui::theme::colors();
    let win = ui::Window::new_with_flags(&tf("Filter: {}", &[&name]), -1, -1, WIDTH, HEIGHT, ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE);
    win.set_color(tc.window_bg);
    win.set_modal(&a.win);
    let close = move || {
        win.destroy();
        app().board.canvas.focus();
    };

    let search = ui::SearchField::new();
    search.set_placeholder(t("Search"));
    search.set_position(16, 14);
    search.set_size(WIDTH - 32, 30);
    win.add(&search);
    let all = ui::Checkbox::new(t("Select All"));
    all.set_position(18, 52);
    all.set_size(WIDTH - 36, 24);
    win.add(&all);
    let scroll = ui::ScrollView::new();
    scroll.set_position(16, 82);
    scroll.set_size(WIDTH - 32, HEIGHT - 82 - 100);
    scroll.set_color(tc.editor_bg);
    win.add(&scroll);
    let inside = ui::View::new();
    inside.set_position(0, 0);
    scroll.add(&inside);

    let fill = {
        let list = list.clone();
        move |wanted: &str| {
            let wanted = wanted.to_lowercase();
            let mut l = list.borrow_mut();
            for (check, _) in l.boxes.drain(..) {
                check.remove();
            }
            let mut found: Vec<usize> = l.texts.iter().enumerate().filter(|(_, x)| wanted.is_empty() || x.0.to_lowercase().contains(&wanted)).map(|x| x.0).collect();
            let more = found.len() > SHOWN;
            found.truncate(SHOWN);
            if l.empty.is_some() && wanted.is_empty() {
                found.push(l.texts.len());
            }
            inside.set_size(WIDTH - 46, (found.len() as u32 * 26 + 12).max(HEIGHT - 184));
            for (row, n) in found.into_iter().enumerate() {
                let on = l.get(n).is_some_and(|on| *on);
                let name: String = l.texts.get(n).map_or(t("(Empty)").into(), |x| x.0.replace('\n', " "));
                let check = ui::Checkbox::new(&name);
                check.set_position(10, 6 + row as i32 * 26);
                check.set_size(WIDTH - 66, 24);
                check.set_state(on as u32);
                let (list, all) = (list.clone(), all);
                check.on_checked_changed(move |e| {
                    let mut l = list.borrow_mut();
                    if let Some(on) = l.get(n) {
                        *on = e.checked;
                    }
                    all.set_state(every(&l) as u32);
                });
                inside.add(&check);
                l.boxes.push((check, n));
            }
            all.set_state(every(&l) as u32);
            all.set_text(if more { t("Select all shown (search for more)") } else { t("Select All") });
        }
    };
    fill("");
    {
        let fill = fill.clone();
        search.on_text_changed(move |_| {
            let mut buffer = [0u8; 256];
            let length = (search.get_text(&mut buffer) as usize).min(buffer.len());
            fill(core::str::from_utf8(&buffer[..length]).unwrap_or(""));
        });
    }
    {
        let list = list.clone();
        all.on_checked_changed(move |e| {
            let mut l = list.borrow_mut();
            let shown: Vec<(ui::Checkbox, usize)> = l.boxes.clone();
            for (check, n) in shown {
                check.set_state(e.checked as u32);
                if let Some(on) = l.get(n) {
                    *on = e.checked;
                }
            }
        });
    }

    let sheet = a.sheet;
    let accept = move || {
        let l = list.borrow();
        let whole = l.texts.iter().all(|t| t.1) && l.empty != Some(false);
        let test = Test::OneOf(l.texts.iter().filter(|t| t.1).map(|t| Arc::from(t.0.as_str())).collect(), l.empty == Some(true));
        let none = l.texts.iter().all(|t| !t.1) && l.empty != Some(true);
        if none {
            return question::complain(t("Choose at least one value."));
        }
        drop(l);
        close();
        let a = app();
        let Some(mut filter) = a.sheet().filter.clone().filter(|_| a.sheet == sheet) else { return };
        if whole { filter.tests.remove(&column); } else { filter.tests.insert(column, test); }
        a.doc.set_filter(sheet, Some(filter));
        changed();
    };
    let sort = move |down: bool| {
        close();
        commands::run(if down { crate::menu::SORT_DOWN } else { crate::menu::SORT_UP });
    };
    let half = (WIDTH - 42) / 2;
    let button = |text: &str, x: i32, y: i32| {
        let button = ui::Button::new(text);
        button.set_position(x, y);
        button.set_size(half, 30);
        win.add(&button);
        button
    };
    let (left, right) = (16, 26 + half as i32);
    button(t("Ascending"), left, HEIGHT as i32 - 90).on_click(move |_| sort(false));
    button(t("Descending"), right, HEIGHT as i32 - 90).on_click(move |_| sort(true));
    button(t("Cancel"), left, HEIGHT as i32 - 48).on_click(move |_| close());
    let ok = button(t("Apply"), right, HEIGHT as i32 - 48);
    ok.set_color(tc.accent);
    let accept = Rc::new(accept);
    let run = accept.clone();
    ok.on_click(move |_| run());
    win.on_key_down(move |k| match k.keycode {
        ui::KEY_ESCAPE => close(),
        ui::KEY_ENTER => accept(),
        _ => {}
    });
    search.focus();
}

fn every(l: &List) -> bool {
    l.boxes.iter().all(|(_, n)| if *n == l.texts.len() { l.empty == Some(true) } else { l.texts[*n].1 })
}
