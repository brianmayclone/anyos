// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Address and subject rows. All fields live as long as their message.
use super::*;
use core::cell::Cell;

const ROW: u32 = 34;
const FROM: usize = 0;
const CC: usize = 2;
const BCC: usize = 3;
const PRIORITY: usize = 5;
const SIGNATURE: usize = 6;
const SECURITY: usize = 7;

pub(super) struct Header {
    scroll: anyui::ScrollView,
    rows: [anyui::View; 8],
    to: anyui::Label,
    copies: Cell<bool>,
    details: Cell<Option<usize>>,
    format: anyui::Toolbar,
    formatting: Cell<bool>,
    sender: Cell<bool>,
}

impl Header {
    pub(super) fn new(ui: &Ui, format: anyui::Toolbar) -> Rc<Self> {
        let colors = tc();
        let scroll = anyui::ScrollView::new();
        scroll.set_dock(anyui::DOCK_TOP);
        scroll.set_color(colors.editor_bg);
        ui.win.add(&scroll);
        let row = |name: &str, field: &anyui::Control| {
            let view = anyui::View::new();
            view.set_color(colors.editor_bg);
            let line = anyui::Divider::new();
            line.set_dock(anyui::DOCK_BOTTOM);
            line.set_size(100, 1);
            line.set_margin(18, 0, 18, 0);
            view.add(&line);
            let label = anyui::Label::new(name);
            label.set_dock(anyui::DOCK_LEFT);
            label.set_margin(18, 4, 0, 4);
            label.set_size(74, 26);
            label.set_font_size(14);
            label.set_text_color(colors.text_secondary);
            view.add(&label);
            field.set_dock(anyui::DOCK_FILL);
            field.set_margin(0, 3, 16, 3);
            field.set_font_size(14);
            view.add(field);
            scroll.add(&view);
            (view, label)
        };
        let (to_row, to) = row(t("To"), &ui.to);
        to.set_tooltip("Cc / Bcc");
        let rows = [
            row(t("From"), &ui.from_list).0, to_row,
            row(t("Cc"), &ui.cc).0, row(t("Bcc"), &ui.bcc).0,
            row(t("Subject"), &ui.subject).0, row(t("Priority"), &ui.priority).0,
            row(t("Signature"), &ui.sig_list).0, row(t("Security"), &ui.security).0,
        ];
        for field in [ui.to, ui.cc, ui.bcc] { field.set_color(0); }
        ui.subject.set_color(0);
        for list in [ui.from_list, ui.priority, ui.sig_list, ui.security] { list.set_flat(true); }
        format.set_visible(false);
        let header = Rc::new(Self {
            scroll, rows, to, format, formatting: Cell::new(false),
            copies: Cell::new(Self::has_copies(ui)), details: Cell::new(None),
            sender: Cell::new(app().config.accounts.len() > 1),
        });
        header.fit(ui);
        header
    }

    fn has_copies(ui: &Ui) -> bool {
        !field_text(&ui.cc).trim().is_empty() || !field_text(&ui.bcc).trim().is_empty()
    }

    fn fit(&self, ui: &Ui) {
        let (width, height) = ui.win.get_size();
        let mut y = 0;
        let mut visible = [true; 8];
        visible[FROM] = self.sender.get();
        visible[CC] = self.copies.get();
        visible[BCC] = self.copies.get();
        for index in [PRIORITY, SIGNATURE, SECURITY] {
            visible[index] = self.details.get() == Some(index);
        }
        let count = visible.iter().filter(|v| **v).count() as u32;
        let reserve = if self.formatting.get() { 176 } else { 136 };
        let shown = (height.saturating_sub(reserve) / ROW).max(2).min(count);
        let inner = width.saturating_sub(if shown < count { 16 } else { 0 });
        for (row, show) in self.rows.iter().zip(visible) {
            row.set_visible(show);
            if show {
                row.set_position(0, y);
                row.set_size(inner, ROW);
                y += ROW as i32;
            }
        }
        self.scroll.set_size(width, shown * ROW);
    }

    fn copies(&self, ui: &Ui, show: bool) {
        self.copies.set(show || Self::has_copies(ui));
        self.fit(ui);
        self.scroll.set_scroll_offsets(0, 0);
        if self.copies.get() { ui.cc.focus(); } else { ui.to.focus(); }
    }

    fn toggle_format(&self, ui: &Ui) {
        self.formatting.set(!self.formatting.get());
        self.format.set_visible(self.formatting.get());
        self.fit(ui);
        ui.editor.focus();
    }
}

fn checked(on: bool) -> u32 {
    if on { anyui::MENU_FLAG_CHECKED } else { 0 }
}

impl Header {
    pub(super) fn bind(self: &Rc<Self>, ui: Ui, state: &Shared, format: anyui::IconButton) {
        let view = t("View");
        let mut builder = anyui::MenuBarBuilder::new()
            .menu(t("File"))
            .item_with_keys(1, t("Save Draft"), "Ctrl+S", 0)
            .item(2, t("Attach"), 0)
            .separator()
            .item(3, t("Send later..."), 0)
            .item_with_keys(4, t("Send"), "Ctrl+Enter", 0)
            .end_menu()
            .menu(view)
            .item_with_keys(5, "Cc / Bcc", "Ctrl+Shift+C", checked(self.copies.get()))
            .item(6, t("Format"), 0)
            .item(7, t("From"), checked(self.sender.get()))
            .end_menu()
            .menu(t("Message"))
            .item(8, t("Priority"), 0)
            .item(16, t("Security"), 0)
            .item(9, t("Return receipt"), 0)
            .item(10, t("Plain text only"), 0)
            .separator()
            .item(17, t("Signature"), 0)
            .item(11, t("Add or remove signature"), 0)
            .item(12, t("Edit signature..."), 0)
            .end_menu()
            .menu(t("Address Book"))
            .item(13, t("To"), 0)
            .item(14, t("Cc"), 0)
            .item(15, t("Bcc"), 0)
            .end_menu();
        let menu = Rc::new(anyui::MenuBar::set(ui.win.id(), builder.build()));
        let action = {
            let header = self.clone();
            let state = state.clone();
            let menu = menu.clone();
            Rc::new(move |id| {
                match id {
                    1 => { save_or_warn(&ui, &state, false); }
                    2 => add_attachment(&ui, &state),
                    3 => schedule_dialog(&ui, &state),
                    4 => return send(&ui, &state),
                    5 => header.copies(&ui, !header.copies.get()),
                    6 => header.toggle_format(&ui),
                    7 => {
                        header.sender.set(!header.sender.get());
                        header.fit(&ui);
                        header.scroll.set_scroll_offsets(0, 0);
                        menu.update_item(7, checked(header.sender.get()));
                    }
                    8 | 16 | 17 => {
                        let row = match id { 8 => PRIORITY, 16 => SECURITY, _ => SIGNATURE };
                        let open = header.details.get() != Some(row);
                        header.details.set(open.then_some(row));
                        header.fit(&ui);
                        header.scroll.set_scroll_offsets(0, if open { 8 * ROW as i32 } else { 0 });
                        for option in [8, 16, 17] {
                            menu.update_item(option, checked(open && id == option));
                        }
                    }
                    9 | 10 => {
                        let mut st = state.borrow_mut();
                        st.dirty = true;
                        let flag = if id == 9 { &mut st.receipt } else { &mut st.plain_only };
                        *flag = !*flag;
                        menu.update_item(id, checked(*flag));
                    }
                    11 => toggle_signature(&ui, &state),
                    12 => {
                        let idx = state.borrow().account_idx();
                        let state = state.clone();
                        signature_dialog(&ui.win, idx, move || after_signatures_changed(&ui, &state, false));
                    }
                    13 => address_book_dialog(&ui.win, ui.to, t("To")),
                    14 | 15 => {
                        header.copies(&ui, true);
                        let (field, title) = if id == 14 { (ui.cc, t("Cc")) } else { (ui.bcc, t("Bcc")) };
                        address_book_dialog(&ui.win, field, title);
                    }
                    _ => {}
                }
                menu.update_item(5, checked(header.copies.get()));
                menu.update_item(6, checked(header.formatting.get()));
            })
        };
        let click = action.clone();
        menu.on_item(move |e| click(e.item_id));
        let click = action.clone();
        self.to.on_click(move |_| click(5));
        let click = action.clone();
        format.on_click(move |_| click(6));
        let submit = action.clone();
        ui.editor.on_submit(move |_| submit(4));
        let header = self.clone();
        ui.win.on_resize(move |_| header.fit(&ui));
        // Text controls consume Ctrl+C even when Shift is held. Only
        // unhandled keys bubble to the window.
        let fields: [&anyui::Control; 5] = [&ui.to, &ui.cc, &ui.bcc, &ui.subject, &ui.editor];
        for field in fields {
            let action = action.clone();
            field.on_key_down(move |e| {
                if e.ctrl() && e.shift() && matches!(char::from_u32(e.char_code), Some('c' | 'C')) {
                    action(5);
                }
            });
        }
        ui.win.on_key_down(move |e| {
            if !e.ctrl() { return; }
            match e.char_code as u8 {
                b'c' | b'C' if e.shift() => action(5),
                b's' | b'S' => action(1),
                b'k' | b'K' => format_bar::link_dialog(&ui.win, ui.editor, t),
                b'f' | b'F' | b'h' | b'H' => format_bar::find_dialog(ui.editor, t),
                _ if e.keycode == anyui::KEY_ENTER => action(4),
                _ => {}
            }
        });
    }
}
