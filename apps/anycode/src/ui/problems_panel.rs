use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
#[allow(unused_imports)]
use libanyui_client as ui;

use anyos_std::i18n::{t, tf};

use crate::logic::diagnostics::{Diagnostic, DiagnosticSet, Severity};

const STYLE_BOLD: u32 = 1;

#[derive(Clone, Copy, PartialEq)]
pub enum ProblemFilter {
    All,
    Errors,
    Warnings,
    CurrentFile,
}

#[derive(Clone)]
struct ProblemLocation {
    file_path: String,
    line: u32,
    column: u32,
}

// ════════════════════════════════════════════════════════════════
//  Problems panel — displays compiler errors and warnings
// ════════════════════════════════════════════════════════════════

pub struct ProblemsPanel {
    pub panel: ui::View,
    pub tree: ui::TreeView,
    pub btn_all: ui::Button,
    pub btn_errors: ui::Button,
    pub btn_warnings: ui::Button,
    pub btn_current_file: ui::Button,
    filter: ProblemFilter,
    file_locations: Vec<ProblemLocation>, // indexed by TreeView node id
    current_file: String,
}

impl ProblemsPanel {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.editor_bg);

        // One quiet row of filters. They also show the numbers.
        let header = ui::View::new();
        header.set_dock(ui::DOCK_TOP);
        header.set_size(400, 36);
        header.set_color(tc.editor_bg);
        panel.add(&header);

        let [btn_all, btn_errors, btn_warnings, btn_current_file] =
            [(); 4].map(|_| filter_button(&header));

        // Tree view for diagnostics
        let tree = ui::TreeView::new(400, 200);
        tree.set_dock(ui::DOCK_FILL);
        tree.set_indent_width(16);
        tree.set_row_height(22);
        panel.add(&tree);

        let this = Self {
            panel,
            tree,
            btn_all,
            btn_errors,
            btn_warnings,
            btn_current_file,
            filter: ProblemFilter::All,
            file_locations: Vec::new(),
            current_file: String::new(),
        };
        this.refresh_filter_buttons(0, 0);
        this
    }

    pub fn set_filter(&mut self, filter: ProblemFilter) {
        self.filter = filter;
    }

    pub fn filter(&self) -> ProblemFilter {
        self.filter
    }

    pub fn set_current_file(&mut self, file_path: Option<&str>) {
        self.current_file.clear();
        if let Some(path) = file_path {
            self.current_file.push_str(path);
        }
    }

    /// Update the problems panel from the diagnostic set.
    pub fn update(&mut self, diagnostics: &DiagnosticSet) {
        let tc = ui::theme::colors();
        self.tree.clear();
        self.file_locations.clear();
        self.refresh_filter_buttons(diagnostics.error_count(), diagnostics.warning_count());

        let visible = diagnostics
            .diagnostics
            .iter()
            .any(|d| self.filter_accepts(d.severity, &d.file_path));
        if !visible {
            let text = if diagnostics.diagnostics.is_empty() {
                t("No problems detected")
            } else {
                t("No problems match the current filter")
            };
            let node = self.tree.add_root(text);
            self.tree.set_node_text_color(node, tc.text_secondary);
            self.remember_location(node, "", 0, 0);
            return;
        }

        let globals = diagnostics.global();
        let mut visible_globals: Vec<_> = globals
            .into_iter()
            .filter(|diag| self.filter_accepts(diag.severity, &diag.file_path))
            .collect();
        visible_globals.sort_by(|a, b| {
            severity_rank(a.severity)
                .cmp(&severity_rank(b.severity))
                .then(a.source.cmp(&b.source))
                .then(a.message.cmp(&b.message))
        });
        if !visible_globals.is_empty() {
            let root = self
                .tree
                .add_root(&tf("Build messages ({})", &[&(visible_globals.len())]));
            self.tree.set_node_style(root, STYLE_BOLD);
            self.tree.set_node_text_color(root, tc.text);
            self.remember_location(root, "", 0, 0);
            self.tree.set_expanded(root, true);

            for diag in visible_globals {
                let node = self.tree.add_child(root, &message(diag));
                self.mark(node, diag.severity);
                self.remember_location(node, "", 0, 0);
            }
        }

        let mut file_nodes: Vec<(String, u32)> = Vec::new();
        let mut visible_file_diags: Vec<_> = diagnostics
            .diagnostics
            .iter()
            .filter(|diag| {
                diag.has_location() && self.filter_accepts(diag.severity, &diag.file_path)
            })
            .collect();
        visible_file_diags.sort_by(|a, b| {
            severity_rank(a.severity)
                .cmp(&severity_rank(b.severity))
                .then(a.file_path.cmp(&b.file_path))
                .then(a.line.cmp(&b.line))
                .then(a.column.cmp(&b.column))
                .then(a.source.cmp(&b.source))
                .then(a.message.cmp(&b.message))
        });

        for diag in &visible_file_diags {
            let file_node = match file_nodes.iter().position(|(p, _)| p == &diag.file_path) {
                Some(idx) => file_nodes[idx].1,
                None => {
                    let basename = crate::util::path::basename(&diag.file_path);
                    let file_diag_count = visible_file_diags
                        .iter()
                        .filter(|d| d.file_path == diag.file_path)
                        .count();
                    let label = format!("{} ({})", basename, file_diag_count);
                    let node = self.tree.add_root(&label);
                    self.tree.set_node_style(node, STYLE_BOLD);
                    self.tree.set_node_text_color(node, tc.text);
                    self.remember_location(node, &diag.file_path, 0, 0);
                    self.tree.set_expanded(node, true);
                    file_nodes.push((diag.file_path.clone(), node));
                    node
                }
            };

            // Some compilers only name the line.
            let place = match diag.column {
                0 => tf("Ln {}", &[&diag.line]),
                column => tf("Ln {}, Col {}", &[&diag.line, &column]),
            };
            let node = self
                .tree
                .add_child(file_node, &format!("{}   {}", message(diag), place));
            self.mark(node, diag.severity);
            self.remember_location(node, &diag.file_path, diag.line, diag.column);
        }
    }

    /// Clear all problems.
    pub fn clear(&mut self) {
        self.tree.clear();
        self.file_locations.clear();
        self.refresh_filter_buttons(0, 0);
    }

    /// Get the file path and line for a tree node selection.
    pub fn location_for_node(&self, index: u32) -> Option<(&str, u32, u32)> {
        self.file_locations
            .get(index as usize)
            .filter(|loc| !loc.file_path.is_empty())
            .map(|loc| (loc.file_path.as_str(), loc.line, loc.column))
    }

    fn remember_location(&mut self, node: u32, file_path: &str, line: u32, column: u32) {
        let idx = node as usize;
        while self.file_locations.len() <= idx {
            self.file_locations.push(ProblemLocation {
                file_path: String::new(),
                line: 0,
                column: 0,
            });
        }
        self.file_locations[idx] = ProblemLocation {
            file_path: String::from(file_path),
            line,
            column,
        };
    }

    fn mark(&self, node: u32, severity: Severity) {
        self.tree
            .set_node_text_color(node, ui::theme::colors().text);
        let color = severity.icon_color();
        if let Some(icon) = ui::Icon::system(severity.icon(), ui::IconType::Outline, color, 16) {
            self.tree
                .set_node_icon(node, &icon.pixels, icon.width, icon.height);
        }
    }

    fn filter_accepts(&self, severity: Severity, file_path: &str) -> bool {
        match self.filter {
            ProblemFilter::All => true,
            ProblemFilter::Errors => severity == Severity::Error,
            ProblemFilter::Warnings => severity == Severity::Warning,
            ProblemFilter::CurrentFile => {
                !self.current_file.is_empty()
                    && (file_path == self.current_file
                        || crate::util::path::basename(file_path)
                            == crate::util::path::basename(&self.current_file))
            }
        }
    }

    fn refresh_filter_buttons(&self, errors: usize, warnings: usize) {
        let mut x = 8;
        for (button, filter, text) in [
            (&self.btn_all, ProblemFilter::All, String::from(t("All"))),
            (
                &self.btn_errors,
                ProblemFilter::Errors,
                format!("{} ({})", t("Errors"), errors),
            ),
            (
                &self.btn_warnings,
                ProblemFilter::Warnings,
                format!("{} ({})", t("Warnings"), warnings),
            ),
            (
                &self.btn_current_file,
                ProblemFilter::CurrentFile,
                String::from(t("Current File")),
            ),
        ] {
            let width = ui::measure_text(&text, 0, 12).0 + 24;
            button.set_text(&text);
            button.set_position(x, 6);
            button.set_size(width, 24);
            x += width as i32 + 6;
            mark_filter(button, self.filter == filter);
        }
    }
}

fn message(diag: &Diagnostic) -> String {
    // Every problem has one line in the list.
    let lines: Vec<&str> = diag
        .message
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let text = lines.join(": ");
    match &diag.code {
        Some(code) => format!("{} ({})", text, code),
        None => text,
    }
}

fn filter_button(header: &ui::View) -> ui::Button {
    let button = ui::Button::new("");
    button.set_font_size(12);
    header.add(&button);
    button
}

fn mark_filter(button: &ui::Button, active: bool) {
    let tc = ui::theme::colors();
    button.set_color(if active {
        tc.accent
    } else {
        tc.tab_inactive_bg
    });
    button.set_text_color(if active { 0xFFFFFFFF } else { tc.text });
}

fn severity_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
        Severity::Hint => 3,
    }
}
