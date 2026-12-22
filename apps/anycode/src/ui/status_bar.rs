use alloc::{format, string::String};
use anyos_std::i18n::t;
use core::cell::{Cell, RefCell};
use libanyui_client as ui;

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
    status_text: RefCell<String>,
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
            file: item("", 126, ui::DOCK_LEFT, tc.text),
            problems: item("", 170, ui::DOCK_LEFT, tc.text_secondary),
            branch: item("", 104, ui::DOCK_LEFT, tc.accent),
            project: item("", 132, ui::DOCK_LEFT, tc.text_secondary),
            analysis: item("", 120, ui::DOCK_FILL, tc.text_secondary),
            panel,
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
            &self.status_text.borrow(),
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
        if self.last_position.replace(Some((line, col))) != Some((line, col)) {
            self.cursor.set_text(&format!(
                "{} {}, {} {}",
                t("Ln"),
                line + 1,
                t("Col"),
                col + 1
            ));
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
    pub fn analysis_status(&self) -> String {
        self.status_text.borrow().clone()
    }

    pub fn set_analysis_status(&self, text: &str) {
        *self.status_text.borrow_mut() = String::from(text);
        fit_text(&self.analysis, text, self.analysis.get_size().0);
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
