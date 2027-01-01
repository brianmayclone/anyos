//! The commands: menus, buttons and keys.
use crate::Desk;
use anyos_std::i18n::t;
use anyos_std::String;
use libanyui_client as ui;
use libpages::{Arrange, Paged, Reaction, Search, Zoom};
use libpdfpages::{Kind, PdfPages, Style, Tool};
use ui::Widget;

// All numbers lie from 1000 to 1099. The first two belong into the menu for
// files, which the program makes.
pub const ADD_FILE: u32 = 1004;
pub const EXTRACT: u32 = 1005;
pub const UNDO: u32 = 1010;
pub const REDO: u32 = 1011;
pub const COPY: u32 = 1012;
pub const SELECT_ALL: u32 = 1013;
pub const FIND: u32 = 1014;
pub const FIND_NEXT: u32 = 1015;
pub const EDIT_TEXT: u32 = 1016;
pub const DELETE: u32 = 1017;
pub const SELECT: u32 = 1020;
pub const TEXT: u32 = 1021;
pub const NOTE: u32 = 1022;
pub const PICTURE: u32 = 1023;
pub const SIGNATURE: u32 = 1024;
pub const SQUARE: u32 = 1025;
pub const CIRCLE: u32 = 1026;
pub const LINE: u32 = 1027;
pub const ARROW: u32 = 1028;
pub const HIGHLIGHT: u32 = 1029;
pub const UNDERLINE: u32 = 1030;
pub const STRIKE: u32 = 1031;
pub const PEN: u32 = 1032;
pub const SHAPE: u32 = 1033;
pub const LARGER: u32 = 1034;
pub const SMALLER: u32 = 1035;
pub const FILL: u32 = 1036;
pub const TURN_LEFT: u32 = 1040;
pub const TURN_RIGHT: u32 = 1041;
pub const EMPTY_PAGE: u32 = 1042;
pub const PAGE_UP: u32 = 1043;
pub const PAGE_DOWN: u32 = 1044;
pub const REMOVE_PAGES: u32 = 1045;
pub const ZOOM_IN: u32 = 1050;
pub const ZOOM_OUT: u32 = 1051;
pub const FULL_SIZE: u32 = 1052;
pub const FIT_WIDTH: u32 = 1053;
pub const FIT_PAGE: u32 = 1054;
pub const PREVIOUS: u32 = 1055;
pub const NEXT: u32 = 1056;
pub const SIDEBAR: u32 = 1057;

/// Number, symbol and tip. 0 is a line between two groups.
pub(crate) const TOOLBAR: &[(u32, &str, &str)] = &[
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
    ADD_FILE, EXTRACT, UNDO, REDO, COPY, SELECT_ALL, FIND, FIND_NEXT, EDIT_TEXT, DELETE, TEXT, NOTE, PICTURE,
    SIGNATURE, SQUARE, CIRCLE, LINE, ARROW, HIGHLIGHT, UNDERLINE, STRIKE, PEN, LARGER, SMALLER, FILL, TURN_LEFT, TURN_RIGHT, EMPTY_PAGE,
    PAGE_UP, PAGE_DOWN, REMOVE_PAGES, ZOOM_IN, ZOOM_OUT, FULL_SIZE, FIT_WIDTH, FIT_PAGE, PREVIOUS, NEXT, SIDEBAR,
];

/// The names of the keys as they stand on the keyboard.
pub fn keys(combination: &str) -> String {
    combination.replace("Ctrl", t("Ctrl")).replace("Shift", t("Shift"))
}

/// Adds the menus for editing, inserting, pages and the view.
pub fn menus(builder: ui::MenuBarBuilder) -> ui::MenuBarBuilder {
    builder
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

impl Desk {
    pub(crate) fn search(self, text: String) {
        let Some((view, pdf)) = (self.pdf)() else { return };
        pdf.find(&Search { text, from: view.page(), ..Default::default() });
        view.searches();
        (self.host.after)(&Reaction::subject());
    }
    pub(crate) fn find_next(self, back: bool) {
        if let Some((_, pdf)) = (self.pdf)() {
            let next = pdf.find_next(back);
            self.host.react(Reaction { subject: next.used, ..next });
        }
    }

    /// Says whether the key meant something here. Keys for files come first
    /// in the program.
    pub fn key(self, key: &ui::KeyEvent) -> bool {
        let letter = char::from_u32(key.char_code).unwrap_or('\0').to_ascii_lowercase();
        let command = if key.ctrl() && !key.alt() {
            match (letter, key.shift()) {
                ('z', false) => UNDO,
                ('z', true) | ('y', _) => REDO,
                ('c', _) => COPY,
                ('a', _) => SELECT_ALL,
                ('f', _) => FIND,
                ('+' | '=', _) => ZOOM_IN,
                ('-', _) => ZOOM_OUT,
                ('0', _) => FULL_SIZE,
                _ => return false,
            }
        } else {
            // Chosen things come first, then the keys move the pages.
            if self.host.key(key) {
                return true;
            }
            if (self.pdf)().is_none_or(|(view, _)| view.has_field()) {
                return false;
            }
            match key.keycode {
                ui::KEY_F3 => { self.find_next(key.shift()); return true; }
                ui::KEY_PAGE_UP => PREVIOUS,
                ui::KEY_PAGE_DOWN => NEXT,
                ui::KEY_HOME => { self.go_to(0); return true; }
                ui::KEY_END => { self.go_to(usize::MAX); return true; }
                ui::KEY_UP => { self.scroll(0, -1); return true; }
                ui::KEY_DOWN => { self.scroll(0, 1); return true; }
                ui::KEY_LEFT => { self.scroll(-1, 0); return true; }
                ui::KEY_RIGHT => { self.scroll(1, 0); return true; }
                _ => return false,
            }
        };
        if self.enabled(command) {
            (self.run)(command);
        }
        true
    }


    fn scroll(self, x: i32, y: i32) {
        if let Some((view, _)) = (self.pdf)() {
            let (sx, sy) = view.main.offset();
            view.main.scroll_to(sx + x * 48, sy + y * 48);
            view.redraw();
        }
    }
    fn go_to(self, page: usize) {
        if let Some((view, pdf)) = (self.pdf)() {
            view.go_to(page.min(pdf.pages() - 1));
            (self.host.after)(&Reaction::subject());
        }
    }
    pub(crate) fn restyle(self, change: impl Fn(&mut Style)) {
        if let Some((_, pdf)) = (self.pdf)() {
            self.host.react(pdf.restyle(change));
        }
    }

    pub fn enabled(self, id: u32) -> bool {
        let Some((view, pdf)) = (self.pdf)() else { return false };
        let (note, tool, chosen, count) = (pdf.note(), pdf.tool(), view.chosen(), pdf.pages());
        let can = pdf.can_arrange();
        match id {
            UNDO => pdf.editor().can_undo(),
            REDO => pdf.editor().can_redo(),
            COPY => pdf.has_text(),
            FIND_NEXT => pdf.found().0 > 0,
            EDIT_TEXT => pdf.can_edit(),
            DELETE => note.is_some_and(|n| !n.locked),
            LARGER | SMALLER => tool != Tool::Select || note.is_some_and(|n| matches!(n.kind, Kind::Text | Kind::Ink | Kind::Square | Kind::Circle | Kind::Line | Kind::Arrow)),
            FILL => matches!(tool, Tool::Text | Tool::Shape(Kind::Square | Kind::Circle)) || note.is_some_and(|n| matches!(n.kind, Kind::Text | Kind::Square | Kind::Circle)),
            ADD_FILE | TEXT..=SHAPE | TURN_LEFT | TURN_RIGHT | EMPTY_PAGE => can,
            REMOVE_PAGES => can && chosen.len() < count,
            PAGE_UP => can && chosen[0] > 0,
            PAGE_DOWN => can && chosen.last().is_some_and(|p| p + 1 < count),
            PREVIOUS => view.page() > 0,
            NEXT => view.page() + 1 < count,
            _ => true,
        }
    }
    fn checked(self, id: u32) -> bool {
        let Some((view, pdf)) = (self.pdf)() else { return false };
        let tool = pdf.tool();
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
            FILL => pdf.style().fill.is_some(),
            FIT_WIDTH => view.zoom() == Zoom::Width,
            FIT_PAGE => view.zoom() == Zoom::Page,
            SIDEBAR => view.thumbs.is_visible(),
            _ => false,
        }
    }


    /// Greys out what is not possible and marks what is on, in the toolbar
    /// and in the menus.
    pub fn show_state(self, menu: &ui::MenuBar) {
        for &id in ALL {
            let flags = if self.enabled(id) { 0 } else { ui::MENU_FLAG_DISABLED } | if self.checked(id) { ui::MENU_FLAG_CHECKED } else { 0 };
            menu.update_item(id, flags);
        }
        let (bar, tc, open) = ((self.bar)(), ui::theme::colors(), (self.pdf)());
        bar.bar.set_color(tc.toolbar_bg);
        for (id, glyph, button) in &bar.tools {
            let on = self.checked(*id) && *id != SIDEBAR;
            let glyph = match bar.shape {
                Kind::Circle if *id == SHAPE => "circle",
                Kind::Line if *id == SHAPE => "line",
                Kind::Arrow if *id == SHAPE => "arrow-up-right",
                _ => glyph,
            };
            button.set_color(if on { tc.control_bg } else { tc.toolbar_bg });
            button.set_system_icon(glyph, ui::IconType::Outline, if on { tc.accent } else { tc.text }, 19);
            // The program knows about its own.
            if (UNDO..UNDO + 90).contains(id) {
                button.set_enabled(self.enabled(*id));
            }
        }
        bar.colour.set_enabled(open.is_some());
        bar.find.set_enabled(open.is_some());
        let part = |v: f64| (v.clamp(0., 1.) * 255. + 0.5) as u32;
        let colour = open.map_or([0.; 3], |(_, pdf)| pdf.style().colour);
        bar.colour.set_selected_color(0xff00_0000 | part(colour[0]) << 16 | part(colour[1]) << 8 | part(colour[2]));
    }

    /// Runs a command from here. False: the number belongs to the program.
    pub fn run(self, id: u32) -> bool {
        if !(1000..1100).contains(&id) {
            return false;
        }
        let written = (self.pdf)().is_some_and(|(view, _)| view.has_field());
        if !matches!(id, COPY | SELECT_ALL) && !self.finish(id) {
            return true;
        }
        let Some((view, pdf)) = (self.pdf)() else { return true };
        let changes = matches!(id, ADD_FILE | DELETE | TEXT..=SHAPE | EDIT_TEXT | TURN_LEFT..=REMOVE_PAGES);
        if changes && pdf.has_to_ask() {
            (self.bar)().again = Some(id);
            self.host.react(pdf.ask());
            return true;
        }
        // The same command again puts the tool down.
        let take = |pdf: &mut PdfPages, tool: Tool| self.host.react(if pdf.tool() == tool { pdf.set_tool(Tool::Select) } else { pdf.set_tool(tool) });
        let shape = |pdf: &mut PdfPages, kind| {
            (self.bar)().shape = kind;
            take(pdf, Tool::Shape(kind));
        };
        let pages = view.chosen();
        match id {
            ADD_FILE => self.add_pages(),
            EXTRACT => self.extract(),
            UNDO => self.host.react(pdf.undo()),
            // What was just written stays.
            REDO if !written => self.host.react(pdf.redo()),
            COPY => {
                if let Some(text) = pdf.copy() {
                    ui::clipboard_set(&text);
                }
            }
            SELECT_ALL => self.host.react(pdf.select_all(view.page())),
            FIND => (self.bar)().find.focus(),
            FIND_NEXT => self.find_next(false),
            EDIT_TEXT => self.host.react(pdf.edit()),
            DELETE => self.host.react(pdf.delete()),
            SELECT => self.host.react(pdf.set_tool(Tool::Select)),
            TEXT => take(pdf, Tool::Text),
            NOTE => take(pdf, Tool::Note),
            PEN => take(pdf, Tool::Pen),
            HIGHLIGHT => take(pdf, Tool::Mark(Kind::Highlight)),
            UNDERLINE => take(pdf, Tool::Mark(Kind::Underline)),
            STRIKE => take(pdf, Tool::Mark(Kind::Strike)),
            SHAPE => take(pdf, Tool::Shape((self.bar)().shape)),
            SQUARE => shape(pdf, Kind::Square),
            CIRCLE => shape(pdf, Kind::Circle),
            LINE => shape(pdf, Kind::Line),
            ARROW => shape(pdf, Kind::Arrow),
            PICTURE => self.insert_picture(),
            SIGNATURE => self.signature(),
            LARGER | SMALLER => {
                let text = pdf.tool() == Tool::Text || pdf.tool() == Tool::Select && pdf.note().is_none_or(|n| n.kind == Kind::Text);
                self.restyle(|style| {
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
                let on = !self.checked(FILL);
                self.restyle(|style| {
                    // A light tone of the colour, that text is still read on.
                    style.fill = on.then(|| style.colour.map(|v| 0.8 + v * 0.2));
                });
            }
            TURN_LEFT => self.host.arrange(Arrange::Rotate { pages, quarter: -1 }),
            TURN_RIGHT => self.host.arrange(Arrange::Rotate { pages, quarter: 1 }),
            EMPTY_PAGE => self.host.arrange(Arrange::Insert(pages[pages.len() - 1] + 1)),
            PAGE_UP => self.host.arrange(Arrange::Move { to: pages[0].saturating_sub(1), pages }),
            PAGE_DOWN => self.host.arrange(Arrange::Move { to: pages[pages.len() - 1] + 2, pages }),
            REMOVE_PAGES => self.host.arrange(Arrange::Delete(pages)),
            ZOOM_IN | ZOOM_OUT => view.zoom_by(pdf, id == ZOOM_IN, None),
            FULL_SIZE => view.set_zoom(pdf, Zoom::Percent(100), None),
            FIT_WIDTH => view.set_zoom(pdf, Zoom::Width, None),
            FIT_PAGE => view.set_zoom(pdf, Zoom::Page, None),
            PREVIOUS => self.go_to(view.page().saturating_sub(1)),
            NEXT => self.go_to(view.page() + 1),
            SIDEBAR => view.thumbs.show(!view.thumbs.is_visible()),
            _ => {}
        }
        // Menus, title and status bar follow.
        (self.host.after)(&Reaction::subject());
        true
    }

}
