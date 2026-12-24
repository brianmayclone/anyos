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
    status_file: anyui::Label,
    status_cursor: anyui::Label,
    status_encoding: anyui::Label,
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

    // ── Create window ──
    let win = anyui::Window::new(&title, -1, -1, 700, 500);

    // ── Toolbar (DOCK_TOP) ──
    let tc = anyui::theme::colors();
    let toolbar = anyui::Toolbar::new();
    toolbar.set_dock(anyui::DOCK_TOP);
    toolbar.set_size(700, 42);
    toolbar.set_color(tc.sidebar_bg);
    toolbar.set_padding(4, 4, 4, 4);

    let btn_new = toolbar.add_icon_button("");
    btn_new.set_size(34, 34);
    btn_new.set_system_icon("file-plus", IconType::Outline, tc.text, 24);
    btn_new.set_tooltip(i18n::t("New"));

    let btn_open = toolbar.add_icon_button("");
    btn_open.set_size(34, 34);
    btn_open.set_system_icon("folder-open", IconType::Outline, tc.text, 24);
    btn_open.set_tooltip(i18n::t("Open"));

    let btn_save = toolbar.add_icon_button("");
    btn_save.set_size(34, 34);
    btn_save.set_system_icon("device-floppy", IconType::Outline, tc.text, 24);
    btn_save.set_tooltip(i18n::t("Save"));

    let btn_save_as = toolbar.add_icon_button("");
    btn_save_as.set_size(34, 34);
    btn_save_as.set_system_icon("file-export", IconType::Outline, tc.text, 24);
    btn_save_as.set_tooltip(i18n::t("Save As"));

    let btn_print = toolbar.add_icon_button("");
    btn_print.set_size(34, 34);
    btn_print.set_system_icon("printer", IconType::Outline, tc.text, 24);
    btn_print.set_tooltip(i18n::t("Print (Ctrl+P)"));

    // Separator
    toolbar.add_separator();

    let btn_cut = toolbar.add_icon_button("");
    btn_cut.set_size(34, 34);
    btn_cut.set_system_icon("cut", IconType::Outline, tc.text, 24);
    btn_cut.set_tooltip(i18n::t("Cut (Ctrl+X)"));

    let btn_copy = toolbar.add_icon_button("");
    btn_copy.set_size(34, 34);
    btn_copy.set_system_icon("copy", IconType::Outline, tc.text, 24);
    btn_copy.set_tooltip(i18n::t("Copy (Ctrl+C)"));

    let btn_paste = toolbar.add_icon_button("");
    btn_paste.set_size(34, 34);
    btn_paste.set_system_icon("clipboard", IconType::Outline, tc.text, 24);
    btn_paste.set_tooltip(i18n::t("Paste (Ctrl+V)"));

    win.add(&toolbar);

    // ── Status bar (DOCK_BOTTOM) ──
    let status_panel = anyui::View::new();
    status_panel.set_color(anyui::theme::colors().sidebar_bg);
    status_panel.set_size(700, 22);
    status_panel.set_dock(anyui::DOCK_BOTTOM);

    let status_file = anyui::Label::new(&display_filename(&initial_path));
    status_file.set_dock(anyui::DOCK_FILL);
    status_file.set_padding(12, 3, 8, 0);
    status_file.set_font_size(11);
    status_file.set_text_color(anyui::theme::colors().text_secondary);

    let status_cursor = anyui::Label::new(&format!("{} 1, {} 1", i18n::t("Ln"), i18n::t("Col")));
    status_cursor.set_dock(anyui::DOCK_RIGHT);
    status_cursor.set_size(150, 22);
    status_cursor.set_padding(0, 3, 0, 0);
    status_cursor.set_font_size(11);
    status_cursor.set_text_color(anyui::theme::colors().text_secondary);

    let status_encoding = anyui::Label::new("UTF-8");
    status_encoding.set_dock(anyui::DOCK_RIGHT);
    status_encoding.set_size(60, 22);
    status_encoding.set_padding(0, 3, 0, 0);
    status_encoding.set_font_size(11);
    status_encoding.set_text_color(anyui::theme::colors().text_secondary);
    status_panel.add(&status_encoding);
    status_panel.add(&status_cursor);
    status_panel.add(&status_file);

    win.add(&status_panel);

    // ── TextEditor (DOCK_FILL) ──
    let editor = anyui::TextEditor::new(700, 400);
    editor.set_dock(anyui::DOCK_FILL);
    // The editor places its caret by columns, which needs a fixed-width font.
    editor.set_editor_font(4, 13);
    editor.set_tab_width(4);
    editor.set_show_line_numbers(true);

    if let Some(ref data) = initial_content {
        editor.set_text_bytes(data);
    }

    win.add(&editor);

    // ── Initialize global state ──
    unsafe {
        APP = Some(AppState {
            editor,
            status_file,
            status_cursor,
            status_encoding,
            file_path: initial_path,
            modified: false,
            win,
        });
    }

    // ════════════════════════════════════════════════════════════════
    //  Event wiring
    // ════════════════════════════════════════════════════════════════

    // ── New ──
    btn_new.on_click(|_| new_file());

    // ── Open ──
    btn_open.on_click(|_| open_file());

    // ── Save ──
    btn_save.on_click(|_| {
        save_current();
    });

    // ── Save As ──
    btn_save_as.on_click(|_| {
        save_as();
    });

    btn_print.on_click(|_| print());

    // ── Clipboard toolbar buttons ──
    btn_copy.on_click(|_| {
        app().editor.copy();
    });

    btn_cut.on_click(|_| {
        if app().editor.cut() {
            let s = app();
            if !s.modified {
                s.modified = true;
                update_title(s);
            }
        }
    });

    btn_paste.on_click(|_| {
        if app().editor.paste() > 0 {
            let s = app();
            if !s.modified {
                s.modified = true;
                update_title(s);
            }
        }
    });

    // ── Keyboard shortcuts ──
    // Note: Ctrl+C/V/X/A are handled internally by the TextEditor widget.
    // The window on_key_down only receives keys NOT consumed by the focused control.
    app().win.on_key_down(|ke| {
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
        .item(1, i18n::t("New"), 0)
        .item(2, i18n::t("Open..."), 0)
        .separator()
        .item(3, i18n::t("Save"), 0)
        .item(4, i18n::t("Save As..."), 0)
        .separator()
        .item(6, i18n::t("Print…"), 0)
        .separator()
        .item(5, i18n::t("Quit"), 0)
        .end_menu()
        .menu(i18n::t("Edit"))
        .item(10, i18n::t("Cut"), 0)
        .item(11, i18n::t("Copy"), 0)
        .item(12, i18n::t("Paste"), 0)
        .separator()
        .item(13, i18n::t("Select All"), 0)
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
            10 => {
                app().editor.cut();
            }
            11 => {
                app().editor.copy();
            }
            12 => {
                app().editor.paste();
            }
            13 => {
                app().editor.select_all();
            }
            _ => {}
        }
    });

    win.on_close_request(|_| unless_unsaved(|| anyui::quit()));

    // ── Text change tracking ──
    app().editor.on_text_changed(|_| {
        let s = app();
        if !s.modified {
            s.modified = true;
            update_title(s);
        }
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
    s.status_file.set_text(&display_filename(&s.file_path));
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
    s.status_file.set_text(&display_filename(&s.file_path));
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

fn make_title(path: &str, modified: bool) -> String {
    let name = if path.is_empty() {
        i18n::t("Untitled")
    } else {
        basename(path)
    };
    let mut t = String::new();
    if modified {
        t.push_str("* ");
    }
    t.push_str(name);
    t.push_str(" - ");
    t.push_str(i18n::t("Notepad"));
    t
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
