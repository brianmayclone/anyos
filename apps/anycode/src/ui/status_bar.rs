use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::t;
use core::cell::{Cell, RefCell};
use libanyui_client as ui;

const SLOTS: usize = 3;

pub struct StatusBar {
    pub panel: ui::View,
    file: ui::Label,
    cursor: ui::Label,
    language: ui::Label,
    branch: ui::Label,
    encoding: ui::Label,
    project: ui::Label,
    problems: ui::Label,
    analysis: ui::Label,
    /// Places for extensions and what stands in them.
    slots: [ui::PlainButton; SLOTS],
    items: RefCell<Vec<(String, String, String)>>,
    status_text: RefCell<String>,
    page: Cell<bool>,
    last_position: Cell<Option<(u32, u32)>>,
}

impl StatusBar {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_color(tc.toolbar_bg);
        panel.set_size(900, 28);
        let rule = ui::View::new();
        rule.set_dock(ui::DOCK_TOP);
        rule.set_size(900, 1);
        rule.set_color(tc.separator);
        panel.add(&rule);
        let item = |text: &str, w, dock, color| {
            let label = ui::Label::new(text);
            label.set_dock(dock);
            label.set_size(w, 20);
            label.set_margin(8, 6, 8, 1);
            label.set_font_size(11);
            label.set_text_color(color);
            panel.add(&label);
            label
        };
        Self {
            cursor: item("", 114, ui::DOCK_RIGHT, tc.text),
            encoding: item("UTF-8", 44, ui::DOCK_RIGHT, tc.text_secondary),
            language: item("", 90, ui::DOCK_RIGHT, tc.text_secondary),
            slots: core::array::from_fn(|i| {
                let button = ui::PlainButton::new("");
                button.set_dock(ui::DOCK_RIGHT);
                button.set_size(60, 22);
                button.set_margin(2, 1, 2, 4);
                button.set_font_size(11);
                button.set_text_color(tc.text_secondary);
                button.set_visible(false);
                button.on_click(move |_| {
                    let id = crate::app().status.items.borrow().get(i).map(|x| x.0.clone());
                    if let Some(id) = id {
                        crate::logic::extensions::clicked(&id);
                    }
                });
                panel.add(&button);
                button
            }),
            items: RefCell::new(Vec::new()),
            file: item("", 126, ui::DOCK_LEFT, tc.text),
            problems: item("", 170, ui::DOCK_LEFT, tc.text_secondary),
            branch: item("", 104, ui::DOCK_LEFT, tc.accent),
            project: item("", 132, ui::DOCK_LEFT, tc.text_secondary),
            analysis: item("", 120, ui::DOCK_FILL, tc.text_secondary),
            panel,
            page: Cell::new(false),
            last_position: Cell::new(None),
            status_text: RefCell::new(String::new()),
        }
    }

    pub fn fit(&self, w: u32, editing: bool) {
        self.cursor.set_visible(editing);
        self.language.set_visible(editing && w >= 680);
        self.encoding.set_visible(editing && w >= 870);
        self.project.set_visible(w >= 1040 || !editing);
        self.branch.set_visible(w >= 900 || !editing);
        fit_text(
            &self.analysis,
            t(&self.status_text.borrow()),
            self.analysis.get_size().0,
        );
        if !editing {
            self.last_position.set(None);
        }
    }

    pub fn set_filename(&self, name: &str) {
        fit_text(&self.file, name, 126);
    }

    pub fn set_cursor(&self, line: u32, col: u32) {
        if !self.page.get() && self.last_position.replace(Some((line, col))) != Some((line, col)) {
            self.cursor.set_text(&format!(
                "{} {}, {} {}",
                t("Ln"),
                line + 1,
                t("Col"),
                col + 1
            ));
        }
    }

    /// Pages have no text position and no encoding.
    pub fn set_page(&self, page: bool) {
        self.page.set(page);
        self.encoding.set_text(if page { "" } else { "UTF-8" });
        if page {
            self.set_language("");
            self.cursor.set_text("");
            self.last_position.set(None);
        }
    }

    pub fn set_language(&self, lang: &str) {
        self.language.set_text(lang);
    }
    pub fn set_branch(&self, branch: &str) {
        fit_text(&self.branch, branch, 104);
    }
    pub fn set_project_type(&self, text: &str) {
        fit_text(&self.project, text, 132);
    }
    pub fn set_problems(&self, errors: usize, warnings: usize) {
        self.problems.set_visible(errors + warnings > 0);
        if errors + warnings > 0 {
            self.problems
                .set_text(&anyos_std::i18n::tf("Errors: {}   Warnings: {}", &[&errors, &warnings]));
        }
    }
    /// Something an extension wants to show. An empty text takes it away.
    pub fn set_item(&self, id: &str, text: &str, tip: &str) {
        let mut items = self.items.borrow_mut();
        let known = items.iter().position(|i| i.0 == id);
        match (known, text.is_empty()) {
            (Some(i), true) => {
                items.remove(i);
            }
            (Some(i), false) => {
                items[i].1 = String::from(text);
                items[i].2 = String::from(tip);
            }
            (None, false) => items.push((String::from(id), String::from(text), String::from(tip))),
            (None, true) => return,
        }
        drop(items);
        self.show_items();
    }

    pub fn clear_items(&self) {
        self.items.borrow_mut().clear();
        self.show_items();
    }

    fn show_items(&self) {
        let items = self.items.borrow();
        for (i, slot) in self.slots.iter().enumerate() {
            let item = items.get(i);
            slot.set_visible(item.is_some());
            if let Some((_, text, tip)) = item {
                let text = super::notice::fitted(text, 110, 11);
                slot.set_size(ui::measure_text(&text, 0, 11).0 + 16, 22);
                slot.set_text(&text);
                slot.set_tooltip(if tip.is_empty() { &text } else { tip });
            }
        }
    }

    pub fn analysis_status(&self) -> String {
        self.status_text.borrow().clone()
    }

    pub fn set_analysis_status(&self, text: &str) {
        *self.status_text.borrow_mut() = String::from(text);
        fit_text(&self.analysis, t(text), self.analysis.get_size().0);
    }
}

// Labels do not clip to their own bounds. Keep the full value in the tooltip.
fn fit_text(label: &ui::Label, text: &str, width: u32) {
    label.set_tooltip(text);
    if text.is_empty() || ui::measure_text(text, 0, 11).0 <= width {
        label.set_text(text);
        return;
    }
    let dots = ui::measure_text("…", 0, 11).0;
    if width <= dots {
        label.set_text("");
        return;
    }
    let mut lo = 0;
    let mut hi = text.len();
    while hi - lo > 1 {
        let mut mid = lo + (hi - lo) / 2;
        while !text.is_char_boundary(mid) {
            mid -= 1;
        }
        if mid == lo {
            mid += text[lo..].chars().next().unwrap().len_utf8();
        }
        if mid == hi {
            break;
        }
        if ui::measure_text(&text[..mid], 0, 11).0 + dots <= width {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    label.set_text(&format!("{}…", &text[..lo]));
}
