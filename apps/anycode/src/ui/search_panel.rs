use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use libanyui_client as ui;

use crate::logic::search::SearchResult;

const STYLE_BOLD: u32 = 1;

// ════════════════════════════════════════════════════════════════
//  Search panel — project-wide search with results tree
// ════════════════════════════════════════════════════════════════

pub struct SearchPanel {
    pub panel: ui::View,
    pub search_field: ui::TextField,
    pub replace_field: ui::TextField,
    pub btn_search: ui::PlainButton,
    pub btn_replace_all: ui::PlainButton,
    pub btn_case: ui::PlainButton,
    pub btn_word: ui::PlainButton,
    pub btn_pattern: ui::PlainButton,
    pub results_tree: ui::TreeView,
    status_label: ui::Label,
    flags: Cell<u32>,
    /// File, line and column of each row in the tree. Files have no line.
    rows: Vec<(String, Option<(u32, u32)>)>,
}

impl SearchPanel {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let t = anyos_std::i18n::t;
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.sidebar_bg);

        let header = ui::Label::new(t("SEARCH"));
        header.set_dock(ui::DOCK_TOP);
        header.set_size(200, 20);
        header.set_font_size(11);
        header.set_text_color(tc.text_secondary);
        header.set_margin(12, 8, 0, 4);
        panel.add(&header);

        let field = |hint: &str| {
            let field = ui::TextField::new();
            field.set_dock(ui::DOCK_TOP);
            field.set_size(200, 30);
            field.set_margin(10, 2, 10, 4);
            field.set_placeholder(hint);
            field.set_font_size(13);
            panel.add(&field);
            field
        };
        let search_field = field(t("Find in files"));
        let replace_field = field(t("Replace with"));

        // Options on the left, actions on the right
        let bar = ui::View::new();
        bar.set_dock(ui::DOCK_TOP);
        bar.set_size(200, 30);
        bar.set_margin(10, 0, 10, 2);
        bar.set_color(tc.sidebar_bg);
        panel.add(&bar);
        let button = |dock: u32, icon: &str, tip: &str| {
            let button = ui::PlainButton::new("");
            button.set_dock(dock);
            button.set_size(30, 28);
            button.set_system_icon(icon, ui::IconType::Outline, tc.text, 18);
            button.set_tooltip(tip);
            bar.add(&button);
            button
        };
        let btn_case = button(ui::DOCK_LEFT, "letter-case", t("Match case"));
        let btn_word = button(ui::DOCK_LEFT, "abc", t("Whole words"));
        let btn_pattern = button(ui::DOCK_LEFT, "regex", t("Regular expression"));
        let btn_replace_all = button(ui::DOCK_RIGHT, "replace", t("Replace in Files"));
        let btn_search = button(ui::DOCK_RIGHT, "search", t("Search"));

        let status_label = ui::Label::new("");
        status_label.set_dock(ui::DOCK_TOP);
        status_label.set_size(200, 18);
        status_label.set_font_size(12);
        status_label.set_text_color(tc.text_secondary);
        status_label.set_margin(12, 2, 8, 4);
        panel.add(&status_label);

        let results_tree = ui::TreeView::new(200, 300);
        results_tree.set_color(tc.sidebar_bg);
        results_tree.set_dock(ui::DOCK_FILL);
        results_tree.set_indent_width(14);
        results_tree.set_row_height(24);
        panel.add(&results_tree);

        let new = Self {
            panel,
            search_field,
            replace_field,
            btn_search,
            btn_replace_all,
            btn_case,
            btn_word,
            btn_pattern,
            results_tree,
            status_label,
            flags: Cell::new(0),
            rows: Vec::new(),
        };
        new.toggle(0);
        new.allow_replacing(false);
        new
    }

    /// `FIND_CASE`, `FIND_WORD` and `FIND_PATTERN` of the shared editor.
    pub fn flags(&self) -> u32 {
        self.flags.get()
    }

    /// Options that are switched on are coloured.
    pub fn toggle(&self, flag: u32) {
        self.flags.set(self.flags.get() ^ flag);
        let tc = ui::theme::colors();
        for (button, icon, flag) in [
            (&self.btn_case, "letter-case", ui::FIND_CASE),
            (&self.btn_word, "abc", ui::FIND_WORD),
            (&self.btn_pattern, "regex", ui::FIND_PATTERN),
        ] {
            let color = if self.flags.get() & flag != 0 { tc.accent } else { tc.text_secondary };
            button.set_system_icon(icon, ui::IconType::Outline, color, 18);
        }
    }

    pub fn allow_replacing(&self, on: bool) {
        self.btn_replace_all.set_enabled(on);
    }

    pub fn set_status(&self, text: &str) {
        self.status_label.set_text(text);
    }

    /// Shows the lines below their files.
    pub fn show_results(&mut self, results: &[SearchResult], status: &str) {
        let tc = ui::theme::colors();
        self.clear();
        self.set_status(status);
        let icon = ui::Icon::system("file", ui::IconType::Outline, tc.text_secondary, 16);
        for file in results.chunk_by(|a, b| a.file_path == b.file_path) {
            let path = &file[0].file_path;
            let node = self.results_tree.add_root(&format!("{} ({})", crate::util::path::basename(path), file.len()));
            self.results_tree.set_node_style(node, STYLE_BOLD);
            self.results_tree.set_node_text_color(node, tc.text);
            if let Some(icon) = &icon {
                self.results_tree.set_node_icon(node, &icon.pixels, icon.width, icon.height);
            }
            self.rows.push((path.clone(), None));
            for result in file {
                let line = self.results_tree.add_child(node, &format!("{}  {}", result.line_number, result.line_text.trim_end()));
                self.results_tree.set_node_text_color(line, tc.text_secondary);
                self.rows.push((path.clone(), Some((result.line_number - 1, result.column))));
            }
            self.results_tree.set_expanded(node, true);
        }
    }

    /// Clear all search results.
    pub fn clear(&mut self) {
        self.results_tree.clear();
        self.rows.clear();
        self.set_status("");
    }

    /// File, line and column of a match. None for the row of a file.
    pub fn place_of(&self, node: u32) -> Option<(String, u32, u32)> {
        let (file, place) = self.rows.get(node as usize)?;
        place.map(|(line, column)| (file.clone(), line, column))
    }

    /// Get the search query text.
    pub fn get_query(&self) -> String {
        let mut buf = [0u8; 256];
        let len = self.search_field.get_text(&mut buf);
        if len == 0 {
            return String::new();
        }
        match core::str::from_utf8(&buf[..len as usize]) {
            Ok(s) => String::from(s),
            Err(_) => String::new(),
        }
    }

    /// Get the replace text.
    pub fn get_replace_text(&self) -> String {
        let mut buf = [0u8; 256];
        let len = self.replace_field.get_text(&mut buf);
        if len == 0 {
            return String::new();
        }
        match core::str::from_utf8(&buf[..len as usize]) {
            Ok(s) => String::from(s),
            Err(_) => String::new(),
        }
    }
}
