//! Commands of the menus, the toolbar and the keyboard.
use crate::layout::Zoom;
use crate::{app, arrange, changed, dialogs, files, go_to, paint, search, thumbs, ui, writing, Doc, Tool};
use anyos_std::i18n::t;
use anyos_std::{vec, Vec};
use libpdfedit::{words, Kind, Shape};

pub const OPEN: u32 = 1;
const SAVE: u32 = 2;
const SAVE_AS: u32 = 3;
const ADD_FILE: u32 = 4;
const EXTRACT: u32 = 5;
const PRINT: u32 = 6;
const QUIT: u32 = 7;
const UNDO: u32 = 10;
const REDO: u32 = 11;
const COPY: u32 = 12;
const SELECT_ALL: u32 = 13;
const FIND: u32 = 14;
const FIND_NEXT: u32 = 15;
pub const EDIT_TEXT: u32 = 16;
const DELETE: u32 = 17;
const SELECT: u32 = 20;
const TEXT: u32 = 21;
const NOTE: u32 = 22;
const PICTURE: u32 = 23;
const SIGNATURE: u32 = 24;
const SQUARE: u32 = 25;
const CIRCLE: u32 = 26;
const LINE: u32 = 27;
const ARROW: u32 = 28;
const HIGHLIGHT: u32 = 29;
const UNDERLINE: u32 = 30;
const STRIKE: u32 = 31;
const PEN: u32 = 32;
const SHAPE: u32 = 33;
const LARGER: u32 = 34;
const SMALLER: u32 = 35;
const FILL: u32 = 36;
const TURN_LEFT: u32 = 40;
const TURN_RIGHT: u32 = 41;
const EMPTY_PAGE: u32 = 42;
const PAGE_UP: u32 = 43;
const PAGE_DOWN: u32 = 44;
const REMOVE_PAGES: u32 = 45;
const ZOOM_IN: u32 = 50;
const ZOOM_OUT: u32 = 51;
const FULL_SIZE: u32 = 52;
const FIT_WIDTH: u32 = 53;
const FIT_PAGE: u32 = 54;
const PREVIOUS: u32 = 55;
const NEXT: u32 = 56;
const SIDEBAR: u32 = 57;

/// Number, symbol and tip. 0 is a line between two groups.
pub const TOOLBAR: &[(u32, &str, &str)] = &[
    (SIDEBAR, "layout-sidebar", "Page thumbnails"),
    (OPEN, "folder-open", "Open (Ctrl+O)"),
    (SAVE, "device-floppy", "Save (Ctrl+S)"),
    (0, "", ""),
    (ZOOM_OUT, "zoom-out", "Zoom out"),
    (ZOOM_IN, "zoom-in", "Zoom in"),
    (0, "", ""),
    (SELECT, "pointer", "Select"),
    (TEXT, "letter-t", "Text box"),
    (HIGHLIGHT, "highlight", "Highlight"),
    (UNDERLINE, "underline", "Underline"),
    (PEN, "pencil", "Draw"),
    (SHAPE, "square", "Shape"),
    (PICTURE, "photo", "Insert picture"),
    (SIGNATURE, "signature", "Insert signature"),
    (NOTE, "note", "Note"),
    (0, "", ""),
];

const ALL: &[u32] = &[
    SAVE, SAVE_AS, ADD_FILE, EXTRACT, PRINT, UNDO, REDO, COPY, SELECT_ALL, FIND, FIND_NEXT, EDIT_TEXT, DELETE, TEXT, NOTE, PICTURE,
    SIGNATURE, SQUARE, CIRCLE, LINE, ARROW, HIGHLIGHT, UNDERLINE, STRIKE, PEN, LARGER, SMALLER, FILL, TURN_LEFT, TURN_RIGHT, EMPTY_PAGE,
    PAGE_UP, PAGE_DOWN, REMOVE_PAGES, ZOOM_IN, ZOOM_OUT, FULL_SIZE, FIT_WIDTH, FIT_PAGE, PREVIOUS, NEXT, SIDEBAR,
];

/// The names of the keys as they stand on the keyboard.
fn keys(combination: &str) -> anyos_std::String {
    combination.replace("Ctrl", t("Ctrl")).replace("Shift", t("Shift"))
}

pub fn menu() -> ui::MenuBarBuilder {
    ui::MenuBarBuilder::new()
        .menu(t("File"))
        .item_with_keys(OPEN, t("Open..."), &keys("Ctrl+O"), 0)
        .item_with_keys(SAVE, t("Save"), &keys("Ctrl+S"), 0)
        .item_with_keys(SAVE_AS, t("Save as…"), &keys("Ctrl+Shift+S"), 0)
        .separator()
        .item(ADD_FILE, t("Add pages from a file…"), 0)
        .item(EXTRACT, t("Save pages as a new file…"), 0)
        .separator()
        .item_with_keys(PRINT, t("Print…"), &keys("Ctrl+P"), 0)
        .separator()
        .item_with_keys(QUIT, t("Quit"), &keys("Ctrl+Q"), 0)
        .end_menu()
        .menu(t("Edit"))
        .item_with_keys(UNDO, t("Undo"), &keys("Ctrl+Z"), 0)
        .item_with_keys(REDO, t("Redo"), &keys("Ctrl+Shift+Z"), 0)
        .separator()
        .item_with_keys(COPY, t("Copy"), &keys("Ctrl+C"), 0)
        .item_with_keys(SELECT_ALL, t("Select all"), &keys("Ctrl+A"), 0)
        .separator()
        .item_with_keys(FIND, t("Find"), &keys("Ctrl+F"), 0)
        .item_with_keys(FIND_NEXT, t("Find next"), "F3", 0)
        .separator()
        .item(EDIT_TEXT, t("Edit text"), 0)
        .item(LARGER, t("Larger"), 0)
        .item(SMALLER, t("Smaller"), 0)
        .item(FILL, t("Filled"), 0)
        .separator()
        .item(DELETE, t("Delete"), 0)
        .end_menu()
        .menu(t("Insert"))
        .item(TEXT, t("Text box"), 0)
        .item(NOTE, t("Note"), 0)
        .item(PICTURE, t("Picture…"), 0)
        .item(SIGNATURE, t("Signature…"), 0)
        .separator()
        .item(HIGHLIGHT, t("Highlight"), 0)
        .item(UNDERLINE, t("Underline"), 0)
        .item(STRIKE, t("Strikethrough"), 0)
        .item(PEN, t("Draw"), 0)
        .separator()
        .item(SQUARE, t("Rectangle"), 0)
        .item(CIRCLE, t("Ellipse"), 0)
        .item(LINE, t("Straight line"), 0)
        .item(ARROW, t("Arrow"), 0)
        .end_menu()
        .menu(t("Pages"))
        .item(TURN_LEFT, t("Rotate left"), 0)
        .item(TURN_RIGHT, t("Rotate right"), 0)
        .separator()
        .item(PAGE_UP, t("Move up"), 0)
        .item(PAGE_DOWN, t("Move down"), 0)
        .item(EMPTY_PAGE, t("Insert empty page"), 0)
        .separator()
        .item(REMOVE_PAGES, t("Delete pages…"), 0)
        .end_menu()
        .menu(t("View"))
        .item_with_keys(ZOOM_IN, t("Zoom in"), &keys("Ctrl++"), 0)
        .item_with_keys(ZOOM_OUT, t("Zoom out"), &keys("Ctrl+-"), 0)
        .item_with_keys(FULL_SIZE, t("Actual size"), &keys("Ctrl+0"), 0)
        .item(FIT_WIDTH, t("Fit to width"), 0)
        .item(FIT_PAGE, t("Fit to window"), 0)
        .separator()
        .item(PREVIOUS, t("Previous page"), 0)
        .item(NEXT, t("Next page"), 0)
        .separator()
        .item(SIDEBAR, t("Page thumbnails"), 0)
        .end_menu()
}

pub fn connect() {
    let a = app();
    a.menu.on_item(|e| run(e.item_id));
    a.win.on_close_request(|_| run(QUIT));
    a.win.on_theme_changed(|_| {
        let (a, tc) = (app(), ui::theme::colors());
        a.main.scroll.set_color(tc.editor_bg);
        a.side.scroll.set_color(tc.sidebar_bg);
        changed();
    });
    a.win.on_key_down(key);
    a.colour.on_color_selected(|e| {
        let colour = paint::rgb(e.color);
        restyle(|style| style.colour = colour);
    });
    a.find.on_text_changed(|e| search::start(&e.text()));
    a.find.on_submit(|_| search::next(if ui::get_modifiers() & ui::MOD_SHIFT != 0 { -1 } else { 1 }));
}

fn key(key: &ui::KeyEvent) {
    let letter = char::from_u32(key.char_code).unwrap_or('\0').to_ascii_lowercase();
    let command = if key.ctrl() && !key.alt() {
        match (letter, key.shift()) {
            ('o', _) => OPEN,
            ('s', false) => SAVE,
            ('s', true) => SAVE_AS,
            ('p', _) => PRINT,
            ('q', _) => QUIT,
            ('z', false) => UNDO,
            ('z', true) | ('y', _) => REDO,
            ('c', _) => COPY,
            ('a', _) => SELECT_ALL,
            ('f', _) => FIND,
            ('+' | '=', _) => ZOOM_IN,
            ('-', _) => ZOOM_OUT,
            ('0', _) => FULL_SIZE,
            _ => return,
        }
    } else {
        match key.keycode {
            ui::KEY_ESCAPE => return escape(),
            ui::KEY_DELETE | ui::KEY_BACKSPACE => DELETE,
            ui::KEY_ENTER => EDIT_TEXT,
            ui::KEY_F3 => FIND_NEXT,
            ui::KEY_PAGE_UP => PREVIOUS,
            ui::KEY_PAGE_DOWN => NEXT,
            ui::KEY_HOME => return go_to(0),
            ui::KEY_END => return go_to(app().layout.pages.len().saturating_sub(1)),
            ui::KEY_UP => return arrow(0, -1),
            ui::KEY_DOWN => return arrow(0, 1),
            ui::KEY_LEFT => return arrow(-1, 0),
            ui::KEY_RIGHT => return arrow(1, 0),
            _ => return,
        }
    };
    if enabled(command) {
        run(command);
    }
}

fn escape() {
    let a = app();
    if !writing::finish() {
        a.chosen = None;
        a.note = None;
    }
    a.drag = crate::pointer::Drag::None;
    a.tool = Tool::Select;
    changed();
}

/// Moves the chosen note, or the pages.
fn arrow(x: i32, y: i32) {
    let a = app();
    let Some((page, object)) = a.note else {
        let (sx, sy) = a.main.offset();
        a.main.scroll_to(sx + x * 48, sy + y * 48);
        a.dirty = true;
        return;
    };
    let turned = a.doc.as_ref().map_or(0, |d| d.editor.document().pages()[page].rotation);
    // On the page as it lies in the file.
    let (dx, dy) = match turned {
        90 => (y, x),
        180 => (-x, y),
        270 => (-y, -x),
        _ => (x, -y),
    };
    let step = if ui::get_modifiers() & ui::MOD_SHIFT != 0 { 10. } else { 1. };
    if !may_change(|| {}) {
        return;
    }
    let Some(doc) = &mut a.doc else { return };
    let Some(note) = doc.editor.note(object).filter(|n| !n.locked) else { return };
    if matches!(note.kind, Kind::Highlight | Kind::Underline | Kind::Strike) {
        return;
    }
    let (dx, dy) = (dx as f64 * step, dy as f64 * step);
    doc.editor.place_note(object, [note.area[0] + dx, note.area[1] + dy, note.area[2] + dx, note.area[3] + dy]);
    notes_changed(page);
    changed();
}

/// Which style the tool has, or what is chosen.
pub fn style_of(tool: Tool) -> usize {
    let of_kind = |kind| match kind {
        Kind::Text => 0,
        Kind::Highlight => 1,
        Kind::Underline => 2,
        Kind::Strike => 3,
        Kind::Ink => 4,
        Kind::Note => 6,
        _ => 5,
    };
    match tool {
        Tool::Text => 0,
        Tool::Mark(kind) => of_kind(kind),
        Tool::Pen => 4,
        Tool::Shape(_) => 5,
        Tool::Note => 6,
        Tool::Select => chosen_note().map_or(0, |n| of_kind(n.kind)),
    }
}
fn chosen_note() -> Option<libpdfedit::Note> {
    let a = app();
    a.doc.as_ref()?.editor.note(a.note?.1)
}
fn can_style(kind: Kind) -> bool {
    !matches!(kind, Kind::Picture | Kind::Other | Kind::Field | Kind::Link)
}

/// Changes the look of what is chosen, and of what comes next.
fn restyle(change: impl Fn(&mut libpdfedit::Style)) {
    let a = app();
    change(&mut a.styles[style_of(a.tool)]);
    let note = chosen_note().filter(|n| can_style(n.kind) && !n.locked);
    if let (Some(note), Some((page, object)), true) = (note, a.note, may_change(|| {})) {
        let mut style = note.style;
        change(&mut style);
        if let Some(doc) = &mut a.doc {
            doc.editor.change_style(object, style);
        }
        notes_changed(page);
    }
    changed();
}

/// Asks once before a signature is lost. `then` runs if the user agrees later.
pub fn may_change(then: impl Fn() + 'static) -> bool {
    let Some(doc) = &app().doc else { return false };
    if doc.agreed || !doc.editor.document().is_signed() {
        return doc.editor.can_change();
    }
    ui::MessageBox::question(&app().win, t("PDF Editor"), t("Change a signed file?"), t("The signature does not cover your changes and may become invalid."), t("Change"), false, move |yes| {
        if let Some(doc) = app().doc.as_mut().filter(|_| yes) {
            doc.agreed = true;
            then();
        }
    });
    false
}

pub fn notes_changed(page: usize) {
    let a = app();
    a.paint.forget(false);
    if let Some(p) = a.doc.as_ref().and_then(|d| d.editor.document().pages().get(page)) {
        a.thumbs.forget(p.object);
    }
}
/// After the text of a page changed.
pub fn page_changed(page: usize) {
    notes_changed(page);
    app().paint.forget(true);
    search::again();
}
/// After pages came, went or moved.
pub fn pages_changed() {
    let a = app();
    a.paint.forget(true);
    a.thumbs.pages_changed();
    a.thumbs.drag = None;
    a.drag = crate::pointer::Drag::None;
    a.chosen = None;
    if a.doc.as_ref().is_some_and(|d| a.note.is_some_and(|n| !d.editor.document().annotations(n.0).contains(&n.1))) {
        a.note = None;
    }
    arrange(None);
    search::again();
    changed();
}

pub fn enabled(id: u32) -> bool {
    let a = app();
    let Some(doc) = &a.doc else { return matches!(id, OPEN | QUIT | SIDEBAR) };
    let note = chosen_note();
    let count = doc.editor.document().pages().len();
    let can = doc.editor.can_change();
    match id {
        // What is still being written counts too.
        SAVE => a.field.is_some() || doc.editor.is_changed() || doc.path.is_empty(),
        UNDO => doc.editor.can_undo(),
        REDO => doc.editor.can_redo(),
        COPY => a.chosen.is_some(),
        FIND_NEXT => a.search.found() > 0,
        EDIT_TEXT => note.map_or_else(|| can && writing::chosen_line().is_some(), |n| matches!(n.kind, Kind::Text | Kind::Note) && !n.locked),
        DELETE => note.is_some_and(|n| !n.locked),
        LARGER | SMALLER => a.tool != Tool::Select || note.is_some_and(|n| matches!(n.kind, Kind::Text | Kind::Ink | Kind::Square | Kind::Circle | Kind::Line | Kind::Arrow)),
        FILL => matches!(a.tool, Tool::Text | Tool::Shape(Kind::Square | Kind::Circle)) || note.is_some_and(|n| matches!(n.kind, Kind::Text | Kind::Square | Kind::Circle)),
        ADD_FILE | TEXT..=SHAPE | TURN_LEFT | TURN_RIGHT | EMPTY_PAGE => can,
        REMOVE_PAGES => can && a.thumbs.chosen(a.page).len() < count,
        PAGE_UP => can && a.thumbs.chosen(a.page)[0] > 0,
        PAGE_DOWN => can && a.thumbs.chosen(a.page).last().is_some_and(|p| p + 1 < count),
        PREVIOUS => a.page > 0,
        NEXT => a.page + 1 < count,
        _ => true,
    }
}
fn checked(id: u32) -> bool {
    let a = app();
    match id {
        SELECT => a.tool == Tool::Select,
        TEXT => a.tool == Tool::Text,
        NOTE => a.tool == Tool::Note,
        PEN => a.tool == Tool::Pen,
        HIGHLIGHT => a.tool == Tool::Mark(Kind::Highlight),
        UNDERLINE => a.tool == Tool::Mark(Kind::Underline),
        STRIKE => a.tool == Tool::Mark(Kind::Strike),
        SHAPE => matches!(a.tool, Tool::Shape(_)),
        SQUARE => a.tool == Tool::Shape(Kind::Square),
        CIRCLE => a.tool == Tool::Shape(Kind::Circle),
        LINE => a.tool == Tool::Shape(Kind::Line),
        ARROW => a.tool == Tool::Shape(Kind::Arrow),
        FILL => chosen_note().map_or(a.styles[style_of(a.tool)].fill.is_some(), |n| n.style.fill.is_some()),
        FIT_WIDTH => a.zoom == Zoom::Width,
        FIT_PAGE => a.zoom == Zoom::Page,
        SIDEBAR => a.thumbs.visible,
        _ => false,
    }
}

/// Greys out what is not possible and marks what is on.
pub fn show_state() {
    let a = app();
    for &id in ALL {
        let flags = if enabled(id) { 0 } else { ui::MENU_FLAG_DISABLED } | if checked(id) { ui::MENU_FLAG_CHECKED } else { 0 };
        a.menu.update_item(id, flags);
    }
    let tc = ui::theme::colors();
    for (id, glyph, button) in &a.tools {
        let (on, can) = (checked(*id) && *id != SIDEBAR && a.doc.is_some(), enabled(*id) && (*id != SELECT || a.doc.is_some()));
        let glyph = match a.shape {
            Kind::Circle if *id == SHAPE => "circle",
            Kind::Line if *id == SHAPE => "line",
            Kind::Arrow if *id == SHAPE => "arrow-up-right",
            _ => glyph,
        };
        button.set_color(if on { tc.control_bg } else { tc.toolbar_bg });
        button.set_system_icon(glyph, ui::IconType::Outline, if on { tc.accent } else { tc.text }, 19);
        button.set_enabled(can);
    }
    let style = chosen_note().filter(|n| can_style(n.kind)).map_or(a.styles[style_of(a.tool)].clone(), |n| n.style);
    let part = |v: f64| (v.clamp(0., 1.) * 255. + 0.5) as u32;
    a.colour.set_selected_color(0xff00_0000 | part(style.colour[0]) << 16 | part(style.colour[1]) << 8 | part(style.colour[2]));
    a.colour.set_enabled(a.doc.is_some());
    a.find.set_enabled(a.doc.is_some());
}

fn with_doc(change: impl FnOnce(&mut Doc)) {
    if let Some(doc) = &mut app().doc {
        change(doc);
    }
}
/// The chosen pages, for a change of them.
fn with_pages(change: impl FnOnce(&mut Doc, &[usize])) {
    let a = app();
    let pages = a.thumbs.chosen(a.page);
    with_doc(|doc| change(doc, &pages));
    pages_changed();
}

/// Marks the chosen text.
pub fn mark(kind: Kind) {
    let a = app();
    let (Some((page, range)), Some(doc)) = (a.chosen.take(), &mut a.doc) else { return };
    let drawing = a.paint.drawing(doc, page);
    let lines = words::quads(&drawing.letters, range.clone());
    let text = words::text(&drawing.letters, range);
    let style = a.styles[style_of(Tool::Mark(kind))].clone();
    a.note = doc.editor.add_note(page, Shape::Mark { kind, lines, text: &text }, &style).map(|n| (page, n));
    if a.tool != Tool::Select {
        a.note = None;
    }
    notes_changed(page);
}

pub fn run(id: u32) {
    let a = app();
    a.drag = crate::pointer::Drag::None;
    let field = if matches!(id, COPY | SELECT_ALL) { false } else { writing::finish() };
    if a.asking {
        return;
    }
    if a.doc.is_none() && !matches!(id, OPEN | QUIT | SIDEBAR) {
        return;
    }
    let changes = matches!(id, ADD_FILE | DELETE | TEXT..=SHAPE | EDIT_TEXT | TURN_LEFT..=REMOVE_PAGES);
    if changes && !may_change(move || run(id)) {
        return;
    }
    let take = |tool: Tool| {
        let a = app();
        // The same command again puts the tool down.
        a.tool = if a.tool == tool { Tool::Select } else { tool };
        a.note = None;
        if let (Tool::Mark(kind), true) = (tool, a.chosen.is_some()) {
            a.tool = Tool::Select;
            mark(kind);
        } else if !matches!(tool, Tool::Mark(_)) {
            a.chosen = None;
        }
    };
    let shape = |kind| {
        app().shape = kind;
        take(Tool::Shape(kind));
    };
    match id {
        OPEN => return files::leave(files::open_dialog),
        SAVE => return files::save(),
        SAVE_AS => {
            files::save_as();
        }
        ADD_FILE => return files::add_pages(),
        EXTRACT => return files::extract(),
        PRINT => return files::print(),
        QUIT => return files::leave(ui::quit),
        UNDO | REDO if !(field && id == REDO) => {
            with_doc(|d| {
                if id == UNDO { d.editor.undo() } else { d.editor.redo() };
            });
            return pages_changed();
        }
        COPY => {
            if let (Some((page, range)), Some(doc)) = (&a.chosen, &a.doc) {
                ui::clipboard_set(&words::text(&a.paint.drawing(doc, *page).letters, range.clone()));
            }
            return;
        }
        SELECT_ALL => {
            if let Some(doc) = &a.doc {
                let count = a.paint.drawing(doc, a.page).letters.len();
                a.note = None;
                a.chosen = (count > 0).then(|| (a.page, 0..count));
            }
        }
        FIND => {
            a.find.focus();
            return;
        }
        FIND_NEXT => return search::next(1),
        EDIT_TEXT => writing::edit(),
        DELETE => {
            if let Some((page, note)) = a.note.take() {
                with_doc(|d| d.editor.remove_note(page, note));
                notes_changed(page);
            }
        }
        SELECT => {
            a.tool = Tool::Select;
        }
        TEXT => take(Tool::Text),
        NOTE => take(Tool::Note),
        PEN => take(Tool::Pen),
        HIGHLIGHT => take(Tool::Mark(Kind::Highlight)),
        UNDERLINE => take(Tool::Mark(Kind::Underline)),
        STRIKE => take(Tool::Mark(Kind::Strike)),
        SHAPE => take(Tool::Shape(a.shape)),
        SQUARE => shape(Kind::Square),
        CIRCLE => shape(Kind::Circle),
        LINE => shape(Kind::Line),
        ARROW => shape(Kind::Arrow),
        PICTURE => return files::insert_picture(),
        SIGNATURE => return dialogs::signature(),
        LARGER | SMALLER => {
            let text = style_of(a.tool) == 0;
            return restyle(|style| {
                let (value, steps): (&mut f64, &[f64]) = if text {
                    (&mut style.size, &[8., 9., 10., 11., 12., 14., 16., 18., 20., 24., 28., 32., 36., 48., 60., 72., 96.])
                } else {
                    (&mut style.width, &[0.5, 1., 1.5, 2., 3., 4., 6., 8., 10., 14., 20.])
                };
                let now = *value;
                let next = if id == LARGER { steps.iter().find(|s| **s > now) } else { steps.iter().rev().find(|s| **s < now) };
                *value = next.copied().unwrap_or(now);
            });
        }
        FILL => {
            let on = !checked(FILL);
            return restyle(|style| {
                // A light tone of the colour, that text is still read on.
                style.fill = on.then(|| style.colour.map(|v| 0.8 + v * 0.2));
            });
        }
        TURN_LEFT | TURN_RIGHT => return with_pages(|d, pages| d.editor.turn_pages(pages, if id == TURN_LEFT { -90 } else { 90 })),
        EMPTY_PAGE => {
            let at = a.thumbs.chosen(a.page).last().map_or(0, |p| p + 1);
            with_doc(|d| {
                let (w, h) = d.editor.page_size(at - 1);
                d.editor.insert_page(at, w, h);
            });
            a.thumbs.choose(vec![at]);
            pages_changed();
            return go_to(at);
        }
        PAGE_UP | PAGE_DOWN => {
            let pages = a.thumbs.chosen(a.page);
            let to = if id == PAGE_UP { pages[0].saturating_sub(1) } else { pages[pages.len() - 1] + 2 };
            return move_pages(to);
        }
        REMOVE_PAGES => {
            let pages = a.thumbs.chosen(a.page);
            let question = if pages.len() == 1 { anyos_std::i18n::tf("Delete page {}?", &[&(pages[0] + 1)]) } else { anyos_std::i18n::tf("Delete {} pages?", &[&pages.len()]) };
            let detail = t(if pages.len() == 1 { "The page disappears. Its content stays in the file until you save the other pages as a new file." } else { "The pages disappear. Their content stays in the file until you save the other pages as a new file." });
            ui::MessageBox::question(&a.win, t("Delete pages…").trim_end_matches(['…', ' ']), &question, detail, t("Delete"), true, move |yes| {
                if !yes {
                    return;
                }
                with_doc(|d| {
                    d.editor.remove_pages(&pages);
                });
                app().thumbs.choose(Vec::new());
                pages_changed();
            });
            return;
        }
        ZOOM_IN | ZOOM_OUT => {
            let now = a.layout.scale / crate::layout::FULL * 100.;
            let steps = [25, 33, 50, 67, 75, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400];
            let next = if id == ZOOM_IN { steps.iter().find(|s| **s as f64 > now + 1.) } else { steps.iter().rev().find(|s| (**s as f64) < now - 1.) };
            if let Some(percent) = next {
                a.zoom = Zoom::Percent(*percent);
                arrange(None);
            }
        }
        FULL_SIZE | FIT_WIDTH | FIT_PAGE => {
            a.zoom = match id {
                FULL_SIZE => Zoom::Percent(100),
                FIT_WIDTH => Zoom::Width,
                _ => Zoom::Page,
            };
            arrange(None);
        }
        PREVIOUS => return go_to(a.page.saturating_sub(1)),
        NEXT => return go_to(a.page + 1),
        SIDEBAR => {
            a.thumbs.visible = !a.thumbs.visible;
            a.side.scroll.set_visible(a.thumbs.visible && a.doc.is_some());
        }
        _ => {}
    }
    changed();
}

/// Puts the chosen pages in front of another one.
pub fn move_pages(to: usize) {
    let a = app();
    let pages = a.thumbs.chosen(a.page);
    let first = to - pages.iter().filter(|p| **p < to).count();
    with_doc(|d| d.editor.move_pages(&pages, to));
    a.thumbs.choose((first..first + pages.len()).collect());
    pages_changed();
    go_to(first);
    thumbs::reveal(first);
}
