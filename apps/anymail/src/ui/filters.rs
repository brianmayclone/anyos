// SPDX-License-Identifier: MIT
//! Inbox categories and the current mailbox filter share one list header.
use crate::{
    app,
    state::{AppState, CategoryFilter as Category},
    tc, MessageSummary,
};
use anyos_std::{format, fs, i18n::t};
use libanyui_client as ui;
use ui::Widget;

const CATEGORIES: [(Category, &str, &str, u32); 5] = [
    (Category::All, "All", "stack-2", 0xff368bff),
    (Category::Primary, "Primary", "user", 0xff368bff),
    (
        Category::Transactions,
        "Transactions",
        "receipt",
        0xff27ad78,
    ),
    (Category::Updates, "Updates", "bell", 0xffa275e2),
    (
        Category::Promotions,
        "Promotions",
        "speakerphone",
        0xffef892a,
    ),
];

#[derive(Clone, Copy)]
enum Rule {
    Unread,
    Flagged,
    Attachment,
    Personal,
}

const RULES: [(Rule, &str); 4] = [
    (Rule::Unread, "Unread"),
    (Rule::Flagged, "Flagged"),
    (Rule::Attachment, "With Attachment"),
    (Rule::Personal, "Only to Me"),
];

pub(crate) struct Filters {
    bar: ui::View,
    buttons: [ui::IconButton; 5],
    toggle: ui::IconButton,
    caption: ui::Label,
    choice: ui::IconButton,
    active: bool,
    rule: usize,
    pub categories: bool,
    width: u32,
}

fn path(base: &str) -> alloc::string::String {
    format!("{}/categories.conf", base)
}

pub(crate) fn change_categories(show: bool) {
    if fs::write_bytes(&path(&app().base_dir), if show { b"1" } else { b"0" }).is_err() {
        crate::set_status("Could not save settings");
        return;
    }
    app().filters.categories = show;
    app().category_filter = Category::All;
    changed();
}

fn changed() {
    super::list::clear_selection(app());
    super::list::apply_filters();
}

fn button(parent: &ui::View, icon: &str, name: &str, color: u32) -> ui::IconButton {
    let b = ui::IconButton::new("");
    b.set_flat_style(true);
    b.set_centered(true);
    b.set_tooltip(t(name));
    b.set_system_icon(icon, ui::IconType::Outline, color, 17);
    parent.add(&b);
    b
}

impl Filters {
    pub fn new(parent: &ui::View, base: &str) -> Self {
        let bar = ui::View::new();
        bar.set_dock(ui::DOCK_TOP);
        bar.set_size(320, 46);
        bar.set_color(tc().editor_bg);
        parent.add(&bar);
        let buttons = CATEGORIES.map(|(category, name, icon, color)| {
            let b = button(&bar, icon, name, color);
            b.on_click(move |_| {
                app().category_filter = category;
                changed();
            });
            b
        });
        let toggle = button(&bar, "filter", "Filter messages", tc().text);
        toggle.on_click(|_| {
            let f = &mut app().filters;
            f.active = !f.active;
            changed();
        });
        let caption = ui::Label::new(t("Filtered by:"));
        caption.set_font_size(12);
        caption.set_text_color(tc().text_secondary);
        bar.add(&caption);
        let choice = button(&bar, "chevron-down", "Filter messages", tc().accent);
        choice.set_font_size(12);
        choice.set_style(ui::STYLE_TRAILING_ICON, 1);
        let menu = ui::ContextMenu::new(&format!(
            "@mail\x1f{}|@flag\x1f{}|@paperclip\x1f{}|@user\x1f{}",
            t(RULES[0].1),
            t(RULES[1].1),
            t(RULES[2].1),
            t(RULES[3].1)
        ));
        choice.set_context_menu(&menu);
        let trigger = choice.clone();
        choice.on_click(move |_| trigger.open_popup());
        let trigger = choice.clone();
        caption.on_click(move |_| trigger.open_popup());
        menu.on_item_click(|e| {
            if (e.index as usize) < RULES.len() {
                app().filters.rule = e.index as usize;
                changed();
            }
        });
        let categories = fs::read_to_string(&path(base)).as_deref() != Ok("0");
        Self {
            bar,
            buttons,
            toggle,
            caption,
            choice,
            active: false,
            rule: 0,
            categories,
            width: 0,
        }
    }

    pub fn matches(&self, a: &AppState, m: &MessageSummary) -> bool {
        if !self.active {
            return true;
        }
        match RULES[self.rule].0 {
            Rule::Unread => !m.is_seen(),
            Rule::Flagged => m.is_flagged(),
            Rule::Attachment => m.has_attachment(),
            Rule::Personal => {
                m.to.len() == 1
                    && a.config.accounts.iter().enumerate().any(|(i, account)| {
                        m.inbox_account
                            .as_ref()
                            .map_or(i == a.current_account, |id| id == &account.id)
                            && !account.email.is_empty()
                            && account.email.eq_ignore_ascii_case(&m.to[0].address)
                    })
            }
        }
    }
}

pub fn fit(a: &mut AppState, force: bool) {
    let f = &mut a.filters;
    let width = f.bar.get_size().0;
    let inbox =
        a.current_folder.eq_ignore_ascii_case("INBOX") || a.current_folder == "Unified Inbox";
    if !inbox {
        a.category_filter = Category::All;
    }
    if !force && width == f.width {
        return;
    }
    f.width = width;
    let end = width.saturating_sub(39);
    f.toggle.set_position(end as i32, 8);
    f.toggle.set_size(31, 30);
    f.toggle.set_system_icon(
        "filter",
        ui::IconType::Outline,
        if f.active { 0xffffffff } else { tc().text },
        17,
    );
    f.toggle
        .set_color(if f.active { tc().selection } else { 0 });
    let name = t(RULES[f.rule].1);
    let needed = ui::measure_text(name, 0, 12).0 + 49;
    let prefix = ui::measure_text(t("Filtered by:"), 0, 12).0 + 6;
    let cats = inbox && f.categories;
    let room = end.saturating_sub(8);
    let full = room >= needed + if cats { 130 } else { 0 };
    let choice = if !f.active {
        0
    } else if full {
        needed
    } else {
        30
    };
    let left = end.saturating_sub(choice);
    // Keep the rule on one line. Drop the prefix before dropping the rule name.
    let caption = f.active && full && room >= needed + prefix + if cats { 130 } else { 0 };
    f.caption.set_visible(caption);
    f.choice.set_visible(f.active);
    f.caption.set_position(left.saturating_sub(prefix) as i32, 15);
    f.caption.set_size(prefix, 20);
    f.choice.set_tooltip(name);
    f.choice.set_text(if full { name } else { "" });
    f.choice.set_position(left as i32, 8);
    f.choice.set_size(choice.max(1), 30);
    let available = room.saturating_sub(choice + if caption { prefix } else { 0 });
    let selected = CATEGORIES
        .iter()
        .find(|c| c.0 == a.category_filter)
        .unwrap();
    let extra = ui::measure_text(t(selected.1), 0, 13).0 + 22;
    let label = available >= 5 * 32 + extra;
    let step = (available.saturating_sub(if label { extra } else { 0 }) / 5).min(55);
    let mut x = 6;
    for (b, (category, title, icon, tint)) in f.buttons.iter().zip(CATEGORIES) {
        let active = category == a.category_filter;
        b.set_visible(cats && step >= 18);
        let named = active && label;
        let size = step + if named { extra } else { 0 };
        b.set_text(if named { t(title) } else { "" });
        b.set_font_size(13);
        let accent = if ui::theme::is_light() { 0xff0063c6 } else { 0xff84c4ff };
        b.set_system_icon(
            icon,
            ui::IconType::Outline,
            if active { accent } else { tint },
            17,
        );
        b.set_text_color(if active { accent } else { tc().text });
        b.set_color(if active { super::style::selection() } else { 0 });
        b.set_position(x, 8);
        b.set_size(size.max(1), 30);
        x += size as i32;
    }
}
