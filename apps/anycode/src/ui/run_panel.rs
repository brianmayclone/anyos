use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use libanyui_client as ui;
use ui::IconType;

use crate::logic::profile::short_name;
use crate::logic::debugging::Debugging;
use crate::logic::gdb::{Outcome, State, Variable};
use crate::logic::tasks::{TaskCategory, TaskManager};
use crate::logic::test_explorer::{TestExplorerState, TestStatus};
use crate::util::path;

const STYLE_BOLD: u32 = 1;

// ════════════════════════════════════════════════════════════════
//  Run panel — shows available tasks and run configurations
// ════════════════════════════════════════════════════════════════

pub struct RunPanel {
    pub panel: ui::View,
    pub tree: ui::TreeView,
    pub btn_run: ui::PlainButton,
    pub btn_debug: ui::PlainButton,
    pub btn_build: ui::PlainButton,
    pub btn_test: ui::PlainButton,
    pub btn_stop: ui::PlainButton,
    pub btn_configure: ui::LinkLabel,
    pub run_config_label: ui::Label,
    pub run_command_label: ui::Label,
    pub toolchain_label: ui::Label,
    /// Shown while nothing is debugged.
    idle: ui::View,
    /// Shown for a debug session.
    session: ui::View,
    debug_status_label: ui::Label,
    pub debug_tree: ui::TreeView,
    pub watch_input: ui::TextField,
    pub btn_target: ui::LinkLabel,
    pub breakpoints: ui::TreeView,
    breakpoints_view: ui::View,
    pub nodes: Vec<Node>,
    /// Set once the panel is wired.
    pub menus: Option<DebugMenus>,
    /// Which rows were open when the user last changed that.
    opened: Vec<bool>,
    collapsed: Vec<Section>,
    pub test_status_label: ui::Label,
    pub test_tree: ui::TreeView,
    task_indices: Vec<Option<usize>>, // maps tree node → task index
}

/// Context menus of the rows in the debug tree.
pub struct DebugMenus {
    pub variable: ui::ContextMenu,
    pub watch: ui::ContextMenu,
    pub place: ui::ContextMenu,
    pub breakpoint: ui::ContextMenu,
    pub breakpoints: ui::ContextMenu,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Section {
    Variables,
    Watch,
    Stack,
    Threads,
    Breakpoints,
}

/// What a row of the debug tree stands for.
#[derive(Clone, PartialEq, Debug)]
pub enum Node {
    Section(Section),
    Variable { path: String, name: String, value: String },
    Watch { path: String, name: String, value: String },
    Frame(u32),
    Thread(u32),
    Breakpoint(usize),
    Text,
}

impl RunPanel {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let outer = ui::View::new();
        outer.set_dock(ui::DOCK_FILL);
        outer.set_color(tc.sidebar_bg);

        let t = anyos_std::i18n::t;

        let header = ui::Label::new(t("RUN AND DEBUG"));
        header.set_dock(ui::DOCK_TOP);
        header.set_size(200, 24);
        header.set_font_size(11);
        header.set_text_color(tc.text_secondary);
        header.set_margin(10, 8, 0, 2);
        outer.add(&header);

        let session = ui::View::new();
        session.set_dock(ui::DOCK_FILL);
        session.set_color(tc.sidebar_bg);
        session.set_visible(false);
        outer.add(&session);
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.sidebar_bg);
        outer.add(&panel);

        let active_heading = section_label(t("ACTIVE TARGET"));
        panel.add(&active_heading);

        let run_config_label = ui::Label::new(t("Select a run target"));
        run_config_label.set_dock(ui::DOCK_TOP);
        run_config_label.set_size(200, 22);
        run_config_label.set_font_size(13);
        run_config_label.set_text_color(tc.text);
        run_config_label.set_margin(10, 2, 8, 0);
        panel.add(&run_config_label);

        let run_command_label = ui::Label::new("");
        run_command_label.set_dock(ui::DOCK_TOP);
        run_command_label.set_size(200, 22);
        run_command_label.set_font_size(10);
        run_command_label.set_text_color(tc.text_secondary);
        run_command_label.set_margin(10, 0, 8, 2);
        panel.add(&run_command_label);

        let toolchain_label = ui::Label::new(t("Toolchain: not configured"));
        toolchain_label.set_dock(ui::DOCK_TOP);
        toolchain_label.set_size(200, 18);
        toolchain_label.set_font_size(10);
        toolchain_label.set_text_color(tc.text_secondary);
        toolchain_label.set_margin(10, 0, 8, 4);
        panel.add(&toolchain_label);

        let configure_bar = ui::FlowPanel::new();
        configure_bar.set_dock(ui::DOCK_TOP);
        configure_bar.set_size(200, 54);
        configure_bar.set_color(tc.sidebar_bg);
        configure_bar.set_padding(6, 0, 6, 0);
        panel.add(&configure_bar);

        let btn_configure = ui::LinkLabel::new(t("Configure Toolchain..."));
        btn_configure.set_size(168, 24);
        btn_configure.set_font_size(11);
        configure_bar.add(&btn_configure);
        let btn_target = ui::LinkLabel::new(t("Program and Arguments..."));
        btn_target.set_size(200, 24);
        btn_target.set_font_size(11);
        configure_bar.add(&btn_target);

        let action_heading = section_label(t("STARTUP ACTIONS"));
        panel.add(&action_heading);

        let btn_bar = ui::FlowPanel::new();
        btn_bar.set_dock(ui::DOCK_TOP);
        btn_bar.set_size(200, 34);
        btn_bar.set_color(tc.sidebar_bg);
        btn_bar.set_padding(6, 0, 6, 0);
        panel.add(&btn_bar);

        let btn_run = action_button(
            "player-play",
            t("Run"),
            tc.success,
            68,
            t("Run selected target"),
        );
        btn_bar.add(&btn_run);

        let btn_debug = action_button("bug", t("Debug"), tc.warning, 78, t("Start debugging"));
        btn_bar.add(&btn_debug);

        let btn_build = plain_icon_button("hammer", tc.accent, t("Build selected target"));
        btn_build.set_tooltip(t("Build selected target"));
        btn_bar.add(&btn_build);

        let btn_test = plain_icon_button("flask-2", tc.warning, t("Run tests"));
        btn_test.set_tooltip(t("Run tests"));
        btn_bar.add(&btn_test);

        let btn_stop = plain_icon_button("player-stop", tc.destructive, t("Stop current process"));
        btn_stop.set_tooltip(t("Stop current process"));
        btn_bar.add(&btn_stop);

        // ── Debug session ──
        let debug_status_label = ui::Label::new("");
        debug_status_label.set_dock(ui::DOCK_TOP);
        debug_status_label.set_size(200, 24);
        debug_status_label.set_font_size(13);
        debug_status_label.set_margin(10, 4, 8, 4);
        session.add(&debug_status_label);
        let watch_input = ui::TextField::new();
        watch_input.set_dock(ui::DOCK_BOTTOM);
        watch_input.set_size(200, 30);
        watch_input.set_margin(8, 6, 8, 8);
        watch_input.set_placeholder(t("Add expression to watch"));
        session.add(&watch_input);
        let debug_tree = ui::TreeView::new(200, 320);
        debug_tree.set_dock(ui::DOCK_FILL);
        debug_tree.set_indent_width(14);
        debug_tree.set_row_height(22);
        session.add(&debug_tree);

        // Breakpoints stay visible without a session, once there are any.
        let breakpoints_view = ui::View::new();
        breakpoints_view.set_dock(ui::DOCK_BOTTOM);
        breakpoints_view.set_size(200, 130);
        breakpoints_view.set_color(tc.sidebar_bg);
        breakpoints_view.set_visible(false);
        breakpoints_view.add(&section_label(t("BREAKPOINTS")));
        let breakpoints = ui::TreeView::new(200, 100);
        breakpoints.set_dock(ui::DOCK_FILL);
        breakpoints.set_indent_width(8);
        breakpoints.set_row_height(22);
        breakpoints_view.add(&breakpoints);
        panel.add(&breakpoints_view);

        let lower_split = ui::SplitView::new();
        lower_split.set_dock(ui::DOCK_FILL);
        lower_split.set_orientation(ui::ORIENTATION_VERTICAL);
        lower_split.set_split_ratio(50);
        lower_split.set_min_split(25);
        lower_split.set_max_split(75);
        panel.add(&lower_split);

        let test_section = ui::View::new();
        test_section.set_color(tc.sidebar_bg);
        lower_split.add(&test_section);

        let test_heading = section_label(t("TEST EXPLORER"));
        test_section.add(&test_heading);

        let test_status_label = ui::Label::new(t("No tests discovered"));
        test_status_label.set_dock(ui::DOCK_TOP);
        test_status_label.set_size(200, 20);
        test_status_label.set_font_size(11);
        test_status_label.set_text_color(tc.text_secondary);
        test_status_label.set_margin(10, 0, 8, 2);
        test_section.add(&test_status_label);

        let test_tree = ui::TreeView::new(200, 220);
        test_tree.set_dock(ui::DOCK_FILL);
        test_tree.set_indent_width(16);
        test_tree.set_row_height(19);
        test_section.add(&test_tree);

        let task_section = ui::View::new();
        task_section.set_color(tc.sidebar_bg);
        lower_split.add(&task_section);

        let task_heading = section_label(t("TASKS"));
        task_section.add(&task_heading);

        // Tasks tree
        let tree = ui::TreeView::new(200, 300);
        tree.set_dock(ui::DOCK_FILL);
        tree.set_indent_width(16);
        tree.set_row_height(22);
        task_section.add(&tree);

        Self {
            panel: outer,
            idle: panel,
            session,
            tree,
            btn_run,
            btn_debug,
            btn_build,
            btn_test,
            btn_stop,
            btn_configure,
            run_config_label,
            run_command_label,
            toolchain_label,
            debug_status_label,
            debug_tree,
            watch_input,
            btn_target,
            breakpoints,
            breakpoints_view,
            nodes: Vec::new(),
            menus: None,
            opened: Vec::new(),
            collapsed: Vec::new(),
            test_status_label,
            test_tree,
            task_indices: Vec::new(),
        }
    }

    /// Update the task tree from the task manager.
    pub fn update(&mut self, task_mgr: &TaskManager) {
        let tc = ui::theme::colors();
        let t = anyos_std::i18n::t;
        self.tree.clear();
        self.task_indices.clear();

        if task_mgr.tasks.is_empty() {
            let t = anyos_std::i18n::t;
            let node = self.tree.add_root(t("No tasks detected"));
            self.tree.set_node_text_color(node, tc.text_secondary);
            self.task_indices.push(None);
            self.run_config_label.set_text(t("Select a run target"));
            self.run_command_label
                .set_text(t("Configure Build Tools in Settings."));
            self.toolchain_label.set_text(t("Toolchain: missing"));
            return;
        }

        // Update run config label
        if let Some(run_task) = task_mgr.selected_run() {
            self.run_config_label
                .set_text(&anyos_std::i18n::tf("Run: {}", &[&(run_task.name)]));
            self.run_command_label.set_text(&run_task.display_label);
            self.toolchain_label.set_text(&anyos_std::i18n::tf("Toolchain: {} ({})", &[&(run_task.toolchain_label()), &(path::basename(&run_task.command))]));
        } else {
            self.run_config_label.set_text(t("Select a run target"));
            if let Some(build_task) = task_mgr.selected_build() {
                self.run_command_label
                    .set_text(&anyos_std::i18n::tf("Build: {}", &[&(build_task.display_label)]));
                self.toolchain_label.set_text(&anyos_std::i18n::tf("Toolchain: {} ({})", &[&(build_task.toolchain_label()), &(path::basename(&build_task.command))]));
            } else {
                self.run_command_label
                    .set_text(t("No runnable target detected."));
                self.toolchain_label
                    .set_text(t("Toolchain: not configured"));
            }
        }

        // Group tasks by category
        let categories = [
            TaskCategory::Build,
            TaskCategory::Run,
            TaskCategory::Test,
            TaskCategory::Check,
            TaskCategory::Clean,
            TaskCategory::Custom,
        ];

        for category in &categories {
            let tasks: Vec<(usize, &crate::logic::tasks::Task)> = task_mgr
                .tasks
                .iter()
                .enumerate()
                .filter(|(_, t)| t.category == *category)
                .collect();

            if tasks.is_empty() {
                continue;
            }

            let label = format!("{} ({})", category.label(), tasks.len());
            let cat_node = self.tree.add_root(&label);
            self.tree.set_node_style(cat_node, STYLE_BOLD);
            self.tree.set_node_text_color(cat_node, tc.text);
            set_node_icon(
                &self.tree,
                cat_node,
                icon_for_task_category(*category),
                tc.text_secondary,
            );
            self.task_indices.push(None);
            self.tree.set_expanded(cat_node, true);

            for (task_idx, task) in &tasks {
                let is_selected = match task.category {
                    TaskCategory::Run => *task_idx == task_mgr.selected_run_task,
                    TaskCategory::Build => *task_idx == task_mgr.selected_build_task,
                    _ => false,
                };

                let prefix = if is_selected { "\u{25B6} " } else { "  " };
                let label = format!("{}{}", prefix, task.display_label);
                let node = self.tree.add_child(cat_node, &label);

                let color = match task.category {
                    TaskCategory::Run => tc.success,
                    TaskCategory::Build => tc.accent,
                    TaskCategory::Test => tc.warning,
                    _ => tc.text_secondary,
                };
                self.tree.set_node_text_color(
                    node,
                    if is_selected {
                        color
                    } else {
                        tc.text_secondary
                    },
                );
                set_node_icon(
                    &self.tree,
                    node,
                    icon_for_task_category(task.category),
                    color,
                );
                self.task_indices.push(Some(*task_idx));
            }
        }
    }

    /// Get the task index for a tree node selection.
    pub fn task_index_for_node(&self, node: u32) -> Option<usize> {
        self.task_indices.get(node as usize).copied().flatten()
    }

    pub fn update_debug(&mut self, debug: &Debugging) {
        let tc = ui::theme::colors();
        let t = anyos_std::i18n::t;
        self.session.set_visible(debug.active());
        self.idle.set_visible(!debug.active());
        self.breakpoints_view.set_visible(!debug.breakpoints.is_empty());
        self.breakpoints.clear();
        for i in 0..debug.breakpoints.len() {
            breakpoint_row(&self.breakpoints, u32::MAX, debug, i);
        }
        let Some(gdb) = debug.session.as_ref().map(|s| s.engine.view()) else {
            self.nodes.clear();
            return;
        };
        let (text, color) = match gdb.state {
            State::Starting => (t("Starting the program"), tc.text_secondary),
            State::Running => (t("The program runs"), tc.success),
            State::Stopped => (debug.reason.as_str(), tc.warning),
            State::Ended => (t("The program was ended"), tc.text_secondary),
        };
        self.debug_status_label.set_text(text);
        self.debug_status_label.set_text_color(color);

        let scroll = self.debug_tree.scroll();
        self.debug_tree.clear();
        self.nodes.clear();
        let stopped = gdb.is_stopped();
        if stopped {
            let section = self.section(Section::Variables, t("Variables"), "variable");
            for variable in &gdb.locals {
                self.variable(section, variable, false);
            }
            if gdb.locals.is_empty() {
                self.text(section, t("No variables here"));
            }
        }
        if !debug.watches.is_empty() {
            let section = self.section(Section::Watch, t("Watch"), "eye");
            if stopped {
                for watch in &gdb.watches {
                    self.variable(section, watch, true);
                }
            } else {
                for name in &debug.watches {
                    let node = self.debug_tree.add_child(section, name);
                    self.debug_tree.set_node_text_color(node, tc.text_secondary);
                    self.nodes.push(Node::Watch {
                        path: String::new(),
                        name: name.clone(),
                        value: String::new(),
                    });
                }
            }
        }
        if stopped {
            let section = self.section(Section::Stack, t("Call Stack"), "stack-2");
            for frame in &gdb.frames {
                let known = !frame.file_path.is_empty();
                let label = if known {
                    format!("{}  {}:{}", short_name(&frame.function), path::basename(&frame.file_path), frame.line + 1)
                } else {
                    short_name(&frame.function)
                };
                let node = self.debug_tree.add_child(section, &label);
                self.nodes.push(Node::Frame(frame.level));
                let current = frame.level == gdb.frame;
                self.debug_tree.set_node_text_color(node, if known { tc.text } else { tc.text_secondary });
                if current {
                    self.debug_tree.set_node_style(node, STYLE_BOLD);
                    set_node_icon(&self.debug_tree, node, "arrow-narrow-right", tc.warning);
                }
            }
            if gdb.threads.len() > 1 {
                let section = self.section(Section::Threads, t("Threads"), "arrows-split");
                for thread in &gdb.threads {
                    let label = format!("{}  {}  {}", thread.id, thread.name, short_name(&thread.frame.function));
                    let node = self.debug_tree.add_child(section, &label);
                    self.nodes.push(Node::Thread(thread.id));
                    if thread.id == gdb.thread {
                        self.debug_tree.set_node_style(node, STYLE_BOLD);
                        set_node_icon(&self.debug_tree, node, "arrow-narrow-right", tc.warning);
                    }
                }
            }
        }
        if !debug.breakpoints.is_empty() {
            let section = self.section(Section::Breakpoints, t("Breakpoints"), "circle-dot");
            for i in 0..debug.breakpoints.len() {
                breakpoint_row(&self.debug_tree, section, debug, i);
                self.nodes.push(Node::Breakpoint(i));
            }
        }
        self.opened = self.expanded();
        if let Some(menus) = &self.menus {
            for (i, node) in self.nodes.iter().enumerate() {
                let menu = match node {
                    Node::Variable { .. } => &menus.variable,
                    Node::Watch { .. } => &menus.watch,
                    Node::Frame(_) | Node::Thread(_) => &menus.place,
                    Node::Breakpoint(_) => &menus.breakpoint,
                    Node::Section(Section::Breakpoints) => &menus.breakpoints,
                    _ => continue,
                };
                self.debug_tree.set_node_menu(i as u32, menu);
            }
        }
        self.debug_tree.set_scroll(scroll);
    }

    fn section(&mut self, section: Section, title: &str, icon: &str) -> u32 {
        let tc = ui::theme::colors();
        let node = self.debug_tree.add_root(title);
        self.debug_tree.set_node_style(node, STYLE_BOLD);
        set_node_icon(&self.debug_tree, node, icon, tc.text_secondary);
        self.debug_tree.set_expanded(node, !self.collapsed.contains(&section));
        self.nodes.push(Node::Section(section));
        node
    }

    fn text(&mut self, parent: u32, text: &str) {
        let node = self.debug_tree.add_child(parent, text);
        self.debug_tree.set_node_text_color(node, ui::theme::colors().text_secondary);
        self.nodes.push(Node::Text);
    }

    fn variable(&mut self, parent: u32, variable: &Variable, watch: bool) {
        let tc = ui::theme::colors();
        let t = anyos_std::i18n::t;
        let label = if variable.missing {
            format!("{}  {}", variable.name, t("not available"))
        } else if variable.value.is_empty() && variable.parts {
            // A group of variables.
            variable.name.clone()
        } else {
            format!("{} = {}", variable.name, variable.value)
        };
        let node = self.debug_tree.add_child(parent, &label);
        self.debug_tree.set_node_text_color(
            node,
            match () {
                _ if variable.missing => tc.text_secondary,
                _ if variable.changed => tc.destructive,
                _ => tc.text,
            },
        );
        let (path, name, value) = (variable.path.clone(), variable.name.clone(), variable.value.clone());
        self.nodes.push(if watch {
            Node::Watch { path, name, value }
        } else {
            Node::Variable { path, name, value }
        });
        if variable.parts {
            for child in &variable.children {
                self.variable(node, child, false);
            }
            if variable.children.is_empty() {
                // The row shows that there is something to open.
                self.text(node, t("Loading"));
            }
            self.debug_tree.set_expanded(node, variable.open);
        }
    }

    /// The chosen row of the debug tree.
    pub fn chosen(&self) -> Option<Node> {
        self.nodes.get(self.debug_tree.selected() as usize).cloned()
    }

    /// Takes over what the user opened or closed. The arrow does not choose
    /// its row, so compare all rows. False if nothing changed.
    pub fn toggled(&mut self) -> bool {
        let open: Vec<bool> = self.expanded();
        let Some(row) = open.iter().zip(&self.opened).position(|(now, before)| now != before) else {
            return false;
        };
        let now = open[row];
        self.opened = open;
        match self.nodes[row].clone() {
            Node::Section(section) => {
                self.collapsed.retain(|s| *s != section);
                if !now {
                    self.collapsed.push(section);
                }
            }
            Node::Variable { path, .. } | Node::Watch { path, .. } => {
                crate::logic::debugging::set_open(&path, now)
            }
            _ => {}
        }
        true
    }

    fn expanded(&self) -> Vec<bool> {
        (0..self.nodes.len() as u32).map(|i| self.debug_tree.is_expanded(i)).collect()
    }

    pub fn update_tests(&self, tests: &TestExplorerState) {
        let tc = ui::theme::colors();
        self.test_tree.clear();

        let total = tests.total_tests();
        let failed = tests.failed_count();
        let status_color = match tests.last_status {
            TestStatus::Passed => tc.success,
            TestStatus::Failed => tc.destructive,
            TestStatus::NotRun => tc.text_secondary,
        };
        self.test_status_label.set_text(&anyos_std::i18n::tf("{} tests | {} | {} failed", &[&(total), &(tests.last_status.label()), &(failed)]));
        self.test_status_label.set_text_color(status_color);

        if tests.projects.is_empty() {
            let node = self
                .test_tree
                .add_root(anyos_std::i18n::t("Open a Rust project to discover tests"));
            self.test_tree.set_node_text_color(node, tc.text_secondary);
            return;
        }

        for project in &tests.projects {
            let root =
                self.test_tree
                    .add_root(&format!("{} ({})", project.name, project.cases.len()));
            self.test_tree.set_node_style(root, STYLE_BOLD);
            set_node_icon(&self.test_tree, root, "folder-code", tc.text_secondary);
            self.test_tree.set_expanded(root, true);

            if project.cases.is_empty() {
                let node = self.test_tree.add_child(root, anyos_std::i18n::t("No tests discovered"));
                self.test_tree.set_node_text_color(node, tc.text_secondary);
                continue;
            }

            for case in &project.cases {
                let node = self.test_tree.add_child(root, &case.display_name);
                set_node_icon(&self.test_tree, node, "flask-2", tc.warning);
                self.test_tree.set_node_text_color(node, tc.text_secondary);
            }
        }

        if let Some(last) = tests.history.last() {
            let history = self.test_tree.add_root(&anyos_std::i18n::tf("Last Run: exit {} | {} passed | {} failed", &[&(last.exit_code), &(last.passed), &(last.failed)]));
            self.test_tree.set_node_style(history, STYLE_BOLD);
            set_node_icon(&self.test_tree, history, "history", status_color);
            for line in last.output_excerpt.split('\n') {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let node = self.test_tree.add_child(history, trimmed);
                self.test_tree.set_node_text_color(node, tc.text_secondary);
            }
            self.test_tree.set_expanded(history, failed > 0);
        }
    }

    /// Show a "no project" message.
    pub fn show_no_project(&mut self) {
        let tc = ui::theme::colors();
        let t = anyos_std::i18n::t;
        self.tree.clear();
        self.task_indices.clear();
        let node = self.tree.add_root(t("Open a folder to detect tasks"));
        self.tree.set_node_text_color(node, tc.text_secondary);
        self.task_indices.push(None);
        self.run_config_label.set_text(t("Select a run target"));
        self.run_command_label
            .set_text(t("Open a workspace or configure build tools."));
        self.toolchain_label
            .set_text(t("Toolchain: not configured"));
        self.test_status_label.set_text(t("No tests discovered"));
        self.test_tree.clear();
    }
}

fn breakpoint_row(tree: &ui::TreeView, parent: u32, debug: &Debugging, index: usize) {
    let tc = ui::theme::colors();
    let b = &debug.breakpoints[index];
    let mut label = format!("{}:{}", path::basename(&b.file_path), b.line + 1);
    if !b.condition.is_empty() {
        label.push_str("  ");
        label.push_str(&b.condition);
    }
    let outcome = debug.outcome(b);
    let note = match &outcome {
        Outcome::Failed(_) => anyos_std::i18n::t("not possible here"),
        Outcome::Waiting if b.enabled => anyos_std::i18n::t("code not loaded"),
        _ => "",
    };
    if !note.is_empty() {
        label.push_str("  ");
        label.push_str(note);
    }
    let node = if parent == u32::MAX { tree.add_root(&label) } else { tree.add_child(parent, &label) };
    let active = b.enabled && matches!(outcome, Outcome::Set(_));
    set_node_icon(
        tree,
        node,
        if active { "circle-dot" } else { "circle" },
        if active { tc.destructive } else { tc.text_secondary },
    );
    tree.set_node_text_color(node, if active { tc.text } else { tc.text_secondary });
}

fn section_label(text: &str) -> ui::Label {
    let tc = ui::theme::colors();
    let label = ui::Label::new(text);
    label.set_dock(ui::DOCK_TOP);
    label.set_size(200, 20);
    label.set_font_size(10);
    label.set_text_color(tc.text_secondary);
    label.set_margin(10, 8, 0, 0);
    label
}

fn action_button(icon: &str, text: &str, color: u32, width: u32, tooltip: &str) -> ui::PlainButton {
    let btn = ui::PlainButton::new(text);
    btn.set_size(width, 24);
    btn.set_system_icon(icon, IconType::Outline, color, 15);
    btn.set_text_color(color);
    btn.set_tooltip(tooltip);
    btn
}

fn plain_icon_button(icon: &str, color: u32, tooltip: &str) -> ui::PlainButton {
    let btn = ui::PlainButton::new("");
    btn.set_size(26, 24);
    btn.set_system_icon(icon, IconType::Outline, color, 17);
    btn.set_tooltip(tooltip);
    btn
}

fn set_node_icon(tree: &ui::TreeView, node: u32, icon: &str, color: u32) {
    if let Some(icon) = ui::Icon::system(icon, IconType::Outline, color, 16) {
        tree.set_node_icon(node, &icon.pixels, icon.width, icon.height);
    }
}

fn icon_for_task_category(category: TaskCategory) -> &'static str {
    match category {
        TaskCategory::Build => "hammer",
        TaskCategory::Run => "player-play",
        TaskCategory::Test => "flask-2",
        TaskCategory::Check => "check",
        TaskCategory::Clean => "trash",
        TaskCategory::Custom => "terminal",
    }
}
