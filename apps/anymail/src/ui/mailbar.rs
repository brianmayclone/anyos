// SPDX-License-Identifier: MIT
//! Mailbox title and actions docked beside the sidebar.
use crate::{app, tc, ComposeMode};
use anyos_std::{format, i18n::t};
use libanyui_client as ui;
use ui::Widget;

pub(crate) struct Mailbar {
    pub view: ui::View,
    title: ui::Label,
    count: ui::Label,
    buttons: [ui::IconButton; 7],
    pub search: ui::SearchField,
    width: u32,
}

impl Mailbar {
    pub fn new() -> Self {
        let view = ui::View::new();
        view.set_dock(ui::DOCK_TOP);
        view.set_size(800, 56);
        view.set_color(tc().window_bg);
        let title = ui::Label::new(t("Inbox"));
        // In the middle until there is a number of messages below it
        title.set_position(14, 16);
        title.set_font(1);
        title.set_font_size(17);
        title.set_text_color(tc().text);
        view.add(&title);
        let count = ui::Label::new("");
        count.set_position(14, 30);
        count.set_font_size(12);
        count.set_text_color(tc().text_secondary);
        view.add(&count);
        let buttons = [
            ("refresh", "Get Mail"),
            ("edit", "New Message"),
            ("archive", "Move to Archive"),
            ("trash", "Delete"),
            ("arrow-back-up", "Reply"),
            ("arrow-forward-up", "Forward message"),
            ("dots", "More"),
        ]
        .map(|(icon, caption)| {
            let b = ui::IconButton::new("");
            b.set_flat_style(true);
            b.set_size(32, 32);
            b.set_system_icon(icon, ui::IconType::Outline, tc().text, 19);
            b.set_tooltip(t(caption));
            view.add(&b);
            b
        });
        buttons[0].on_click(|_| crate::on_get_mail());
        buttons[1].on_click(|_| super::compose::open_compose(ComposeMode::New));
        buttons[2].on_click(|_| crate::on_archive());
        buttons[3].on_click(|_| crate::on_delete());
        buttons[4].on_click(|_| super::compose::open_compose(ComposeMode::Reply));
        buttons[5].on_click(|_| super::compose::open_compose(ComposeMode::Forward));
        let menu = ui::ContextMenu::new(&format!(
            "{}|{}|{}|-|{}|{}|{}|{}",
            t("Inbox Categories"),
            t("Junk"),
            t("Contacts"),
            t("Add Account"),
            t("Filters"),
            t("Settings"),
            t("Internet Accounts")
        ));
        buttons[6].set_context_menu(&menu);
        let popup = buttons[6].clone();
        buttons[6].on_click(move |_| popup.open_popup());
        super::events::bind_toolbar(&menu);
        let search = ui::SearchField::new();
        search.set_placeholder(t("Search"));
        view.add(&search);
        Self {
            view,
            title,
            count,
            buttons,
            search,
            width: 0,
        }
    }

    pub fn enable_actions(&self, delete: bool, archive: bool) {
        self.buttons[2].set_enabled(archive);
        self.buttons[3].set_enabled(delete);
    }

    pub fn set_fetching(&self, fetching: bool) {
        self.buttons[0].set_tooltip(t(if fetching { "Cancel" } else { "Get Mail" }));
    }

    pub fn update(&self, folder: &str, total: usize) {
        let name = match folder {
            "INBOX" => t("Inbox"),
            "Unified Inbox" => t("Unified Inbox"),
            "Sent" => t("Sent"),
            "Drafts" => t("Drafts"),
            "Trash" => t("Trash"),
            "Archive" => t("Archive"),
            _ => folder,
        };
        self.title.set_text(name);
        self.title.set_tooltip(name);
        let count = anyos_std::i18n::count(total as u64, "1 message", "{} messages [few]", "{} messages");
        self.count.set_text(&count);
        self.title.set_position(14, 6);
    }

    pub fn fit(&mut self) {
        let width = self.view.get_size().0;
        if width == self.width {
            return;
        }
        self.width = width;
        let search = (width / 4).clamp(96, 230);
        let mut x = width.saturating_sub(search + 12);
        self.search.set_position(x as i32, 12);
        self.search.set_size(search, 32);
        for (i, b) in self.buttons.iter().enumerate().rev() {
            let visible = width >= [530, 310, 400, 565, 490, 630, 0][i];
            b.set_visible(visible);
            if visible {
                x = x.saturating_sub(if matches!(i, 1 | 3 | 5 | 6) { 44 } else { 36 });
                b.set_position(x as i32, 12);
            }
        }
        self.title.set_size(x.saturating_sub(18), 24);
        self.count.set_size(x.saturating_sub(18), 18);
    }
}

pub fn tick() {
    super::msgpane::resize();
    let a = app();
    a.mailbar.fit();
    super::filters::fit(a, false);
}
