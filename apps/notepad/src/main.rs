//! Notepad — Simple text editor for anyOS using libanyui.
//!
//! Layout: Toolbar (DOCK_TOP) | TextEditor (DOCK_FILL) | StatusBar (DOCK_BOTTOM)

#![no_std]
#![no_main]

use alloc::format;
use alloc::string::String;
use anyos_std::i18n;
use anyui::{IconType, Widget};
use libanyui_client as anyui;

anyos_std::entry!(main);

// ════════════════════════════════════════════════════════════════
//  Global application state
// ════════════════════════════════════════════════════════════════

struct AppState {
    editor: anyui::TextEditor,
    status_cursor: anyui::Label,
    find_bar: anyui::FindBar,
    line_numbers: bool,
    menu: Option<anyui::MenuBar>,
    file_path: String,
    modified: bool,
    win: anyui::Window,
}

static mut APP: Option<AppState> = None;

fn app() -> &'static mut AppState {
    unsafe { APP.as_mut().expect("app not initialized") }
}

// ════════════════════════════════════════════════════════════════
//  Entry point
// ════════════════════════════════════════════════════════════════

fn main() {
    if !anyui::init() {
        anyos_std::println!("notepad: failed to load libanyui.so");
        return;
    }
    i18n::init();

    // ── Parse command-line args ──
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw_args = anyos_std::process::args(&mut args_buf);
    let arg_path = raw_args.trim();

    // Determine initial file path and content
    let (initial_path, initial_content) = if !arg_path.is_empty() {
        let content = anyos_std::fs::read_to_vec(arg_path).ok();
        (String::from(arg_path), content)
    } else {
        (String::new(), None)
    };

    let title = make_title(&initial_path, false);

    let win = anyui::Window::new(&title, -1, -1, 760, 540);
    let tc = anyui::theme::colors();

    // ── Toolbar, with the measures of the Finder ──
    let toolbar = anyui::Toolbar::new();
    toolbar.set_dock(anyui::DOCK_TOP);
    toolbar.set_size(760, 46);
    toolbar.set_color(tc.toolbar_bg);
    toolbar.set_padding(9, 8, 9, 8);
    win.add(&toolbar);
    let tool = |glyph: &str, tip: &str, action: fn()| {
        let button = toolbar.add_icon_button("");
        button.set_size(32, 30);
        button.set_system_icon(glyph, IconType::Outline, tc.text, 19);
        button.set_tooltip(i18n::t(tip));
        button.on_click(move |_| action());
    };
    tool("file-plus", "New (Ctrl+N)", new_file);
    tool("folder-open", "Open (Ctrl+O)", open_file);
    tool("device-floppy", "Save (Ctrl+S)", save_current);
    tool("printer", "Print (Ctrl+P)", print);
    toolbar.add_separator();
    tool("scissors", "Cut (Ctrl+X)", cut);
    tool("copy", "Copy (Ctrl+C)", copy);
    tool("clipboard", "Paste (Ctrl+V)", paste);
    toolbar.add_separator();
    tool("search", "Find (Ctrl+F)", || app().find_bar.open(false));

    // ── Status bar ──
    let status_bar = anyui::View::new();
    status_bar.set_dock(anyui::DOCK_BOTTOM);
    status_bar.set_size(760, 28);
    status_bar.set_color(tc.card_bg);
    win.add(&status_bar);
    let status = |dock, width, align| {
        let label = anyui::Label::new("");
        label.set_dock(dock);
        label.set_size(width, 28);
        label.set_padding(0, 6, 0, 0);
        label.set_margin(16, 0, 16, 0);
        label.set_font_size(12);
        label.set_text_color(tc.text_secondary);
        label.set_text_align(align);
        status_bar.add(&label);
        label
    };
    status(anyui::DOCK_RIGHT, 60, anyui::TEXT_ALIGN_RIGHT).set_text("UTF-8");
    let status_cursor = status(anyui::DOCK_FILL, 300, anyui::TEXT_ALIGN_LEFT);

    // ── Text ──
    let find_bar = anyui::FindBar::new();
    win.add(&find_bar);
    // The space around the text belongs to the page.
    let page = anyui::View::new();
    page.set_dock(anyui::DOCK_FILL);
    page.set_color(tc.editor_bg);
    win.add(&page);
    let editor = anyui::TextEditor::new(700, 400);
    editor.set_dock(anyui::DOCK_FILL);
    editor.set_margin(16, 12, 4, 0);
    // The editor places its caret by columns, which needs a fixed-width font.
    editor.set_editor_font(4, 14);
    editor.set_line_height(22);
    editor.set_tab_width(4);
    editor.set_show_line_numbers(false);
    // A page of text has no marked line: a colour without opacity, as 0 is
    // the usual one.
    editor.set_palette([0, 0, 0, 1, 0]);
    if let Some(ref data) = initial_content {
        editor.set_text_bytes(data);
    }
    page.add(&editor);
    find_bar.attach(Some(&editor));

    // ── Initialize global state ──
    unsafe {
        APP = Some(AppState {
            editor,
            status_cursor,
            find_bar,
            line_numbers: false,
            menu: None,
            file_path: initial_path,
            modified: false,
            win,
        });
    }

    // ════════════════════════════════════════════════════════════════
    //  Event wiring
    // ════════════════════════════════════════════════════════════════

    // ── Keyboard shortcuts ──
    // Note: Ctrl+C/V/X/A are handled internally by the TextEditor widget.
    // The window on_key_down only receives keys NOT consumed by the focused control.
    app().find_bar.on_replaced(edited);
    app().win.on_key_down(|ke| {
        if app().find_bar.handle_key(&ke) {
            return;
        }
        if ke.ctrl() {
            match ke.char_code {
                0x73 => save_current(), // Ctrl+S
                0x6F => open_file(),    // Ctrl+O
                0x6E => new_file(),     // Ctrl+N
                0x70 => print(),        // Ctrl+P
                _ => {}
            }
        }
    });

    // ── Menu bar ──
    let mut mb = anyui::MenuBarBuilder::new()
        .menu(i18n::t("File"))
        .item_with_keys(1, i18n::t("New"), &keys("Ctrl+N"), 0)
        .item_with_keys(2, i18n::t("Open..."), &keys("Ctrl+O"), 0)
        .separator()
        .item_with_keys(3, i18n::t("Save"), &keys("Ctrl+S"), 0)
        .item(4, i18n::t("Save As..."), 0)
        .separator()
        .item_with_keys(6, i18n::t("Print…"), &keys("Ctrl+P"), 0)
        .separator()
        .item(5, i18n::t("Quit"), 0)
        .end_menu()
        .menu(i18n::t("Edit"))
        .item_with_keys(10, i18n::t("Cut"), &keys("Ctrl+X"), 0)
        .item_with_keys(11, i18n::t("Copy"), &keys("Ctrl+C"), 0)
        .item_with_keys(12, i18n::t("Paste"), &keys("Ctrl+V"), 0)
        .separator()
        .item_with_keys(13, i18n::t("Select All"), &keys("Ctrl+A"), 0)
        .separator()
        .item_with_keys(14, i18n::t("Find"), &keys("Ctrl+F"), 0)
        .item_with_keys(15, i18n::t("Replace"), &keys("Ctrl+H"), 0)
        .end_menu()
        .menu(i18n::t("View"))
        .item(20, i18n::t("Line Numbers"), 0)
        .end_menu();
    let menu_data = mb.build();
    let menu = anyui::MenuBar::set(win.id(), menu_data);
    menu.on_item(|e| {
        match e.item_id {
            1 => new_file(),
            2 => open_file(),
            3 => save_current(),
            4 => save_as(),
            6 => print(),
            5 => unless_unsaved(|| anyui::quit()),
            10 => cut(),
            11 => copy(),
            12 => paste(),
            13 => app().editor.select_all(),
            14 => app().find_bar.open(false),
            15 => app().find_bar.open(true),
            20 => {
                let s = app();
                s.line_numbers = !s.line_numbers;
                s.editor.set_show_line_numbers(s.line_numbers);
                if let Some(menu) = &s.menu {
                    menu.update_item(20, if s.line_numbers { anyui::MENU_FLAG_CHECKED } else { 0 });
                }
            }
            _ => {}
        }
    });

    app().menu = Some(menu);

    win.on_close_request(|_| unless_unsaved(|| anyui::quit()));

    // ── Text change tracking ──
    app().editor.on_text_changed(|_| {
        edited();
        app().find_bar.refresh();
    });

    // ── Cursor position timer (500ms) ──
    anyui::set_timer(500, || {
        let s = app();
        let (row, col) = s.editor.cursor();
        let text = format!(
            "{} {}, {} {}",
            i18n::t("Ln"),
            row + 1,
            i18n::t("Col"),
            col + 1
        );
        s.status_cursor.set_text(&text);
    });

    // ════════════════════════════════════════════════════════════════
    //  Run event loop
    // ════════════════════════════════════════════════════════════════

    editor.focus();
    anyui::run();
}

// ════════════════════════════════════════════════════════════════
//  Helper functions
// ════════════════════════════════════════════════════════════════

fn edited() {
    let s = app();
    if !s.modified {
        s.modified = true;
        update_title(s);
    }
}

fn copy() {
    app().editor.copy();
}

fn cut() {
    if app().editor.cut() {
        edited();
    }
}

fn paste() {
    if app().editor.paste() > 0 {
        edited();
    }
}

/// The names of the keys in the language of the user.
fn keys(combination: &str) -> String {
    combination.split('+').map(i18n::t).collect::<alloc::vec::Vec<_>>().join("+")
}

/// Goes on at once, or after the user agrees to lose the changes.
fn unless_unsaved(then: impl FnOnce() + 'static) {
    if !app().modified {
        return then();
    }
    anyui::MessageBox::confirm(
        i18n::t("Discard unsaved changes?"),
        i18n::t("This cannot be undone."),
        i18n::t("Discard"),
        then,
    );
}

fn show(path: String, data: &[u8]) {
    let s = app();
    s.editor.set_text_bytes(data);
    s.file_path = path;
    s.modified = false;
    update_title(s);
}

fn new_file() {
    unless_unsaved(|| show(String::new(), b""));
}

fn open_file() {
    unless_unsaved(|| {
        let Some(path) = anyui::FileDialog::open_file() else { return };
        match anyos_std::fs::read_to_vec(&path) {
            Ok(data) => show(path, &data),
            Err(_) => complain("Could not read the selected file"),
        }
    });
}

fn complain(text: &str) {
    anyui::MessageBox::show(anyui::MessageBoxType::Alert, i18n::t(text), None);
}

fn save_current() {
    let path = app().file_path.clone();
    if path.is_empty() {
        save_as();
    } else {
        save_to(path);
    }
}

fn save_as() {
    let default = if app().file_path.is_empty() {
        anyos_std::i18n::t("untitled.txt")
    } else {
        basename(&app().file_path)
    };
    if let Some(path) = anyui::FileDialog::save_file(default) {
        save_to(path);
    }
}

fn save_to(path: String) {
    let s = app();
    let saved = s.editor.text_bytes().is_some_and(|data| anyos_std::fs::write_bytes(&path, &data).is_ok());
    if !saved {
        return complain("Could not save the file");
    }
    s.file_path = path;
    s.modified = false;
    update_title(s);
}

/// Prints the text as it is in the window, saved or not.
fn print() {
    let s = app();
    let title = display_filename(&s.file_path);
    let name = title.clone();
    libprint::print(Some(&s.win), &title, move |options| {
        let data = app().editor.text_bytes()?;
        libprint::text(&name, &String::from_utf8_lossy(&data), 4, options)
    });
}

fn update_title(s: &AppState) {
    let title = make_title(&s.file_path, s.modified);
    s.win.set_title(&title);
}

/// The menu names the program, the title only the document.
fn make_title(path: &str, modified: bool) -> String {
    let name = display_filename(path);
    if modified {
        i18n::tf("{} — Edited", &[&name])
    } else {
        name
    }
}

fn display_filename(path: &str) -> String {
    if path.is_empty() {
        String::from(i18n::t("Untitled"))
    } else {
        String::from(basename(path))
    }
}

fn basename(path: &str) -> &str {
    anyos_std::path::basename(path)
}
