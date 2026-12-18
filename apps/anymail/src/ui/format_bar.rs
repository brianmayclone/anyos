// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Formatting toolbar of the rich text editor (font, size, bold/italic,
//! color, lists, alignment, link, undo/redo). Shared by the compose window
//! and the signature editor.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;

use anyos_std::format;
use libanyui_client as anyui;
use libanyui_client::{IconType, RichProp, Widget};

use crate::ui::style;

const FONT_ITEMS: &str = "Sans-serif|Monospace";
const SIZES: [u32; 11] = [10, 12, 14, 16, 18, 20, 24, 28, 32, 36, 48];
const SIZE_ITEMS: &str = "10|12|14|16|18|20|24|28|32|36|48";

/// Buttons whose active state follows the caret.
struct Toggle {
    button: anyui::IconButton,
    prop: RichProp,
    /// Value of `prop` at which the button counts as active.
    active_value: i32,
    shown: Cell<bool>,
}

pub(crate) struct FormatBar {
    pub(crate) view: anyui::Toolbar,
    editor: anyui::RichTextEditor,
    font: anyui::DropDown,
    size: anyui::DropDown,
    toggles: Vec<Toggle>,
    /// Last values pushed to the dropdowns (avoids re-selecting every tick).
    shown_font: Cell<i32>,
    shown_size: Cell<i32>,
    active_bg: u32,
}

impl FormatBar {
    /// Update toggle buttons and dropdowns from the caret/selection state.
    pub(crate) fn refresh(&self) {
        for t in &self.toggles {
            let on = self.editor.prop(t.prop) == t.active_value;
            if on != t.shown.get() {
                t.shown.set(on);
                t.button.set_color(if on { self.active_bg } else { 0 });
            }
        }
        let font = self.editor.prop(RichProp::Font);
        if font != self.shown_font.get() {
            self.shown_font.set(font);
            self.font.set_selected_index(font as u32);
        }
        let size = self.editor.prop(RichProp::Size);
        if size != self.shown_size.get() {
            self.shown_size.set(size);
            if let Some(i) = SIZES.iter().position(|&s| s as i32 == size) {
                self.size.set_selected_index(i as u32);
            }
        }
    }
}

fn icon_button(
    bar: &anyui::Toolbar,
    icon: &str,
    tip: &str,
    color: u32,
    on_click: impl FnMut(&anyui::ClickEvent) + 'static,
) -> anyui::IconButton {
    let b = bar.add_icon_button("");
    b.set_size(30, 30);
    b.set_system_icon(icon, IconType::Outline, color, 18);
    b.set_tooltip(tip);
    b.on_click(on_click);
    b
}

/// Build the formatting toolbar for `editor`. The caller adds `bar.view` to a
/// window and calls `refresh()` periodically.
pub(crate) fn build(
    editor: anyui::RichTextEditor,
    parent_w: u32,
    t: fn(&str) -> &str,
    open_link_dialog: impl Fn() + Clone + 'static,
    open_find_dialog: impl Fn() + Clone + 'static,
) -> Rc<FormatBar> {
    let tc = anyui::theme::colors();
    let view = anyui::Toolbar::new();
    view.set_dock(anyui::DOCK_TOP);
    view.set_size(parent_w, 40);
    view.set_color(tc.toolbar_bg);
    view.set_padding(6, 4, 6, 4);

    let font = anyui::DropDown::new(FONT_ITEMS);
    font.set_size(116, 28);
    view.add(&font);
    font.on_selection_changed(move |e| {
        editor.set_prop(RichProp::Font, e.index);
        editor.focus();
    });

    let size = anyui::DropDown::new(SIZE_ITEMS);
    size.set_size(62, 28);
    size.set_selected_index(2);
    view.add(&size);
    size.on_selection_changed(move |e| {
        if let Some(&px) = SIZES.get(e.index as usize) {
            editor.set_prop(RichProp::Size, px);
            editor.focus();
        }
    });

    let c = tc.text_secondary;
    let mut toggles: Vec<Toggle> = Vec::new();
    let mut toggle = |bar: &anyui::Toolbar, icon: &str, tip: &str, prop: RichProp, active: i32, apply: fn(&anyui::RichTextEditor)| {
        let b = icon_button(bar, icon, tip, c, move |_| {
            apply(&editor);
            editor.focus();
        });
        toggles.push(Toggle {
            button: b,
            prop,
            active_value: active,
            shown: Cell::new(false),
        });
    };

    view.add_separator();
    toggle(&view, "bold", t("Bold (Ctrl+B)"), RichProp::Bold, 1, |e| e.toggle(RichProp::Bold));
    toggle(&view, "italic", t("Italic (Ctrl+I)"), RichProp::Italic, 1, |e| e.toggle(RichProp::Italic));
    toggle(&view, "underline", t("Underline (Ctrl+U)"), RichProp::Underline, 1, |e| e.toggle(RichProp::Underline));
    toggle(&view, "strikethrough", t("Strikethrough"), RichProp::Strike, 1, |e| e.toggle(RichProp::Strike));

    // Text color: opens the color dialog.
    icon_button(&view, "palette", t("Text color"), c, move |_| {
        let cur = editor.prop(RichProp::Color) as u32;
        let initial = format!("#{:08X}", if cur == 0 { 0xFF000000 } else { cur });
        anyui::ColorPickerDialog::show(&initial, move |value| {
            let hex = value.trim().trim_start_matches('#');
            match u32::from_str_radix(hex, 16) {
                Ok(v) => {
                    editor.set_prop(RichProp::Color, 0xFF00_0000 | (v & 0xFF_FFFF));
                    editor.focus();
                    true
                }
                Err(_) => false,
            }
        });
    });
    icon_button(&view, "eraser", t("Default text color"), c, move |_| {
        editor.set_prop(RichProp::Color, 0);
        editor.focus();
    });

    view.add_separator();
    toggle(&view, "list", t("Bulleted list"), RichProp::List, 1, |e| {
        let on = e.prop(RichProp::List) == 1;
        e.set_prop(RichProp::List, if on { 0 } else { 1 });
    });
    toggle(&view, "list-numbers", t("Numbered list"), RichProp::List, 2, |e| {
        let on = e.prop(RichProp::List) == 2;
        e.set_prop(RichProp::List, if on { 0 } else { 2 });
    });
    icon_button(&view, "indent-decrease", t("Decrease indent"), c, move |_| {
        let v = editor.prop(RichProp::Indent);
        editor.set_prop(RichProp::Indent, (v - 1).max(0) as u32);
        editor.focus();
    });
    icon_button(&view, "indent-increase", t("Increase indent"), c, move |_| {
        let v = editor.prop(RichProp::Indent);
        editor.set_prop(RichProp::Indent, (v + 1).min(6) as u32);
        editor.focus();
    });
    toggle(&view, "blockquote", t("Quote"), RichProp::Quote, 1, |e| {
        let q = e.prop(RichProp::Quote);
        e.set_prop(RichProp::Quote, if q > 0 { 0 } else { 1 });
    });

    view.add_separator();
    toggle(&view, "align-left", t("Align left"), RichProp::Align, 0, |e| e.set_prop(RichProp::Align, 0));
    toggle(&view, "align-center", t("Center"), RichProp::Align, 1, |e| e.set_prop(RichProp::Align, 1));
    toggle(&view, "align-right", t("Align right"), RichProp::Align, 2, |e| e.set_prop(RichProp::Align, 2));

    view.add_separator();
    {
        let open = open_link_dialog.clone();
        icon_button(&view, "link", t("Insert link (Ctrl+K)"), c, move |_| open());
    }
    icon_button(&view, "photo", t("Insert image"), c, move |_| insert_image(editor, t));
    icon_button(&view, "clear-formatting", t("Clear formatting"), c, move |_| {
        editor.clear_formatting();
        editor.focus();
    });

    view.add_separator();
    {
        let open = open_find_dialog.clone();
        icon_button(&view, "search", t("Find and replace (Ctrl+F)"), c, move |_| open());
    }
    icon_button(&view, "arrow-back-up", t("Undo (Ctrl+Z)"), c, move |_| {
        editor.undo();
        editor.focus();
    });
    icon_button(&view, "arrow-forward-up", t("Redo (Ctrl+Y)"), c, move |_| {
        editor.redo();
        editor.focus();
    });

    Rc::new(FormatBar {
        view,
        editor,
        font,
        size,
        toggles,
        shown_font: Cell::new(-1),
        shown_size: Cell::new(-1),
        active_bg: tc.selection,
    })
}

/// Modal dialog asking for a link URL; applies it to `editor`.
pub(crate) fn link_dialog(owner: &anyui::Window, editor: anyui::RichTextEditor, t: fn(&str) -> &str) {
    let colors = anyui::theme::colors();
    let win = anyui::Window::new(t("Insert Link"), -1, -1, 460, 150);
    win.set_color(colors.window_bg);
    win.set_modal(owner);

    let label = anyui::Label::new(&format!("{}:", t("Link address (URL)")));
    label.set_position(16, 14);
    label.set_size(420, 20);
    label.set_text_color(colors.text_secondary);
    win.add(&label);

    let field = anyui::TextField::new();
    field.set_position(16, 38);
    field.set_size(428, 26);
    let existing = editor.link();
    field.set_text(if existing.is_empty() { "https://" } else { existing.as_str() });
    win.add(&field);

    let remove = style::Pill::new(&win, 16, 90, 120, 32, t("Remove link"), style::Kind::Secondary);
    let cancel = style::Pill::new(&win, 246, 90, 90, 32, t("Cancel"), style::Kind::Secondary);
    let ok = style::Pill::new(&win, 346, 90, 98, 32, t("OK"), style::Kind::Primary);

    let w = win.clone();
    cancel.on_click(move |_| w.destroy());
    let w = win.clone();
    remove.on_click(move |_| {
        editor.set_link("");
        w.destroy();
        editor.focus();
    });
    let w = win.clone();
    ok.on_click(move |_| {
        let mut buf = [0u8; 2048];
        let n = field.get_text(&mut buf) as usize;
        let url = String::from(core::str::from_utf8(&buf[..n]).unwrap_or("").trim());
        if !url.is_empty() && url != "https://" {
            editor.set_link(&url);
        }
        w.destroy();
        editor.focus();
    });
    win.on_close(|_| {});
    field.focus();
}

/// Pick an image file and insert it at the caret.
pub(crate) fn insert_image(editor: anyui::RichTextEditor, t: fn(&str) -> &str) {
    let path = match anyui::FileDialog::open_file() {
        Some(p) => p,
        None => return,
    };
    match anyos_std::fs::read_to_vec(&path) {
        Ok(data) => {
            if !editor.insert_image(&data) {
                anyui::MessageBox::show(
                    anyui::MessageBoxType::Warning,
                    t("Only PNG, JPEG and GIF images (up to 12 MB) can be inserted."),
                    Some("OK"),
                );
            }
        }
        Err(_) => {
            anyui::MessageBox::show(
                anyui::MessageBoxType::Alert,
                &format!("{}: {}", t("Cannot read file"), path),
                Some("OK"),
            );
        }
    }
    editor.focus();
}

fn field_string(f: &anyui::TextField) -> String {
    let mut buf = [0u8; 1024];
    let n = f.get_text(&mut buf) as usize;
    String::from(core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or(""))
}

/// Non-modal find & replace window for `editor`.
pub(crate) fn find_dialog(editor: anyui::RichTextEditor, t: fn(&str) -> &str) {
    let colors = anyui::theme::colors();
    let win = anyui::Window::new(t("Find and Replace"), -1, -1, 500, 214);
    win.set_color(colors.window_bg);

    let label = |text: &str, y: i32| {
        let l = anyui::Label::new(&format!("{}:", text));
        l.set_position(16, y + 4);
        l.set_size(96, 20);
        l.set_text_color(colors.text_secondary);
        win.add(&l);
    };
    label(t("Find"), 14);
    let find = anyui::TextField::new();
    find.set_position(116, 14);
    find.set_size(368, 26);
    win.add(&find);
    label(t("Replace with"), 48);
    let with = anyui::TextField::new();
    with.set_position(116, 48);
    with.set_size(368, 26);
    win.add(&with);

    let case = anyui::Checkbox::new(t("Match case"));
    case.set_position(116, 84);
    case.set_size(160, 20);
    win.add(&case);
    let status = anyui::Label::new("");
    status.set_position(16, 112);
    status.set_size(468, 20);
    status.set_text_color(colors.text_secondary);
    win.add(&status);

    let prev = style::Pill::new(&win, 16, 140, 110, 32, t("Previous"), style::Kind::Secondary);
    let next = style::Pill::new(&win, 134, 140, 110, 32, t("Find next"), style::Kind::Primary);
    let one = style::Pill::new(&win, 252, 140, 110, 32, t("Replace"), style::Kind::Secondary);
    let all = style::Pill::new(&win, 370, 140, 114, 32, t("Replace all"), style::Kind::Secondary);

    let report = move |needle: &str, found: bool| {
        if needle.is_empty() {
            status.set_text("");
        } else if !found {
            status.set_text(t("Not found."));
        } else {
            let n = editor.count_matches(needle, case.get_state() != 0);
            status.set_text(&format!("{}: {}", t("Matches"), n));
        }
    };
    let go = move |backwards: bool| {
        let needle = field_string(&find);
        let ok = !needle.is_empty() && editor.find(&needle, case.get_state() != 0, backwards);
        report(&needle, ok);
    };
    next.on_click(move |_| go(false));
    prev.on_click(move |_| go(true));
    one.on_click(move |_| {
        let needle = field_string(&find);
        if needle.is_empty() {
            return;
        }
        let n = editor.replace_current(&needle, &field_string(&with), case.get_state() != 0);
        if n > 0 {
            status.set_text(t("Replaced."));
        } else {
            go(false);
        }
    });
    all.on_click(move |_| {
        let needle = field_string(&find);
        if needle.is_empty() {
            return;
        }
        let n = editor.replace_all(&needle, &field_string(&with), case.get_state() != 0);
        status.set_text(&format!("{}: {}", t("Replaced"), n));
    });
    find.on_submit(move |_| go(false));
    win.on_close(|_| {});
    find.focus();
}
