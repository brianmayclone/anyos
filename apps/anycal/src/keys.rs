//! The keyboard, for the cells and for what is typed into them.
use crate::{app, board, commands, menu, moved, tabs, ui, writing};
use libsheet::{place::{COLUMNS, ROWS}, At};
use libsheetview::{Selection, Way};
use ui::KeyEvent;

/// A key that the cells had already. The canvas does not use up keys, so the window
/// gets them too.
static mut HAD: Option<(u32, u32, u32)> = None;

pub fn connect() {
    let a = app();
    a.board.canvas.on_key_down(|k| {
        unsafe { HAD = Some((k.keycode, k.char_code, k.modifiers)) };
        cells(k);
    });
    a.board.field.on_key_down(field);
    a.bar.formula.on_key_down(field);
    // Keys that a field does not use come here
    a.win.on_key_down(|k| {
        #[allow(static_mut_refs)]
        let had = unsafe { HAD.take() };
        if had == Some((k.keycode, k.char_code, k.modifiers)) {
            return;
        }
        if app().find.has_focus() {
            if k.keycode == ui::KEY_ESCAPE {
                crate::finding::close();
            } else {
                shortcut(k);
            }
        } else if app().writing.is_some() || app().bar.formula.has_focus() {
            field(k);
        } else {
            shortcut(k);
        }
    });
}

fn way(keycode: u32) -> Option<Way> {
    Some(match keycode {
        ui::KEY_UP => Way::Up,
        ui::KEY_DOWN => Way::Down,
        ui::KEY_LEFT => Way::Left,
        ui::KEY_RIGHT => Way::Right,
        _ => return None,
    })
}
fn letter(k: &KeyEvent) -> char {
    char::from_u32(k.char_code).unwrap_or('\0').to_ascii_lowercase()
}

/// Commands that work wherever the caret is.
fn shortcut(k: &KeyEvent) -> bool {
    if !k.ctrl() || k.alt() || k.altgr() {
        return false;
    }
    let id = match (letter(k), k.shift()) {
        ('n', false) => menu::NEW,
        ('o', false) => menu::OPEN,
        ('s', false) => menu::SAVE,
        ('q', false) => menu::QUIT,
        ('s', true) => menu::SAVE_AS,
        ('p', false) => menu::PRINT,
        ('f', false) | ('h', false) => menu::FIND,
        ('+', _) | ('=', _) => menu::ZOOM_IN,
        ('-', false) => menu::ZOOM_OUT,
        ('0', false) => menu::ZOOM_FULL,
        _ => match k.keycode {
            ui::KEY_PAGE_UP => {
                tabs::step(false);
                return true;
            }
            ui::KEY_PAGE_DOWN => {
                tabs::step(true);
                return true;
            }
            _ => return false,
        },
    };
    commands::run(id);
    true
}

fn cells(k: &KeyEvent) {
    let a = app();
    let (ctrl, shift) = (k.ctrl() && !k.altgr(), k.shift());
    // The pointer picks cells for a formula, then the canvas has the focus for a moment
    if a.writing.is_some() {
        return field(k);
    }
    if shortcut(k) || crate::charts::key(k) || crate::pictures::key(k) {
        return;
    }
    if ctrl {
        let id = match (letter(k), shift) {
            ('c', false) => menu::COPY,
            ('x', false) => menu::CUT,
            ('v', false) => menu::PASTE,
            ('v', true) => menu::PASTE_VALUES,
            ('z', false) => menu::UNDO,
            ('y', false) | ('z', true) => menu::REDO,
            ('b', false) => menu::BOLD,
            ('i', false) => menu::ITALIC,
            ('u', false) => menu::UNDERLINE,
            ('a', false) => menu::SELECT_ALL,
            _ => 0,
        };
        if id != 0 {
            return commands::run(id);
        }
    }
    if let Some(way) = way(k.keycode) {
        a.board.home = None;
        return step(way, ctrl, shift);
    }
    let old = a.active();
    match k.keycode {
        ui::KEY_ENTER => enter(if shift { Way::Up } else { Way::Down }),
        ui::KEY_TAB => enter(if shift { Way::Left } else { Way::Right }),
        ui::KEY_F2 => writing::begin(None, false),
        ui::KEY_BACKSPACE => writing::begin(Some(""), false),
        ui::KEY_DELETE => commands::run(menu::CLEAR),
        ui::KEY_ESCAPE => {
            a.board.copied = None;
            a.board.dirty = true;
        }
        ui::KEY_HOME => to(At::new(if ctrl { 0 } else { edge(shift).row }, 0), shift),
        ui::KEY_END => {
            let used = a.sheet().used().map_or(old, |u| u.last);
            let row = edge(shift).row;
            let last = a.sheet().row(row).and_then(|r| r.cells().iter().rfind(|c| !c.1.is_blank())).map_or(0, |c| c.0);
            to(if ctrl { used } else { At::new(row, last) }, shift);
        }
        ui::KEY_PAGE_UP | ui::KEY_PAGE_DOWN => {
            let (rows, columns) = a.board.page();
            let from = edge(shift);
            let back = k.keycode == ui::KEY_PAGE_UP;
            let next = |at: u32, by: u32, end: u32| if back { at.saturating_sub(by) } else { (at + by).min(end - 1) };
            to(if k.alt() { At::new(from.row, next(from.column, columns, COLUMNS)) } else { At::new(next(from.row, rows, ROWS), from.column) }, shift);
        }
        _ if (ctrl || shift) && k.char_code == ' ' as u32 => {
            let area = a.board.selection.last();
            let (from, end) = if ctrl { (area.first.column, area.last.column) } else { (area.first.row, area.last.row) };
            a.board.selection.lines(ctrl, from, end, false);
            moved();
        }
        _ => {
            let c = char::from_u32(k.char_code).filter(|c| !c.is_control());
            if let Some(c) = c.filter(|_| !ctrl && (!k.alt() || k.altgr())) {
                writing::begin(Some(c.encode_utf8(&mut [0; 4])), false);
            }
        }
    }
}

/// The corner that Shift moves, or the active cell.
fn edge(stretch: bool) -> At {
    let s = &app().board.selection;
    if stretch { s.moving() } else { s.active }
}

pub fn to(at: At, stretch: bool) {
    let a = app();
    let sheet = a.doc.book().sheet(a.sheet).expect("shown");
    if stretch { a.board.selection.stretch(sheet, at) } else { a.board.selection.go(sheet, at) }
    a.board.reveal(at);
    moved();
}

fn step(way: Way, far: bool, stretch: bool) {
    let a = app();
    let sheet = a.doc.book().sheet(a.sheet).expect("shown");
    let board::Board { selection, view, .. } = &mut a.board;
    selection.step(sheet, &view.across, &view.down, way, far, stretch);
    let seen = selection.moving();
    a.board.reveal(seen);
    moved();
}

/// Return and Tab: inside of a selected area, or one cell further.
fn enter(way: Way) {
    let a = app();
    let sheet = a.doc.book().sheet(a.sheet).expect("shown");
    let across = matches!(way, Way::Left | Way::Right);
    if let Some(at) = a.board.selection.next_inside(sheet, across, matches!(way, Way::Up | Way::Left)) {
        a.board.reveal(at);
        return moved();
    }
    let column = a.active().column;
    if across {
        a.board.home.get_or_insert(column);
    } else if let Some(home) = a.board.home.take() {
        // Back to where the row began
        a.board.selection = Selection::cell(At::new(a.active().row, home));
    }
    step(way, false, false);
}

/// Keys while something is typed.
fn field(k: &KeyEvent) {
    let a = app();
    let (ctrl, shift) = (k.ctrl() && !k.altgr(), k.shift());
    let Some(w) = &mut a.writing else {
        if matches!(k.keycode, ui::KEY_ESCAPE | ui::KEY_ENTER) {
            a.board.canvas.focus();
        } else {
            shortcut(k);
        }
        return;
    };
    let leaves = w.typed && !w.in_bar;
    if let Some(way) = way(k.keycode) {
        let sideways = matches!(way, Way::Left | Way::Right);
        if (leaves || !sideways) && writing::wants_cell() {
            writing::pick_step(way, ctrl, shift);
        } else if leaves {
            if writing::finish() {
                a.board.home = None;
                step(way, false, false);
            }
        } else if sideways {
            writing::caret_moved();
        }
        return;
    }
    match k.keycode {
        ui::KEY_ENTER | ui::KEY_TAB => {
            let way = match (k.keycode == ui::KEY_TAB, shift) {
                (true, false) => Way::Right,
                (true, true) => Way::Left,
                (false, false) => Way::Down,
                (false, true) => Way::Up,
            };
            if writing::finish() {
                enter(way);
            }
        }
        ui::KEY_ESCAPE => writing::cancel(),
        ui::KEY_F2 => {
            w.typed = false;
            writing::caret_moved();
        }
        ui::KEY_F4 => writing::fix(),
        ui::KEY_HOME | ui::KEY_END => {
            w.typed = false;
            writing::caret_moved();
        }
        _ => {
            shortcut(k);
        }
    }
}
