//! Commands of the menus, the toolbar and the keyboard.
use crate::{app, changed, dialogs, files, status, ui, HOST};
use anyos_std::i18n::t;
use libpages::{Arrange, Paged, Search, Zoom};
use libpdfpages::{Kind, PdfPages, Style, Tool};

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
        app().view.theme_changed();
        changed();
    });
    a.win.on_key_down(key);
    a.colour.on_color_selected(|e| {
        let colour = libpages::pixels::rgb(e.color);
        restyle(|style| style.colour = colour);
    });
    a.find.on_text_changed(|e| {
        let a = app();
        let Some(doc) = &mut a.doc else { return };
        doc.pdf.find(&Search { text: e.text(), from: a.view.page(), ..Default::default() });
        a.view.searches();
        show_state();
        status();
    });
    a.find.on_submit(|_| find_next(ui::get_modifiers() & ui::MOD_SHIFT != 0));
}

fn find_next(back: bool) {
    if let Some(doc) = &mut app().doc {
        HOST.react(doc.pdf.find_next(back));
        status();
    }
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
        // Chosen things come first, then the keys move the pages.
        if HOST.key(key) || app().view.has_field() {
            return;
        }
        match key.keycode {
            ui::KEY_F3 => return find_next(key.shift()),
            ui::KEY_PAGE_UP => PREVIOUS,
            ui::KEY_PAGE_DOWN => NEXT,
            ui::KEY_HOME => return go_to(0),
            ui::KEY_END => return go_to(usize::MAX),
            ui::KEY_UP => return scroll(0, -1),
            ui::KEY_DOWN => return scroll(0, 1),
            ui::KEY_LEFT => return scroll(-1, 0),
            ui::KEY_RIGHT => return scroll(1, 0),
            _ => return,
        }
    };
    if enabled(command) {
        run(command);
    }
}

fn scroll(x: i32, y: i32) {
    let view = &mut app().view;
    let (sx, sy) = view.main.offset();
    view.main.scroll_to(sx + x * 48, sy + y * 48);
    view.redraw();
}
fn go_to(page: usize) {
    let a = app();
    let Some(doc) = &a.doc else { return };
    a.view.go_to(page.min(doc.pdf.pages() - 1));
    changed();
}

fn restyle(change: impl Fn(&mut Style)) {
    if let Some(doc) = &mut app().doc {
        HOST.react(doc.pdf.restyle(change));
    }
}

pub fn enabled(id: u32) -> bool {
    let a = app();
    let Some(doc) = &a.doc else { return matches!(id, OPEN | QUIT | SIDEBAR) };
    let (note, tool, chosen, count) = (doc.pdf.note(), doc.pdf.tool(), a.view.chosen(), doc.pdf.pages());
    let can = doc.pdf.can_arrange();
    match id {
        SAVE => doc.pdf.is_changed() || doc.path.is_empty(),
        UNDO => doc.pdf.editor().can_undo(),
        REDO => doc.pdf.editor().can_redo(),
        COPY => doc.pdf.has_text(),
        FIND_NEXT => doc.pdf.found().0 > 0,
        EDIT_TEXT => doc.pdf.can_edit(),
        DELETE => note.is_some_and(|n| !n.locked),
        LARGER | SMALLER => tool != Tool::Select || note.is_some_and(|n| matches!(n.kind, Kind::Text | Kind::Ink | Kind::Square | Kind::Circle | Kind::Line | Kind::Arrow)),
        FILL => matches!(tool, Tool::Text | Tool::Shape(Kind::Square | Kind::Circle)) || note.is_some_and(|n| matches!(n.kind, Kind::Text | Kind::Square | Kind::Circle)),
        ADD_FILE | TEXT..=SHAPE | TURN_LEFT | TURN_RIGHT | EMPTY_PAGE => can,
        REMOVE_PAGES => can && chosen.len() < count,
        PAGE_UP => can && chosen[0] > 0,
        PAGE_DOWN => can && chosen.last().is_some_and(|p| p + 1 < count),
        PREVIOUS => a.view.page() > 0,
        NEXT => a.view.page() + 1 < count,
        _ => true,
    }
}
fn checked(id: u32) -> bool {
    let a = app();
    let Some(doc) = &a.doc else { return id == SIDEBAR && a.view.thumbs.is_visible() };
    let tool = doc.pdf.tool();
    match id {
        SELECT => tool == Tool::Select,
        TEXT => tool == Tool::Text,
        NOTE => tool == Tool::Note,
        PEN => tool == Tool::Pen,
        HIGHLIGHT => tool == Tool::Mark(Kind::Highlight),
        UNDERLINE => tool == Tool::Mark(Kind::Underline),
        STRIKE => tool == Tool::Mark(Kind::Strike),
        SHAPE => matches!(tool, Tool::Shape(_)),
        SQUARE => tool == Tool::Shape(Kind::Square),
        CIRCLE => tool == Tool::Shape(Kind::Circle),
        LINE => tool == Tool::Shape(Kind::Line),
        ARROW => tool == Tool::Shape(Kind::Arrow),
        FILL => doc.pdf.style().fill.is_some(),
        FIT_WIDTH => a.view.zoom() == Zoom::Width,
        FIT_PAGE => a.view.zoom() == Zoom::Page,
        SIDEBAR => a.view.thumbs.is_visible(),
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
    let part = |v: f64| (v.clamp(0., 1.) * 255. + 0.5) as u32;
    let colour = a.doc.as_ref().map_or([0.; 3], |d| d.pdf.style().colour);
    a.colour.set_selected_color(0xff00_0000 | part(colour[0]) << 16 | part(colour[1]) << 8 | part(colour[2]));
    a.colour.set_enabled(a.doc.is_some());
    a.find.set_enabled(a.doc.is_some());
}

pub fn run(id: u32) {
    let a = app();
    let written = a.view.has_field();
    let asking = a.view.is_asking();
    if !matches!(id, COPY | SELECT_ALL) && !HOST.finish() {
        // It goes on after a yes.
        if !asking {
            a.again = Some(id);
        }
        return;
    }
    let Some(doc) = &mut a.doc else {
        match id {
            OPEN => files::open_dialog(),
            QUIT => ui::quit(),
            SIDEBAR => sidebar(),
            _ => {}
        }
        return;
    };
    let pdf = &mut doc.pdf;
    let changes = matches!(id, ADD_FILE | DELETE | TEXT..=SHAPE | EDIT_TEXT | TURN_LEFT..=REMOVE_PAGES);
    if changes && pdf.has_to_ask() {
        a.again = Some(id);
        return HOST.react(pdf.ask());
    }
    // The same command again puts the tool down.
    let take = |pdf: &mut PdfPages, tool: Tool| HOST.react(if pdf.tool() == tool { pdf.set_tool(Tool::Select) } else { pdf.set_tool(tool) });
    let shape = |pdf: &mut PdfPages, kind| {
        app().shape = kind;
        take(pdf, Tool::Shape(kind));
    };
    let pages = a.view.chosen();
    match id {
        OPEN => files::leave(files::open_dialog),
        SAVE => files::save(),
        SAVE_AS => {
            files::save_as();
        }
        ADD_FILE => files::add_pages(),
        EXTRACT => files::extract(),
        PRINT => files::print(),
        QUIT => files::leave(ui::quit),
        UNDO => HOST.react(pdf.undo()),
        // What was just written stays.
        REDO if !written => HOST.react(pdf.redo()),
        COPY => {
            if let Some(text) = pdf.copy() {
                ui::clipboard_set(&text);
            }
        }
        SELECT_ALL => HOST.react(pdf.select_all(a.view.page())),
        FIND => a.find.focus(),
        FIND_NEXT => find_next(false),
        EDIT_TEXT => HOST.react(pdf.edit()),
        DELETE => HOST.react(pdf.delete()),
        SELECT => HOST.react(pdf.set_tool(Tool::Select)),
        TEXT => take(pdf, Tool::Text),
        NOTE => take(pdf, Tool::Note),
        PEN => take(pdf, Tool::Pen),
        HIGHLIGHT => take(pdf, Tool::Mark(Kind::Highlight)),
        UNDERLINE => take(pdf, Tool::Mark(Kind::Underline)),
        STRIKE => take(pdf, Tool::Mark(Kind::Strike)),
        SHAPE => take(pdf, Tool::Shape(a.shape)),
        SQUARE => shape(pdf, Kind::Square),
        CIRCLE => shape(pdf, Kind::Circle),
        LINE => shape(pdf, Kind::Line),
        ARROW => shape(pdf, Kind::Arrow),
        PICTURE => files::insert_picture(),
        SIGNATURE => dialogs::signature(),
        LARGER | SMALLER => {
            let text = pdf.tool() == Tool::Text || pdf.tool() == Tool::Select && pdf.note().is_none_or(|n| n.kind == Kind::Text);
            restyle(|style| {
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
            restyle(|style| {
                // A light tone of the colour, that text is still read on.
                style.fill = on.then(|| style.colour.map(|v| 0.8 + v * 0.2));
            });
        }
        TURN_LEFT => HOST.arrange(Arrange::Rotate { pages, quarter: -1 }),
        TURN_RIGHT => HOST.arrange(Arrange::Rotate { pages, quarter: 1 }),
        EMPTY_PAGE => HOST.arrange(Arrange::Insert(pages[pages.len() - 1] + 1)),
        PAGE_UP => HOST.arrange(Arrange::Move { to: pages[0].saturating_sub(1), pages }),
        PAGE_DOWN => HOST.arrange(Arrange::Move { to: pages[pages.len() - 1] + 2, pages }),
        REMOVE_PAGES => HOST.arrange(Arrange::Delete(pages)),
        ZOOM_IN | ZOOM_OUT => a.view.zoom_by(pdf, id == ZOOM_IN, None),
        FULL_SIZE => a.view.set_zoom(pdf, Zoom::Percent(100), None),
        FIT_WIDTH => a.view.set_zoom(pdf, Zoom::Width, None),
        FIT_PAGE => a.view.set_zoom(pdf, Zoom::Page, None),
        PREVIOUS => go_to(a.view.page().saturating_sub(1)),
        NEXT => go_to(a.view.page() + 1),
        SIDEBAR => sidebar(),
        _ => {}
    }
    changed();
}

fn sidebar() {
    let a = app();
    let on = !a.view.thumbs.is_visible();
    a.view.thumbs.show(on);
    if a.doc.is_none() {
        a.view.thumbs.pane.scroll.set_visible(false);
        show_state();
    }
}
