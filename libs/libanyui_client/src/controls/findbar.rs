//! A bar to find and replace text in a `TextEditor` or `RichTextEditor`.
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::{Cell, RefCell};

use crate::icon::IconType;
use crate::{
    get_key_info, theme, FindStep, KeyEvent, Label, PlainButton, RichTextEditor, TextEditor, TextField, View, Widget,
    DOCK_TOP, FIND_CASE, FIND_PATTERN, FIND_WORD, KEY_ESCAPE, KEY_F3,
};
use anyos_std::i18n::{t, tf};

const ROW: u32 = 38;
const FIELD: u32 = 240;

/// Dock it above the editor, call `attach` when another editor comes to the
/// front and `handle_key` for the keys that reach the window.
#[derive(Clone)]
pub struct FindBar {
    panel: View,
    inner: Rc<Inner>,
}

/// Text that a program shows itself, for [`FindBar::attach_own`].
pub trait Finds {
    fn focus(&self);
    /// Text to begin with, usually what is selected.
    fn selected_text(&self) -> String;
    /// Goes to a match and gives its number from 1, or 0, and how many there are.
    /// `flags` are `FIND_CASE` and `FIND_WORD`. An empty text takes the marks away.
    fn find(&self, text: &str, flags: u32, step: FindStep) -> (u32, u32);
    /// Replaces the match that is selected, or all. Gives how many.
    fn replace(&self, text: &str, flags: u32, with: &str, all: bool) -> u32;
}

/// The editor that the bar searches in.
#[derive(Clone)]
enum Searched {
    Own(Rc<dyn Finds>),
    Code(TextEditor),
    /// Knows no whole words and no expressions.
    Rich(RichTextEditor),
}

impl Searched {
    fn id(&self) -> u32 {
        match self {
            Self::Own(_) => 0,
            Self::Code(editor) => editor.id(),
            Self::Rich(editor) => editor.id(),
        }
    }

    fn focus(&self) {
        match self {
            Self::Own(own) => own.focus(),
            Self::Code(editor) => editor.focus(),
            Self::Rich(editor) => editor.focus(),
        }
    }

    fn set_find(&self, text: &str, flags: u32) -> bool {
        match self {
            Self::Code(editor) => editor.set_find(text, flags),
            Self::Rich(_) => true,
            Self::Own(own) => {
                if text.is_empty() {
                    own.find(text, flags, FindStep::Stay);
                }
                true
            }
        }
    }

    fn selected_text(&self) -> String {
        match self {
            Self::Own(own) => own.selected_text(),
            Self::Code(editor) => editor.selected_text(),
            Self::Rich(editor) => editor.selected_text(),
        }
    }
}

struct Inner {
    panel: View,
    /// Holds everything to replace text with.
    second: View,
    query: TextField,
    replacement: TextField,
    count: Label,
    more: PlainButton,
    case: PlainButton,
    word: PlainButton,
    pattern: PlainButton,
    editor: RefCell<Option<Searched>>,
    flags: Cell<u32>,
    /// The pattern can be searched for.
    valid: Cell<bool>,
    open: Cell<bool>,
    replacing: Cell<bool>,
    changed: RefCell<Option<Box<dyn FnMut()>>>,
}

impl Widget for FindBar {
    fn id(&self) -> u32 {
        self.panel.id()
    }
}

impl FindBar {
    /// Creates a closed bar.
    pub fn new() -> Self {
        let tc = theme::colors();
        let panel = View::new();
        panel.set_dock(DOCK_TOP);
        panel.set_size(600, ROW);
        panel.set_color(tc.toolbar_bg);
        panel.set_visible(false);

        let second = View::new();
        second.set_position(0, ROW as i32);
        second.set_size(600, ROW - 4);
        second.set_color(tc.toolbar_bg);
        panel.add(&second);

        let field = |row: &View, y: i32, hint: &str| {
            let field = TextField::new();
            field.set_position(38, y);
            field.set_size(FIELD, 28);
            field.set_placeholder(hint);
            row.add(&field);
            field
        };
        let query = field(&panel, 5, t("Find"));
        let replacement = field(&second, 1, t("Replace with"));
        let count = Label::new("");
        count.set_position(38 + FIELD as i32 + 240, 11);
        count.set_size(130, 18);
        count.set_font_size(12);
        count.set_text_color(tc.text_secondary);
        panel.add(&count);

        let inner = Rc::new(Inner {
            panel: panel.clone(),
            second,
            query,
            replacement,
            count,
            more: PlainButton::new(""),
            case: PlainButton::new(""),
            word: PlainButton::new(""),
            pattern: PlainButton::new(""),
            editor: RefCell::new(None),
            flags: Cell::new(0),
            valid: Cell::new(true),
            open: Cell::new(false),
            replacing: Cell::new(false),
            changed: RefCell::new(None),
        });

        let right = 38 + FIELD as i32 + 8;
        let place = |row: &View, button: &PlainButton, x: i32, y: i32, tip: &str, act: fn(&Inner)| {
            button.set_position(x, y);
            button.set_size(28, 28);
            button.set_tooltip(tip);
            let inner = inner.clone();
            button.on_click(move |_| act(&inner));
            row.add(button);
        };
        let button = |row: &View, icon: &str, x: i32, y: i32, tip: &str, act: fn(&Inner)| {
            let button = PlainButton::new("");
            button.set_system_icon(icon, IconType::Outline, tc.text, 17);
            place(row, &button, x, y, tip, act);
        };
        place(&panel, &inner.more, 6, 5, t("Replace"), |i| i.show_replacement(!i.replacing.get()));
        place(&panel, &inner.case, right, 5, t("Match case"), |i| i.toggle(FIND_CASE));
        place(&panel, &inner.word, right + 32, 5, t("Whole words"), |i| i.toggle(FIND_WORD));
        place(&panel, &inner.pattern, right + 64, 5, t("Regular expression"), |i| i.toggle(FIND_PATTERN));
        button(&panel, "arrow-up", right + 104, 5, t("Previous match (Shift+Enter)"), |i| i.step(FindStep::Previous));
        button(&panel, "arrow-down", right + 136, 5, t("Next match (Enter)"), |i| i.step(FindStep::Next));
        button(&panel, "x", right + 176, 5, t("Close"), Inner::close);
        button(&second, "replace", right, 1, t("Replace this match"), |i| i.replace(false));
        let all = crate::Button::new(t("Replace All"));
        all.set_position(right + 36, 1);
        all.set_size(132, 28);
        let i = inner.clone();
        all.on_click(move |_| i.replace(true));
        second.add(&all);

        let i = inner.clone();
        inner.query.on_text_changed(move |_| i.search(FindStep::Here));
        let i = inner.clone();
        inner.query.on_submit(move |_| {
            i.step(if get_key_info().shift() { FindStep::Previous } else { FindStep::Next });
            i.query.focus();
        });
        let i = inner.clone();
        inner.replacement.on_submit(move |_| {
            i.replace(false);
            i.replacement.focus();
        });
        inner.draw_state();
        Self { panel, inner }
    }

    /// Called after the bar has changed the text of the editor.
    pub fn on_replaced(&self, f: impl FnMut() + 'static) {
        *self.inner.changed.borrow_mut() = Some(Box::new(f));
    }

    /// Searches in this editor from now on. Without one the bar is hidden.
    pub fn attach(&self, editor: Option<&TextEditor>) {
        self.search_in(editor.cloned().map(Searched::Code));
    }

    /// The same for formatted text.
    pub fn attach_rich(&self, editor: &RichTextEditor) {
        self.search_in(Some(Searched::Rich(*editor)));
    }

    fn search_in(&self, editor: Option<Searched>) {
        let rich = matches!(editor, Some(Searched::Rich(_)));
        self.inner.word.set_visible(!rich);
        let own = matches!(editor, Some(Searched::Own(_)));
        self.inner.pattern.set_visible(!rich && !own);
        if rich || own {
            self.inner.flags.set(self.inner.flags.get() & (FIND_CASE | if own { FIND_WORD } else { 0 }));
        }
        let there = editor.is_some();
        let id = editor.as_ref().map(Searched::id);
        let old = self.inner.editor.replace(editor);
        let same = old.as_ref().map(Searched::id) == id;
        if let Some(old) = old.filter(|_| !same) {
            old.set_find("", 0);
        }
        self.panel.set_visible(self.inner.open.get() && there);
        if self.inner.open.get() && !same {
            self.inner.search(FindStep::Stay);
        }
    }

    /// Searches in what the program shows itself.
    pub fn attach_own(&self, own: Rc<dyn Finds>) {
        self.search_in(Some(Searched::Own(own)));
    }

    /// Opens the bar and takes over the selected text.
    pub fn open(&self, replacing: bool) {
        let i = &self.inner;
        let Some(editor) = i.editor.borrow().clone() else { return };
        let selected = editor.selected_text();
        if !selected.is_empty() && !selected.contains('\n') {
            i.query.set_text(&selected);
        }
        i.open.set(true);
        i.show_replacement(replacing);
        self.panel.set_visible(true);
        i.search(FindStep::Here);
        i.query.focus();
        i.query.select_all();
    }

    pub fn close(&self) {
        self.inner.close();
    }

    pub fn is_open(&self) -> bool {
        self.inner.open.get()
    }

    /// Counts again after the text of the editor has changed.
    pub fn refresh(&self) {
        if self.is_open() {
            self.inner.count(FindStep::Stay);
        }
    }

    /// Ctrl+F, Ctrl+H, F3, Shift+F3 and Escape. True if the key was meant for
    /// the bar.
    pub fn handle_key(&self, e: &KeyEvent) -> bool {
        if self.inner.editor.borrow().is_none() {
            return false;
        }
        let letter = (e.char_code as u8).to_ascii_uppercase();
        match e.keycode {
            _ if e.ctrl() && !e.shift() && letter == b'F' => self.open(false),
            _ if e.ctrl() && !e.shift() && letter == b'H' => self.open(true),
            KEY_F3 if !self.is_open() => self.open(false),
            KEY_F3 => self.inner.step(if e.shift() { FindStep::Previous } else { FindStep::Next }),
            KEY_ESCAPE if self.is_open() => self.close(),
            _ => return false,
        }
        true
    }
}

impl Inner {
    fn close(&self) {
        self.open.set(false);
        self.panel.set_visible(false);
        if let Some(editor) = &*self.editor.borrow() {
            editor.set_find("", 0);
            editor.focus();
        }
    }

    fn show_replacement(&self, on: bool) {
        self.replacing.set(on);
        self.second.set_visible(on);
        self.panel.set_size(600, if on { 2 * ROW - 4 } else { ROW });
        self.draw_state();
    }

    fn toggle(&self, flag: u32) {
        self.flags.set(self.flags.get() ^ flag);
        self.draw_state();
        self.search(FindStep::Here);
    }

    /// Options that are switched on are coloured.
    fn draw_state(&self) {
        let tc = theme::colors();
        let color = |on: bool| if on { tc.accent } else { tc.text_secondary };
        let has = |flag| self.flags.get() & flag != 0;
        self.case.set_system_icon("letter-case", IconType::Outline, color(has(FIND_CASE)), 18);
        self.word.set_system_icon("abc", IconType::Outline, color(has(FIND_WORD)), 18);
        self.pattern.set_system_icon("regex", IconType::Outline, color(has(FIND_PATTERN)), 18);
        let arrow = if self.replacing.get() { "chevron-down" } else { "chevron-right" };
        self.more.set_system_icon(arrow, IconType::Outline, tc.text_secondary, 16);
    }

    fn search(&self, step: FindStep) {
        if let Some(editor) = &*self.editor.borrow() {
            self.valid.set(editor.set_find(&text(&self.query), self.flags.get()));
        }
        self.count(step);
    }

    fn step(&self, step: FindStep) {
        self.count(step);
    }

    fn count(&self, step: FindStep) {
        let Some(editor) = self.editor.borrow().clone() else { return };
        let (number, count) = match &editor {
            Searched::Own(own) => own.find(&text(&self.query), self.flags.get(), step),
            Searched::Code(editor) => editor.find(step),
            Searched::Rich(editor) => {
                let (text, case) = (text(&self.query), self.flags.get() & FIND_CASE != 0);
                match step {
                    FindStep::Here => editor.find_here(&text, case),
                    FindStep::Next => editor.find(&text, case, false),
                    FindStep::Previous => editor.find(&text, case, true),
                    FindStep::Stay => false,
                };
                (0, editor.count_matches(&text, case))
            }
        };
        let label = match (number, count) {
            _ if text(&self.query).is_empty() => String::new(),
            _ if !self.valid.get() => String::from(t("Invalid expression")),
            (_, 0) => String::from(t("No matches")),
            (0, _) => tf("{} matches", &[&count]),
            _ => tf("{} of {}", &[&number, &count]),
        };
        self.count.set_text(&label);
    }

    fn replace(&self, all: bool) {
        let Some(editor) = self.editor.borrow().clone() else { return };
        let with = text(&self.replacement);
        let count = match &editor {
            Searched::Own(own) => own.replace(&text(&self.query), self.flags.get(), &with, all),
            Searched::Code(editor) => editor.replace_found(&with, all),
            Searched::Rich(editor) => {
                let (query, case) = (text(&self.query), self.flags.get() & FIND_CASE != 0);
                if all { editor.replace_all(&query, &with, case) } else { editor.replace_current(&query, &with, case) }
            }
        };
        self.count(FindStep::Stay);
        if count > 0 {
            if let Some(changed) = &mut *self.changed.borrow_mut() {
                changed();
            }
        }
        if all {
            self.count.set_text(&tf("{} replaced", &[&count]));
        }
    }
}

fn text(field: &TextField) -> String {
    let mut buffer = [0u8; 1024];
    let len = field.get_text(&mut buffer) as usize;
    String::from_utf8_lossy(&buffer[..len.min(buffer.len())]).into_owned()
}
