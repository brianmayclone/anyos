//! The keys of all commands, and a way to change them. Changes apply at once.
use alloc::{string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

use super::command_palette::{PaletteCommand, EXTENSIONS};
use crate::app;
use crate::logic::shortcuts::{self, Command, Found, Keys};

const WIDTH: u32 = 700;
const HEIGHT: u32 = 520;
const FOOT: u32 = 52;

struct Window {
    id: u32,
    search: ui::SearchField,
    grid: ui::DataGrid,
    status: ui::Label,
    /// Holds the focus while keys are awaited, for it takes none itself.
    catcher: ui::Canvas,
    change: ui::Button,
    remove: ui::Button,
    usual: ui::Button,
    /// Places in the list of commands, as they are shown.
    rows: Vec<usize>,
    waits: bool,
}

static mut WINDOW: Option<Window> = None;

fn this() -> Option<&'static mut Window> {
    unsafe { (*core::ptr::addr_of_mut!(WINDOW)).as_mut() }
}

/// Commands of extensions have no lasting names.
fn all() -> &'static [PaletteCommand] {
    let list = app().command_palette.commands();
    let own = list.iter().position(|c| c.id >= EXTENSIONS).unwrap_or(list.len());
    &list[..own]
}

fn names() -> Vec<Command<'static>> {
    all().iter().map(|c| (c.english.as_str(), c.usual)).collect()
}

/// Runs the command that the user gave these keys to. True if there is nothing
/// else to do for them.
pub fn pressed(e: &ui::KeyEvent, run: fn(u32)) -> bool {
    if app().config.shortcuts.is_empty() {
        return false;
    }
    let Some(keys) = Keys::pressed(e.keycode, e.char_code, e.modifiers) else { return false };
    match shortcuts::find(&app().config.shortcuts, &names(), &keys) {
        Found::Command(at) => run(all()[at].id),
        Found::Nothing => {}
        Found::Usual => return false,
    }
    true
}

/// Shows the keys everywhere and tells the editors.
pub fn apply(window: u32) -> ui::MenuBar {
    let s = app();
    s.config.app_keys = shortcuts::app_keys(&s.config.shortcuts, &names());
    s.command_palette.show_keys(&s.config.shortcuts);
    let menu = super::menu::set(window);
    for view in [&s.editor_view, &s.side_editor_view] {
        view.name_ways(|id| String::from(app().command_palette.keys_of(id)));
    }
    crate::logic::commands::apply_editor_config();
    menu
}

pub fn show() {
    if this().is_none() {
        open();
    }
    let Some(w) = this() else { return };
    ui::Control::from_id(w.id).focus();
    w.search.focus();
}

fn open() {
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Keyboard Shortcuts"), -1, -1, WIDTH, HEIGHT);
    let id = win.id();

    let head = ui::View::new();
    head.set_dock(ui::DOCK_TOP);
    head.set_size(WIDTH, 52);
    head.set_color(tc.window_bg);
    win.add(&head);
    let search = ui::SearchField::new();
    search.set_dock(ui::DOCK_FILL);
    search.set_margin(14, 10, 14, 10);
    search.set_placeholder(t("Search for a command or its keys"));
    head.add(&search);

    let foot = ui::View::new();
    foot.set_dock(ui::DOCK_BOTTOM);
    foot.set_size(WIDTH, FOOT);
    foot.set_color(tc.window_bg);
    win.add(&foot);
    let button = |text: &str, width: u32, right: i32| {
        let button = ui::Button::new(text);
        button.set_dock(ui::DOCK_RIGHT);
        button.set_size(width, 32);
        button.set_margin(0, 10, right, 10);
        foot.add(&button);
        button
    };
    let change = button(t("Change..."), 110, 14);
    change.set_color(tc.accent);
    let usual = button(t("Default"), 100, 8);
    let remove = button(t("Remove"), 100, 8);
    let catcher = ui::Canvas::new(1, 1);
    catcher.set_position(0, 0);
    foot.add(&catcher);
    let status = ui::Label::new("");
    status.set_position(14, 17);
    status.set_size(WIDTH - 370, 18);
    status.set_text_color(tc.text_secondary);
    foot.add(&status);

    let grid = ui::DataGrid::new(WIDTH, HEIGHT - 52 - FOOT);
    grid.set_dock(ui::DOCK_FILL);
    grid.set_columns(&[
        ui::ColumnDef::new(t("Command")).width(330),
        ui::ColumnDef::new(t("Group")).width(140),
        ui::ColumnDef::new(t("Keys")).width(210),
    ]);
    grid.set_row_height(28);
    grid.set_empty_text(t("No matching commands"));
    win.add(&grid);

    search.on_text_changed(|_| {
        if let Some(w) = this() {
            w.fill(None);
        }
    });
    grid.on_selection_changed(|_| {
        if let Some(w) = this() {
            w.stop_waiting();
        }
    });
    grid.on_submit(|_| {
        if let Some(w) = this() {
            w.wait();
        }
    });
    change.on_click(|_| {
        if let Some(w) = this() {
            w.wait();
        }
    });
    remove.on_click(|_| {
        if let Some(w) = this() {
            w.give("");
        }
    });
    usual.on_click(|_| {
        if let Some(w) = this() {
            w.ask_usual();
        }
    });
    win.on_key_down(|e| {
        let Some(w) = this() else { return };
        if w.waits {
            w.take(e);
        } else if e.keycode == ui::KEY_ESCAPE {
            close();
        }
    });
    win.on_close(|_| close());
    unsafe {
        WINDOW = Some(Window { id, search, grid, status, catcher, change, remove, usual, rows: Vec::new(), waits: false });
    }
    if let Some(w) = this() {
        w.fill(Some(0));
    }
}

fn close() {
    if let Some(w) = unsafe { (*core::ptr::addr_of_mut!(WINDOW)).take() } {
        ui::Window::from_id(w.id).destroy();
    }
}

impl Window {
    fn chosen(&self) -> Option<&'static PaletteCommand> {
        all().get(*self.rows.get(self.grid.selected_row() as usize)?)
    }

    /// Fills the list. Without a row the chosen command stays chosen.
    fn fill(&mut self, row: Option<usize>) {
        let before = self.chosen().map(|c| c.id);
        let mut buf = [0u8; 256];
        let length = (ui::Control::from_id(self.search.id()).get_text(&mut buf) as usize).min(buf.len());
        let wanted = core::str::from_utf8(&buf[..length]).unwrap_or("").to_lowercase();
        let fits = |c: &PaletteCommand| {
            let all = alloc::format!("{} {} {} {}", c.category, c.label, c.shortcut, c.english).to_lowercase();
            wanted.split_whitespace().all(|word| all.contains(word))
        };
        self.rows = (0..all().len()).filter(|i| fits(&all()[*i])).collect();
        let shown: Vec<&PaletteCommand> = self.rows.iter().map(|i| &all()[*i]).collect();
        let data: Vec<Vec<&str>> = shown.iter().map(|c| Vec::from([c.label.as_str(), c.category.as_str(), c.shortcut.as_str()])).collect();
        self.grid.set_data(&data);
        let row = row.or_else(|| shown.iter().position(|c| Some(c.id) == before)).unwrap_or(0);
        if !shown.is_empty() {
            self.grid.set_selected_row(row as u32);
        }
        self.stop_waiting();
    }

    fn stop_waiting(&mut self) {
        self.waits = false;
        self.status.set_text("");
        let command = self.chosen();
        let own = command.is_some_and(|c| app().config.shortcuts.iter().any(|o| o.command == c.english));
        self.change.set_enabled(command.is_some());
        self.remove.set_enabled(command.is_some_and(|c| !c.shortcut.is_empty()));
        self.usual.set_enabled(own);
    }

    fn wait(&mut self) {
        if self.chosen().is_some() {
            self.waits = true;
            self.status.set_text(t("Press the new keys. Esc cancels."));
            self.catcher.focus();
        }
    }

    fn take(&mut self, e: &ui::KeyEvent) {
        if e.keycode == ui::KEY_ESCAPE {
            self.stop_waiting();
            self.grid.focus();
            return;
        }
        // Tab leads to the next control otherwise.
        self.catcher.focus();
        let Some(keys) = Keys::pressed(e.keycode, e.char_code, e.modifiers) else { return };
        match keys.refused() {
            Some(reason) => self.status.set_text(t(reason)),
            None => self.ask(keys.text()),
        }
    }

    fn ask_usual(&mut self) {
        if let Some(command) = self.chosen() {
            self.ask(String::from(command.usual));
        }
    }

    /// Asks first if another command has these keys.
    fn ask(&mut self, text: String) {
        let Some(command) = self.chosen() else { return };
        let taken = Keys::read(&text).and_then(|keys| shortcuts::owner(&app().config.shortcuts, &names(), &command.english, &keys));
        let Some(other) = taken.map(|at| &all()[at]) else { return self.give(&text) };
        self.stop_waiting();
        let question = tf("Use {} for “{}”?", &[&super::keys(&text), &command.label]);
        let detail = tf("“{}” uses them now.", &[&other.label]);
        let id = command.id;
        ui::MessageBox::ask(&question, &detail, t("Use Keys"), t("Cancel"), move |yes| {
            if let Some(w) = this().filter(|w| yes && w.chosen().is_some_and(|c| c.id == id)) {
                w.give(&text);
            }
        });
    }

    fn give(&mut self, keys: &str) {
        let Some(command) = self.chosen() else { return };
        let config = &mut app().config;
        shortcuts::set(&mut config.shortcuts, &names(), &command.english, keys);
        config.save();
        apply(app().window);
        self.fill(None);
        self.grid.focus();
    }
}
