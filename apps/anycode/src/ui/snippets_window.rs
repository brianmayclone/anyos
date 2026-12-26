//! The user's own code snippets. Changes apply at once.
use alloc::{string::String, vec::Vec};
use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

use crate::logic::{language, snippets::Snippet};

const WIDTH: u32 = 780;
const HEIGHT: u32 = 520;
const SIDE: u32 = 230;
const FORM: u32 = WIDTH - SIDE;
const FIELD: u32 = FORM - 40;

struct Window {
    id: u32,
    list: ui::TreeView,
    form: ui::View,
    empty: ui::Label,
    remove: ui::PlainButton,
    word: ui::TextField,
    about: ui::TextField,
    language: ui::DropDown,
    body: ui::TextEditor,
    shown: Option<usize>,
    /// The fields are being filled, nobody types.
    filling: bool,
}

static mut WINDOW: Option<Window> = None;

fn this() -> Option<&'static mut Window> {
    unsafe { (*core::ptr::addr_of_mut!(WINDOW)).as_mut() }
}

fn languages() -> Vec<&'static str> {
    language::all_languages().iter().map(|l| l.id.display_name()).collect()
}

fn text(field: &impl Widget) -> String {
    let field = ui::Control::from_id(field.id());
    let mut buf = alloc::vec![0u8; 64 * 1024];
    let length = (field.get_text(&mut buf) as usize).min(buf.len());
    buf.truncate(length);
    String::from_utf8(buf).unwrap_or_default()
}

/// Opens the window. `new` is added to the list first.
pub fn show(new: Option<Snippet>) {
    if this().is_none() {
        open();
    }
    let Some(w) = this() else { return };
    ui::Control::from_id(w.id).focus();
    match new {
        Some(new) => w.add(new),
        None => w.fill(w.shown.or(Some(0))),
    }
}

fn open() {
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Code Snippets"), -1, -1, WIDTH, HEIGHT);
    let id = win.id();

    let side = ui::View::new();
    side.set_dock(ui::DOCK_LEFT);
    side.set_size(SIDE, HEIGHT);
    side.set_color(tc.sidebar_bg);
    win.add(&side);
    let head = ui::View::new();
    head.set_dock(ui::DOCK_TOP);
    head.set_size(SIDE, 40);
    head.set_color(tc.sidebar_bg);
    side.add(&head);
    let button = |icon: &str, hint: &str, right: i32| {
        let button = ui::PlainButton::new("");
        button.set_dock(ui::DOCK_RIGHT);
        button.set_size(28, 28);
        button.set_margin(0, 6, right, 6);
        button.set_system_icon(icon, ui::IconType::Outline, tc.text, 16);
        button.set_tooltip(t(hint));
        head.add(&button);
        button
    };
    let add = button("plus", "New Snippet", 6);
    let remove = button("trash", "Delete Snippet", 2);
    let title = super::title(t("Snippets"));
    title.set_dock(ui::DOCK_FILL);
    head.add(&title);
    let list = ui::TreeView::new(SIDE, 300);
    list.set_dock(ui::DOCK_FILL);
    list.set_color(tc.sidebar_bg);
    list.set_indent_width(0);
    list.set_row_height(28);
    side.add(&list);

    let main = ui::View::new();
    main.set_dock(ui::DOCK_FILL);
    main.set_color(tc.editor_bg);
    win.add(&main);
    let empty = ui::Label::new(t("A snippet is a block of code behind a short word.\nType the word and press Tab to insert it."));
    empty.set_position(20, 200);
    empty.set_size(FIELD, 60);
    empty.set_text_align(ui::TEXT_ALIGN_CENTER);
    empty.set_text_color(tc.text_secondary);
    main.add(&empty);
    let form = ui::View::new();
    form.set_size(FORM, HEIGHT);
    form.set_color(tc.editor_bg);
    main.add(&form);
    let label = |text: &str, x: i32, y: i32, width: u32| {
        let label = ui::Label::new(text);
        label.set_position(x, y);
        label.set_size(width, 18);
        form.add(&label);
        label
    };
    let half = (FIELD - 16) / 2;
    let right = 20 + half as i32 + 16;
    let field = |x: i32, y: i32, width: u32| {
        let field = ui::TextField::new();
        field.set_position(x, y);
        field.set_size(width, 32);
        form.add(&field);
        field
    };
    label(t("Word to type"), 20, 18, half).set_text_color(tc.text);
    let word = field(20, 40, half);
    label(t("Language"), right, 18, half).set_text_color(tc.text);
    let mut names = languages();
    names.insert(0, t("All languages"));
    let language = ui::DropDown::new(&names.join("|"));
    language.set_position(right, 40);
    language.set_size(half, 32);
    form.add(&language);
    label(t("Description"), 20, 84, FIELD).set_text_color(tc.text);
    let about = field(20, 106, FIELD);
    label(t("Code"), 20, 150, FIELD).set_text_color(tc.text);
    let body = ui::TextEditor::new(FIELD, HEIGHT - 172 - 84);
    body.set_position(20, 172);
    form.add(&body);
    for (i, hint) in ["Tab goes from ${1:name} to ${2:type} and on to $0.", "The same number at several places: all of them change together."].iter().enumerate() {
        let hint = label(t(hint), 20, HEIGHT as i32 - 72 + i as i32 * 20, FIELD);
        hint.set_font_size(12);
        hint.set_text_color(tc.text_secondary);
    }

    add.on_click(|_| {
        if let Some(w) = this() {
            w.add(Snippet::default());
        }
    });
    remove.on_click(|_| {
        if let Some(w) = this() {
            w.remove();
        }
    });
    list.on_selection_changed(|_| {
        let Some(w) = this().filter(|w| !w.filling) else { return };
        let chosen = w.list.selected() as usize;
        if Some(chosen) != w.shown {
            w.fill(Some(chosen));
        }
    });
    let changed = || {
        if let Some(w) = this() {
            w.keep();
        }
    };
    word.on_text_changed(move |_| changed());
    about.on_text_changed(move |_| changed());
    body.on_text_changed(move |_| changed());
    language.on_selection_changed(move |_| changed());
    win.on_key_down(|e| {
        if e.keycode == ui::KEY_ESCAPE {
            close();
        }
    });
    win.on_close(|_| close());
    unsafe {
        WINDOW = Some(Window { id, list, form, empty, remove, word, about, language, body, shown: None, filling: false });
    }
}

fn close() {
    let Some(w) = (unsafe { (*core::ptr::addr_of_mut!(WINDOW)).take() }) else { return };
    let config = &mut crate::app().config;
    config.snippets.retain(|s| !s.word.is_empty() || !s.body.is_empty());
    config.save();
    ui::Window::from_id(w.id).destroy();
}

impl Window {
    fn add(&mut self, new: Snippet) {
        let all = &mut crate::app().config.snippets;
        all.push(new);
        let last = all.len() - 1;
        self.fill(Some(last));
        self.word.focus();
    }

    fn remove(&mut self) {
        let config = &mut crate::app().config;
        let Some(at) = self.shown.filter(|at| *at < config.snippets.len()) else { return };
        config.snippets.remove(at);
        config.save();
        self.fill(Some(at.min(config.snippets.len().saturating_sub(1))));
    }

    fn name(snippet: &Snippet) -> &str {
        if snippet.word.is_empty() { t("New Snippet") } else { &snippet.word }
    }

    /// Fills the list, and the form with the chosen one.
    fn fill(&mut self, chosen: Option<usize>) {
        self.filling = true;
        let all = &crate::app().config.snippets;
        self.list.clear();
        for s in all {
            self.list.add_root(Self::name(s));
        }
        self.shown = chosen.filter(|at| *at < all.len());
        self.form.set_visible(self.shown.is_some());
        self.empty.set_visible(self.shown.is_none());
        self.remove.set_enabled(self.shown.is_some());
        if let Some(at) = self.shown {
            let s = &all[at];
            self.list.set_selected(at as u32);
            self.word.set_text(&s.word);
            self.about.set_text(&s.about);
            self.body.set_text(&s.body);
            let number = languages().iter().position(|l| *l == s.language).map_or(0, |i| i + 1);
            self.language.set_selected_index(number as u32);
        }
        self.filling = false;
    }

    /// Takes over what the form says.
    fn keep(&mut self) {
        let all = &mut crate::app().config.snippets;
        let Some((at, s)) = self.shown.filter(|_| !self.filling).and_then(|at| Some((at, all.get_mut(at)?))) else { return };
        s.word = text(&self.word).split_whitespace().collect();
        s.about = text(&self.about);
        s.body = self.body.text_bytes().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
        let number = self.language.selected_index() as usize;
        s.language = number.checked_sub(1).and_then(|i| languages().get(i).copied()).map_or_else(String::new, String::from);
        self.list.set_node_text(at as u32, Self::name(s));
    }
}
