use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use libanyui_client as ui;
use ui::IconType;

use crate::logic::profile::short_name;
use crate::logic::debugging::{self, Debugging};
use crate::logic::gdb::{Outcome, State, Variable};
use crate::logic::tasks::{TaskCategory, TaskManager};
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
    task_indices: Vec<Option<usize>>, // maps tree node → task index
}

/// Context menus of the rows in the debug tree.
pub struct DebugMenus {
    pub variable: ui::ContextMenu,
    pub watch: ui::ContextMenu,
    /// For debuggers that can stop when a value changes.
    pub changing_variable: ui::ContextMenu,
    pub changing_watch: ui::ContextMenu,
    pub change: ui::ContextMenu,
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
    /// Stops at every exception, or not.
    Exceptions,
    /// A variable whose change stops the program.
    Change(u32),
    Text,
}

/// A line that takes no room without a text.
fn note(label: &ui::Label, text: &str) {
    label.set_text(text);
    label.set_visible(!text.is_empty());
}

/// The command of a task without how it reaches the Linux environment.
fn plain(command: &str) -> &str {
    let command = command.strip_prefix("LXE · ").unwrap_or(command);
    command.strip_prefix("env ").unwrap_or(command)
}

/// The compiler or interpreter of a task. A program that just runs has none.
fn toolchain(task: &crate::logic::tasks::Task) -> String {
    if task.toolchain == crate::logic::tasks::ToolchainKind::Executable {
        return String::new();
    }
    anyos_std::i18n::tf("Toolchain: {} ({})", &[&task.toolchain_label(), &path::basename(&task.command)])
}

impl RunPanel {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let outer = ui::View::new();
        outer.set_dock(ui::DOCK_FILL);
        outer.set_color(tc.sidebar_bg);

        let t = anyos_std::i18n::t;

        let header = super::title(t("Run and Debug"));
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

        let active_heading = super::section(t("Active Target"));
        panel.add(&active_heading);

        let run_config_label = ui::Label::new(t("Select a run target"));
        run_config_label.set_dock(ui::DOCK_TOP);
        run_config_label.set_size(200, 22);
        run_config_label.set_font_size(13);
        run_config_label.set_text_color(tc.text);
        run_config_label.set_margin(14, 2, 8, 0);
        panel.add(&run_config_label);

        let run_command_label = ui::Label::new("");
        run_command_label.set_dock(ui::DOCK_TOP);
        run_command_label.set_size(200, 22);
        run_command_label.set_font_size(11);
        run_command_label.set_text_color(tc.text_secondary);
        run_command_label.set_margin(14, 0, 8, 2);
        panel.add(&run_command_label);

        let toolchain_label = ui::Label::new(t("Toolchain: not configured"));
        toolchain_label.set_dock(ui::DOCK_TOP);
        toolchain_label.set_size(200, 18);
        toolchain_label.set_font_size(11);
        toolchain_label.set_text_color(tc.text_secondary);
        toolchain_label.set_margin(14, 0, 8, 4);
        panel.add(&toolchain_label);

        let link = |text: &str| {
            let link = ui::LinkLabel::new(text);
            link.set_dock(ui::DOCK_TOP);
            link.set_size(200, 22);
            link.set_margin(14, 2, 8, 2);
            link.set_font_size(12);
            panel.add(&link);
            link
        };
        let btn_target = link(t("Program and Arguments..."));

        let action_heading = super::section(t("Startup Actions"));
        panel.add(&action_heading);

        let btn_bar = ui::FlowPanel::new();
        btn_bar.set_dock(ui::DOCK_TOP);
        btn_bar.set_size(200, 34);
        btn_bar.set_color(tc.sidebar_bg);
        btn_bar.set_padding(10, 0, 6, 0);
        panel.add(&btn_bar);

        let btn_run = plain_icon_button("player-play", tc.text, t("Run selected target"));
        btn_bar.add(&btn_run);

        let btn_debug = plain_icon_button("bug", tc.text, t("Start debugging"));
        btn_bar.add(&btn_debug);

        let btn_build = plain_icon_button("hammer", tc.text, t("Build selected target"));
        btn_build.set_tooltip(t("Build selected target"));
        btn_bar.add(&btn_build);

        let btn_test = plain_icon_button("flask", tc.text, t("Run tests"));
        btn_test.set_tooltip(t("Run tests"));
        btn_bar.add(&btn_test);

        let btn_stop = plain_icon_button("player-stop", tc.text, t("Stop current process"));
        btn_stop.set_tooltip(t("Stop current process"));
        btn_bar.add(&btn_stop);

        // ── Debug session ──
        let debug_status_label = ui::Label::new("");
        debug_status_label.set_dock(ui::DOCK_TOP);
        debug_status_label.set_size(200, 24);
        debug_status_label.set_font_size(13);
        debug_status_label.set_margin(14, 4, 8, 4);
        session.add(&debug_status_label);
        let watch_input = ui::TextField::new();
        watch_input.set_dock(ui::DOCK_BOTTOM);
        watch_input.set_size(200, 30);
        watch_input.set_margin(8, 6, 8, 8);
        watch_input.set_placeholder(t("Add expression to watch"));
        session.add(&watch_input);
        let debug_tree = ui::TreeView::new(200, 320);
        debug_tree.set_color(tc.sidebar_bg);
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
        breakpoints_view.add(&super::section(t("Breakpoints")));
        let breakpoints = ui::TreeView::new(200, 100);
        breakpoints.set_color(tc.sidebar_bg);
        breakpoints.set_dock(ui::DOCK_FILL);
        breakpoints.set_indent_width(8);
        breakpoints.set_row_height(22);
        breakpoints_view.add(&breakpoints);
        panel.add(&breakpoints_view);

        let task_section = ui::View::new();
        task_section.set_dock(ui::DOCK_FILL);
        task_section.set_color(tc.sidebar_bg);
        panel.add(&task_section);

        let task_heading = super::section(t("Tasks"));
        task_section.add(&task_heading);

        // Tasks tree
        let tree = ui::TreeView::new(200, 300);
        tree.set_color(tc.sidebar_bg);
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
            note(&self.run_command_label, t("Configure Build Tools in Settings."));
            note(&self.toolchain_label, t("Toolchain: missing"));
            return;
        }

        // Update run config label
        if let Some(run_task) = task_mgr.selected_run() {
            self.run_config_label.set_text(t(&run_task.name));
            note(&self.run_command_label, plain(&run_task.display_label));
            note(&self.toolchain_label, &toolchain(run_task));
        } else {
            self.run_config_label.set_text(t("Select a run target"));
            if let Some(build_task) = task_mgr.selected_build() {
                note(&self.run_command_label, &anyos_std::i18n::tf("Build: {}", &[&plain(&build_task.display_label)]));
                note(&self.toolchain_label, &toolchain(build_task));
            } else {
                note(&self.run_command_label, t("No runnable target detected."));
                note(&self.toolchain_label, t("Toolchain: not configured"));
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
                .filter(|(_, task)| task.category == *category)
                .collect();

            if tasks.is_empty() {
                continue;
            }

            let label = format!("{} ({})", t(category.label()), tasks.len());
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

                // The command only where the name leaves open what is meant.
                let unique = tasks.iter().filter(|(_, other)| other.name == task.name).count() == 1;
                let label = if unique { t(&task.name) } else { task.display_label.as_str() };
                let node = self.tree.add_child(cat_node, label);
                if is_selected {
                    self.tree.set_node_style(node, STYLE_BOLD);
                }

                let color = match task.category {
                    TaskCategory::Run => tc.success,
                    TaskCategory::Build => tc.accent,
                    TaskCategory::Test => tc.warning,
                    _ => tc.text_secondary,
                };
                self.tree.set_node_text_color(
                    node,
                    if is_selected {
                        tc.text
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
        self.breakpoints.clear();
        for i in 0..debug.breakpoints.len() {
            breakpoint_row(&self.breakpoints, u32::MAX, debug, i);
        }
        if debugging::knows_exceptions() {
            exceptions_row(&self.breakpoints, u32::MAX);
        }
        let Some(gdb) = debug.session.as_ref().map(|s| s.engine.view()) else {
            self.nodes.clear();
            return;
        };
        let (text, mark) = match gdb.state {
            State::Starting => (t("Starting the program"), ui::Mark::None),
            State::Running => (t("The program runs"), ui::Mark::None),
            State::Stopped => (debug.reason.as_str(), ui::Mark::Info),
            State::Ended => (t("The program was ended"), ui::Mark::None),
        };
        self.debug_status_label.set_text(text);
        self.debug_status_label.set_mark(mark);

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
            let mut outside = false;
            for frame in &gdb.frames {
                let current = frame.level == gdb.frame;
                // Bare addresses help with a kernel or a driver only.
                let nameless = !gdb.machine && frame.is_nameless();
                if nameless && outside && !current {
                    continue;
                }
                outside = nameless;
                let known = !frame.file_path.is_empty();
                let label = if nameless {
                    String::from(t("External Code"))
                } else if known {
                    format!("{}  {}:{}", short_name(&frame.function), path::basename(&frame.file_path), frame.line + 1)
                } else {
                    short_name(&frame.function)
                };
                let node = self.debug_tree.add_child(section, &label);
                self.nodes.push(Node::Frame(frame.level));
                self.debug_tree.set_node_text_color(node, if known { tc.text } else { tc.text_secondary });
                if current {
                    self.debug_tree.set_node_style(node, STYLE_BOLD);
                    set_node_icon(&self.debug_tree, node, "arrow-narrow-right", tc.warning);
                }
            }
            if gdb.threads.len() > 1 {
                let section = self.section(Section::Threads, t(if gdb.machine { "Processors" } else { "Threads" }), "arrows-split");
                for thread in &gdb.threads {
                    let name = match gdb.machine {
                        true => anyos_std::i18n::tf("Processor {}", &[&thread.name]),
                        false => format!("{}  {}", thread.id, thread.name),
                    };
                    let label = format!("{name}  {}", short_name(&thread.frame.function));
                    let node = self.debug_tree.add_child(section, &label);
                    self.nodes.push(Node::Thread(thread.id));
                    if thread.id == gdb.thread {
                        self.debug_tree.set_node_style(node, STYLE_BOLD);
                        set_node_icon(&self.debug_tree, node, "arrow-narrow-right", tc.warning);
                    }
                }
            }
        }
        let section = self.section(Section::Breakpoints, t("Breakpoints"), "circle-dot");
        for i in 0..debug.breakpoints.len() {
            breakpoint_row(&self.debug_tree, section, debug, i);
            self.nodes.push(Node::Breakpoint(i));
        }
        for stop in &gdb.stops {
            let node = self.debug_tree.add_child(section, &anyos_std::i18n::tf("When {} changes", &[&stop.name]));
            set_node_icon(&self.debug_tree, node, "eye", tc.destructive);
            self.nodes.push(Node::Change(stop.id));
        }
        if debugging::knows_exceptions() {
            exceptions_row(&self.debug_tree, section);
            self.nodes.push(Node::Exceptions);
        }
        self.opened = self.expanded();
        if let Some(menus) = &self.menus {
            for (i, node) in self.nodes.iter().enumerate() {
                let menu = match node {
                    Node::Variable { .. } if gdb.can_watch && stopped => &menus.changing_variable,
                    Node::Variable { .. } => &menus.variable,
                    Node::Watch { .. } if gdb.can_watch && stopped => &menus.changing_watch,
                    Node::Watch { .. } => &menus.watch,
                    Node::Change(_) => &menus.change,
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
        } else if variable.value == "<optimized out>" {
            format!("{}  {}", variable.name, t("optimized away"))
        } else {
            format!("{} = {}", variable.name, variable.value)
        };
        let node = self.debug_tree.add_child(parent, &label);
        self.debug_tree.set_node_text_color(node, if variable.missing { tc.text_secondary } else { tc.text });
        if variable.changed {
            self.debug_tree.set_node_style(node, STYLE_BOLD);
        }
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
        note(&self.run_command_label, t("Open a workspace or configure build tools."));
        note(&self.toolchain_label, t("Toolchain: not configured"));
    }
}

/// A click on this row switches it.
fn exceptions_row(tree: &ui::TreeView, parent: u32) {
    let tc = ui::theme::colors();
    let on = crate::app().config.every_exception;
    let label = anyos_std::i18n::t("At every exception");
    let node = if parent == u32::MAX { tree.add_root(label) } else { tree.add_child(parent, label) };
    set_node_icon(tree, node, if on { "circle-dot" } else { "circle" }, if on { tc.destructive } else { tc.text_secondary });
    tree.set_node_text_color(node, if on { tc.text } else { tc.text_secondary });
}

fn breakpoint_row(tree: &ui::TreeView, parent: u32, debug: &Debugging, index: usize) {
    let tc = ui::theme::colors();
    let b = &debug.breakpoints[index];
    let mut label = match b.function.as_str() {
        "" => format!("{}:{}", path::basename(&b.file_path), b.line + 1),
        name => format!("{name}()"),
    };
    let outcome = debug.outcome(b);
    let note = match &outcome {
        Outcome::Failed(_) => String::from(anyos_std::i18n::t("not possible here")),
        Outcome::Waiting if b.enabled => String::from(anyos_std::i18n::t("code not loaded")),
        // The compiler left no code for the chosen line.
        Outcome::Set(line) if *line != b.line && b.function.is_empty() => anyos_std::i18n::tf("stops at line {}", &[&(line + 1)]),
        _ => String::new(),
    };
    if !note.is_empty() {
        label.push_str("  ");
        label.push_str(&note);
    }
    if !b.condition.is_empty() {
        label.push_str("  ");
        label.push_str(&b.condition);
    }
    if b.hits > 1 {
        label.push_str("  ");
        label.push_str(&anyos_std::i18n::tf("from time {} on", &[&b.hits]));
    }
    if !b.message.is_empty() {
        label.push_str("  \"");
        label.push_str(&b.message);
        label.push('"');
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

fn plain_icon_button(icon: &str, color: u32, tooltip: &str) -> ui::PlainButton {
    let btn = ui::PlainButton::new("");
    btn.set_size(32, 28);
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
        TaskCategory::Test => "flask",
        TaskCategory::Check => "check",
        TaskCategory::Clean => "trash",
        TaskCategory::Custom => "terminal",
    }
}
