//! The side view of the tests: what there is, how it went, what a test said.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{decimal, t, tf};
use libanyui_client as ui;
use ui::Widget;

use super::sidebar;
use crate::logic::coverage::Share;
use crate::logic::file_manager::write_file;
use crate::logic::source_control::show_difference;
use crate::logic::test_list::{Case, Kind, Place, State};
use crate::logic::testing::{self, How, Testing};
use crate::util::path;

const ICON: u32 = 16;
/// Output arrives in many small parts.
const PAUSE: u32 = 120;

#[derive(Clone, PartialEq)]
enum Row {
    /// Holds others, given by their places in the list of tests.
    Folder(Vec<Place>),
    Test(Place),
    Coverage,
    File(String),
}

pub struct TestingPanel {
    pub panel: ui::View,
    run: ui::PlainButton,
    again: ui::PlainButton,
    coverage: ui::PlainButton,
    stop: ui::PlainButton,
    refresh: ui::PlainButton,
    summary: ui::Label,
    filter: ui::SearchField,
    tree: ui::TreeView,
    split: ui::SplitView,
    empty: ui::Label,
    detail: ui::View,
    name: ui::Label,
    result: ui::Label,
    message: ui::TextArea,
    run_one: ui::PlainButton,
    debug_one: ui::PlainButton,
    source: ui::PlainButton,
    compare: ui::PlainButton,
    /// For groups and for tests, then the same without coverage.
    menus: [ui::ContextMenu; 4],
    rows: Vec<Row>,
    /// What every row shows now.
    drawn: Vec<State>,
    /// The tests and texts that the rows were made from.
    made_from: Vec<String>,
    said: String,
    filling: bool,
    timer: u32,
}

fn this() -> &'static mut TestingPanel {
    &mut crate::app().testing_panel
}

fn picture(state: State) -> (&'static str, u32) {
    let tc = ui::theme::colors();
    match state {
        State::New => ("circle", tc.text_secondary),
        State::Skipped => ("circle-minus", tc.text_secondary),
        State::Passed => ("circle-check", tc.success),
        State::Failed => ("circle-x", tc.destructive),
        State::Waiting => ("clock", tc.text_secondary),
        State::Running => ("loader", tc.accent),
    }
}

fn word(state: State) -> &'static str {
    match state {
        State::New => t("Not run yet"),
        State::Skipped => t("Skipped"),
        State::Passed => t("Passed"),
        State::Failed => t("Failed"),
        State::Waiting => t("Waiting"),
        State::Running => t("Running"),
    }
}

fn strip(dock: u32, height: u32) -> ui::View {
    let view = ui::View::new();
    view.set_dock(dock);
    view.set_size(200, height);
    view.set_color(ui::theme::colors().sidebar_bg);
    view
}

fn tool(parent: &ui::View, icon: &str, color: u32, tip: &str) -> ui::PlainButton {
    let button = ui::PlainButton::new("");
    button.set_dock(ui::DOCK_RIGHT);
    button.set_size(28, 28);
    button.set_margin(0, 6, 4, 6);
    button.set_system_icon(icon, ui::IconType::Outline, color, ICON);
    button.set_tooltip(tip);
    parent.add(&button);
    button
}

impl TestingPanel {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let panel = strip(ui::DOCK_FILL, 400);
        let header = strip(ui::DOCK_TOP, 40);
        panel.add(&header);
        // The first one added is the rightmost.
        let refresh = tool(&header, "refresh", tc.text, t("Look for tests again"));
        let stop = tool(&header, "player-stop", tc.text, t("Stop"));
        let coverage = tool(&header, "chart-bar", tc.text, t("Run all with coverage"));
        let again = tool(&header, "repeat", tc.text, t("Run failed tests"));
        let run = tool(&header, "player-play", tc.text, t("Run all tests"));
        let title = super::title(t("Tests"));
        title.set_dock(ui::DOCK_FILL);
        header.add(&title);

        let filter = ui::SearchField::new();
        filter.set_dock(ui::DOCK_TOP);
        filter.set_size(200, 30);
        filter.set_margin(10, 2, 10, 4);
        filter.set_placeholder(t("Filter tests..."));
        panel.add(&filter);
        let summary = ui::Label::new("");
        summary.set_dock(ui::DOCK_TOP);
        summary.set_size(200, 20);
        summary.set_margin(12, 2, 8, 2);
        summary.set_font_size(11);
        summary.set_text_color(tc.text_secondary);
        panel.add(&summary);

        let empty = ui::Label::new("");
        empty.set_dock(ui::DOCK_TOP);
        empty.set_size(200, 60);
        empty.set_margin(12, 6, 12, 0);
        empty.set_font_size(12);
        empty.set_text_color(tc.text_secondary);
        empty.set_visible(false);
        panel.add(&empty);

        let split = ui::SplitView::new();
        split.set_dock(ui::DOCK_FILL);
        split.set_orientation(ui::ORIENTATION_VERTICAL);
        split.set_split_ratio(65);
        split.set_min_split(25);
        split.set_max_split(85);
        panel.add(&split);
        let upper = strip(ui::DOCK_FILL, 300);
        split.add(&upper);
        let tree = ui::TreeView::new(200, 300);
        tree.set_dock(ui::DOCK_FILL);
        tree.set_color(tc.sidebar_bg);
        tree.set_indent_width(14);
        tree.set_row_height(24);
        upper.add(&tree);

        let detail = strip(ui::DOCK_FILL, 160);
        split.add(&detail);
        let head = strip(ui::DOCK_TOP, 32);
        detail.add(&head);
        let source = tool(&head, "file-arrow-right", tc.text_secondary, t("Go to source"));
        let debug_one = tool(&head, "bug", tc.text_secondary, t("Debug this test"));
        let run_one = tool(&head, "player-play", tc.text_secondary, t("Run this test"));
        let compare = tool(&head, "file-diff", tc.text_secondary, t("Compare Values"));
        compare.set_visible(false);
        let name = ui::Label::new(t("No test selected"));
        name.set_dock(ui::DOCK_FILL);
        name.set_margin(12, 8, 4, 0);
        name.set_font_size(12);
        name.set_text_color(tc.text);
        head.add(&name);
        let result = ui::Label::new("");
        result.set_dock(ui::DOCK_TOP);
        result.set_size(200, 18);
        result.set_margin(12, 0, 8, 4);
        result.set_font_size(11);
        result.set_text_color(tc.text_secondary);
        detail.add(&result);
        let message = ui::TextArea::new();
        message.set_dock(ui::DOCK_FILL);
        message.set_margin(8, 0, 8, 8);
        message.set_read_only(true);
        message.set_font(4);
        message.set_font_size(12);
        message.set_visible(false);
        detail.add(&message);

        let items = [t("Run"), t("Debug"), t("Run with Coverage"), t("Go to Source")];
        let menus = [ui::ContextMenu::new(&[items[0], items[2]].join("|")), ui::ContextMenu::new(&items.join("|")),
            ui::ContextMenu::new(items[0]), ui::ContextMenu::new(&[items[0], items[1], items[3]].join("|"))];
        for menu in &menus {
            panel.add(menu);
        }

        Self {
            panel,
            run,
            again,
            coverage,
            stop,
            refresh,
            summary,
            filter,
            tree,
            split,
            empty,
            detail,
            name,
            result,
            message,
            run_one,
            debug_one,
            source,
            compare,
            menus,
            rows: Vec::new(),
            drawn: Vec::new(),
            made_from: Vec::new(),
            said: String::new(),
            filling: false,
            timer: 0,
        }
    }

    pub fn wire(&self) {
        self.run.on_click(|_| testing::run_all(How::Run));
        self.again.on_click(|_| testing::run_failed());
        self.coverage.on_click(|_| testing::run_all(How::Coverage));
        self.stop.on_click(|_| crate::logic::commands::stop());
        self.refresh.on_click(|_| testing::look_again());
        self.filter.on_text_changed(|_| this().draw());
        self.run_one.on_click(|_| this().act(How::Run));
        self.debug_one.on_click(|_| this().act(How::Debug));
        self.source.on_click(|_| this().open());
        self.compare.on_click(|_| this().compare());
        self.tree.on_selection_changed(|_| {
            if !this().filling {
                this().show_chosen();
                if let Some(Row::File(_)) = this().chosen() {
                    this().open();
                }
            }
        });
        self.tree.on_enter(|_| this().open());
        self.tree.on_context_menu(|_| {
            let s = this();
            if s.tree.hovered() != u32::MAX {
                s.tree.set_selected(s.tree.hovered());
                s.show_chosen();
            }
        });
        self.menus[0].on_item_click(|e| this().act(if e.index == 0 { How::Run } else { How::Coverage }));
        self.menus[1].on_item_click(|e| match e.index {
            0 => this().act(How::Run),
            1 => this().act(How::Debug),
            2 => this().act(How::Coverage),
            _ => this().open(),
        });
        self.menus[2].on_item_click(|_| this().act(How::Run));
        self.menus[3].on_item_click(|e| match e.index {
            0 => this().act(How::Run),
            1 => this().act(How::Debug),
            _ => this().open(),
        });
    }

    fn chosen(&self) -> Option<Row> {
        self.rows.get(self.tree.selected() as usize).cloned()
    }

    fn act(&self, how: How) {
        match self.chosen() {
            Some(Row::Test(at)) => testing::run(alloc::vec![at], how),
            Some(Row::Folder(all)) => testing::run(all, how),
            _ => {}
        }
    }

    fn open(&self) {
        match self.chosen() {
            Some(Row::Test(at)) => testing::open(at, true),
            Some(Row::File(file)) => crate::logic::commands::open_file(&file),
            _ => {}
        }
    }

    /// Shows the two values of a failed check side by side.
    fn compare(&self) {
        let s = crate::app();
        let Some(Row::Test(at)) = self.chosen() else { return };
        let Some(values) = s.testing.tests.case(at).and_then(|c| c.compared()) else { return };
        let labels = if values.expected { ["Expected", "Actual"] } else { ["Left", "Right"] };
        let Some(folder) = crate::logic::temp_folder::ask() else { return };
        let files = labels.map(|l| format!("{folder}/{l}.txt"));
        if write_file(&files[0], values.left.as_bytes()) && write_file(&files[1], values.right.as_bytes()) {
            show_difference(&files[0], &files[1], labels.map(t));
        }
    }

    /// Shows the state soon. Many changes are drawn at once.
    pub fn update(&mut self, _: &Testing) {
        if self.timer == 0 {
            self.timer = ui::set_timer(PAUSE, || {
                let s = this();
                ui::kill_timer(core::mem::take(&mut s.timer));
                s.draw();
            });
        }
    }

    fn draw(&mut self) {
        let s = crate::app();
        let testing = &s.testing;
        let tc = ui::theme::colors();
        let running = testing.running();
        let count = |state| testing.tests.count(state);
        let total = testing.tests.count_all();
        let (passed, failed, skipped) = (count(State::Passed), count(State::Failed), count(State::Skipped));
        let possible = testing::possible();

        self.run.set_enabled(possible && !running);
        self.again.set_enabled(failed > 0 && !running);
        self.coverage.set_enabled(possible && !running && testing::can_cover());
        self.stop.set_enabled(running);
        self.refresh.set_enabled(!running);

        let mut parts: Vec<String> = Vec::new();
        if running {
            let left = count(State::Waiting) + count(State::Running);
            parts.push(tf("{} left", &[&left]));
        }
        for (number, text) in [(passed, "{} passed"), (failed, "{} failed"), (skipped, "{} skipped")] {
            if number > 0 {
                parts.push(tf(text, &[&number]));
            }
        }
        if parts.is_empty() && total > 0 {
            parts.push(if total == 1 { String::from(t("One test")) } else { tf("{} tests", &[&total]) });
        }
        self.summary.set_text(&parts.join("  ·  "));
        self.summary.set_mark(if failed > 0 { ui::Mark::Error } else { ui::Mark::None });

        let something = total > 0 || testing.coverage.is_some();
        self.split.set_visible(something);
        self.summary.set_visible(something);
        self.filter.set_visible(something);
        self.empty.set_visible(!something);
        if !something {
            self.empty.set_text(&super::notice::wrap(
                match &s.current_project {
                    None => t("Open a project to see its tests."),
                    Some(_) if running => t("The project is being built."),
                    Some(p) if p.project_type == crate::logic::project::ProjectType::CMake => t("Build the project or run all tests to find them."),
                    Some(_) => t("There are no tests here yet. Extensions can add tests for more languages."),
                },
                210,
                12,
                4,
            ).join("\n"));
        }

        let mut typed = [0u8; 256];
        let length = (self.filter.get_text(&mut typed) as usize).min(typed.len());
        let wanted = String::from_utf8_lossy(&typed[..length]).trim().to_lowercase();
        // The rows change only with the tests, the filter and the coverage.
        let mut from: Vec<String> = alloc::vec![wanted.clone()];
        for group in &testing.tests.groups {
            from.push(group.title.clone());
            from.extend(group.cases.iter().map(Case::name));
        }
        if let Some(coverage) = &testing.coverage {
            from.extend(testing::covered(coverage).iter().map(|(f, share)| format!("{f} {}", share.percent())));
        }
        if from != self.made_from {
            self.made_from = from;
            self.fill(testing, &wanted);
        }
        for at in 0..self.rows.len() {
            let state = match &self.rows[at] {
                Row::Test(place) => testing.tests.state(*place),
                // Folders show the most important state in them.
                Row::Folder(all) => all.iter().filter_map(|p| testing.tests.case(*p)).map(|c| c.state).max().unwrap_or(State::New),
                _ => continue,
            };
            if self.drawn[at] != state {
                self.drawn[at] = state;
                let (name, color) = picture(state);
                self.icon(at as u32, name, color);
            }
        }
        self.show_chosen();
    }

    fn icon(&self, node: u32, name: &str, color: u32) {
        if let Some(icon) = ui::Icon::system(name, ui::IconType::Outline, color, ICON) {
            self.tree.set_node_icon(node, &icon.pixels, icon.width, icon.height);
        }
    }

    fn add(&mut self, parent: Option<u32>, text: &str, row: Row) -> u32 {
        let node = match parent {
            Some(parent) => self.tree.add_child(parent, text),
            None => self.tree.add_root(text),
        };
        let menus = if testing::can_cover() { &self.menus[..2] } else { &self.menus[2..] };
        match &row {
            Row::Folder(_) => self.tree.set_node_menu(node, &menus[0]),
            Row::Test(_) => self.tree.set_node_menu(node, &menus[1]),
            _ => {}
        }
        if matches!(row, Row::Folder(_) | Row::Test(_)) {
            let (name, color) = picture(State::New);
            self.icon(node, name, color);
        }
        self.rows.push(row);
        self.drawn.push(State::New);
        node
    }

    fn fill(&mut self, testing: &Testing, wanted: &str) {
        let tc = ui::theme::colors();
        // Rows of the same kind and place keep whether they are open.
        let label = |rows: &[Row], at: usize| match &rows[at] {
            Row::Folder(all) => all.first().map(|p| (p.0, p.1, all.len())),
            Row::Coverage => Some((usize::MAX, 0, 0)),
            _ => None,
        };
        let closed: Vec<_> = (0..self.rows.len()).filter(|i| !self.tree.is_expanded(*i as u32)).filter_map(|i| label(&self.rows, i)).collect();
        let before = self.chosen();
        let scroll = self.tree.scroll();
        self.filling = true;
        self.tree.clear();
        self.rows.clear();
        self.drawn.clear();
        for (g, group) in testing.tests.groups.iter().enumerate() {
            let fits = |case: &Case| wanted.is_empty() || case.name().to_lowercase().contains(wanted) || group.title.to_lowercase().contains(wanted);
            let shown: Vec<usize> = (0..group.cases.len()).filter(|c| fits(&group.cases[*c])).collect();
            if shown.is_empty() {
                continue;
            }
            let places = |cases: &mut dyn Iterator<Item = usize>| Row::Folder(cases.map(|c| (g, c)).collect());
            let root = self.add(None, &group.title, places(&mut shown.iter().copied()));
            // The open folders above the next test.
            let mut above: Vec<(String, u32)> = Vec::new();
            for c in &shown {
                let case = &group.cases[*c];
                let Some((name, folders)) = case.path.split_last() else { continue };
                let same = above.iter().zip(folders).take_while(|(a, b)| a.0 == **b).count();
                above.truncate(same);
                for depth in same..folders.len() {
                    let parent = above.last().map_or(root, |a| a.1);
                    let inside = |c: &usize| group.cases[*c].path.len() > depth + 1 && group.cases[*c].path[..=depth] == folders[..=depth];
                    let row = places(&mut shown.iter().copied().filter(|c| inside(c)));
                    let node = self.add(Some(parent), &folders[depth], row);
                    above.push((folders[depth].clone(), node));
                }
                let parent = above.last().map_or(root, |a| a.1);
                let node = self.add(Some(parent), name, Row::Test((g, *c)));
                // These tests can hold others.
                if matches!(group.kind, Kind::Extension(_) | Kind::Go { .. } | Kind::Java { .. }) {
                    above.push((name.clone(), node));
                }
            }
        }
        if let Some(coverage) = testing.coverage.as_ref().filter(|c| !c.files.is_empty()) {
            let root = self.add(None, &tf("Coverage   {} %", &[&coverage.share().percent()]), Row::Coverage);
            self.icon(root, "chart-bar", tc.accent);
            let base = crate::app().current_project.as_ref().map_or(String::new(), |p| format!("{}/", p.root));
            for (file, share) in testing::covered(coverage) {
                let name = file.strip_prefix(&base).unwrap_or(file);
                if !wanted.is_empty() && !name.to_lowercase().contains(wanted) {
                    continue;
                }
                let node = self.add(Some(root), &format!("{name}   {} %", share.percent()), Row::File(file.into()));
                let (glyph, tint) = sidebar::file_symbol(path::basename(file)).unwrap_or(("file", tc.text_secondary));
                self.icon(node, glyph, tint);
            }
        }
        for at in 0..self.rows.len() {
            let folder = label(&self.rows, at);
            self.tree.set_expanded(at as u32, folder.is_none() || !closed.contains(&folder.unwrap_or_default()));
        }
        if let Some(at) = before.and_then(|b| self.rows.iter().position(|r| *r == b)) {
            self.tree.set_selected(at as u32);
        }
        self.tree.set_scroll(scroll);
        self.filling = false;
    }

    /// Breaks lines at the width of the field, which does not do that.
    fn folded(&self, text: &str) -> String {
        const EDGES: u32 = 44;
        let letter = ui::measure_text("0", 4, 12).0.max(1);
        let most = (self.detail.get_size().0.saturating_sub(EDGES) / letter).max(16) as usize;
        let mut out = String::new();
        for line in text.lines() {
            let mut rest = line;
            while let Some((end, _)) = rest.char_indices().nth(most) {
                // At a space if there is one in the second half.
                let at = rest[..end].rfind(' ').filter(|n| *n > end / 2).map_or(end, |n| n + 1);
                out.push_str(rest[..at].trim_end());
                out.push('\n');
                rest = &rest[at..];
            }
            out.push_str(rest);
            out.push('\n');
        }
        out.truncate(out.trim_end().len());
        out
    }

    fn show_chosen(&mut self) {
        let testing = &crate::app().testing;
        let chosen = self.chosen();
        let case = match &chosen {
            Some(Row::Test(at)) => testing.tests.case(*at),
            _ => None,
        };
        let some = matches!(&chosen, Some(Row::Test(_) | Row::Folder(_)));
        self.run_one.set_enabled(some && !testing.running());
        self.debug_one.set_enabled(case.is_some() && !testing.running());
        self.compare.set_visible(case.is_some_and(|c| c.compared().is_some()));
        self.source.set_enabled(case.is_some_and(|c| c.line > 0 || c.failed_at.is_some()));
        let (name, result, message) = match (case, &chosen) {
            (Some(case), _) => {
                let state = match &chosen {
                    Some(Row::Test(at)) => testing.tests.state(*at),
                    _ => case.state,
                };
                let mut result = String::from(word(state));
                if let Some(millis) = case.millis.filter(|_| matches!(case.state, State::Passed | State::Failed)) {
                    result.push_str(&match millis {
                        0..=999 => format!("  ·  {millis} ms"),
                        _ => format!("  ·  {} s", decimal(millis as u64 / 100)),
                    });
                }
                if let Some((file, line)) = &case.failed_at {
                    result.push_str(&format!("  ·  {}:{line}", path::basename(file)));
                }
                (case.path.last().cloned().unwrap_or_default(), result, self.folded(&case.message))
            }
            (None, Some(Row::Folder(all))) => {
                let count = if all.len() == 1 { String::from(t("One test")) } else { tf("{} tests", &[&all.len()]) };
                (count, String::new(), String::new())
            }
            (None, Some(Row::File(file))) => {
                let share = testing.coverage.as_ref().and_then(|c| c.files.get(file)).map(Share::of);
                let share = share.map_or(String::new(), |s| tf("{} of {} lines reached", &[&s.reached, &s.all]));
                (String::from(path::basename(file)), share, String::new())
            }
            _ => (String::from(t("No test selected")), String::new(), String::new()),
        };
        self.name.set_text(&name);
        self.result.set_text(&result);
        self.result.set_mark(if case.is_some_and(|c| c.state == State::Failed) { ui::Mark::Error } else { ui::Mark::None });
        if self.said != message {
            self.message.set_text(&message);
            // The reason comes first.
            self.message.set_cursor(0);
            self.message.set_visible(!message.is_empty());
            self.said = message;
        }
        self.detail.set_visible(true);
    }
}
