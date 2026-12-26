use alloc::format;
use alloc::vec::Vec;
use libanyui_client as ui;
use ui::IconType;

use crate::logic::git::{ChangedFile, FileStatus, GitState};

const STYLE_BOLD: u32 = 1;

/// VS Code-style Source Control panel.
pub struct GitPanel {
    pub panel: ui::View,
    pub branch_label: ui::Label,
    repo_bar: ui::View,
    /// While a merge or the like waits for the user.
    waiting_bar: ui::View,
    waiting_label: ui::Label,
    pub btn_abort: ui::PlainButton,
    btn_bar: ui::FlowPanel,
    init_bar: ui::FlowPanel,
    pub changes_label: ui::Label,
    /// For the chosen file, see `show_actions`.
    pub btn_compare: ui::PlainButton,
    pub btn_stage: ui::PlainButton,
    pub btn_discard: ui::PlainButton,
    pub changed_menu: ui::ContextMenu,
    pub staged_menu: ui::ContextMenu,
    pub conflict_menu: ui::ContextMenu,
    pub commit_field: ui::TextField,
    pub btn_commit: ui::PlainButton,
    pub btn_stage_all: ui::PlainButton,
    pub btn_init: ui::PlainButton,
    pub btn_clone: ui::PlainButton,
    pub btn_install: ui::PlainButton,
    pub btn_push: ui::PlainButton,
    pub btn_pull: ui::PlainButton,
    pub btn_refresh: ui::PlainButton,
    pub btn_branch: ui::PlainButton,
    pub btn_more: ui::PlainButton,
    pub btn_commits: ui::PlainButton,
    pub tree: ui::TreeView,
    pub timeline_tree: ui::TreeView,
    /// The files of the tree, None for other rows.
    rows: Vec<Option<ChangedFile>>,
    /// What the panel shows now.
    shown: Option<GitState>,
}

impl GitPanel {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.sidebar_bg);

        // Header
        let t = anyos_std::i18n::t;
        let header = super::title(t("Source Control"));
        panel.add(&header);

        // Branch and what concerns the whole repository
        let repo_bar = ui::View::new();
        repo_bar.set_dock(ui::DOCK_TOP);
        repo_bar.set_size(200, 30);
        repo_bar.set_color(tc.sidebar_bg);
        panel.add(&repo_bar);
        let btn_refresh = icon_button("refresh", tc.text, t("Refresh"));
        let btn_push = icon_button("arrow-bar-to-up", tc.text, t("Push"));
        let btn_pull = icon_button("arrow-bar-to-down", tc.text, t("Pull"));
        let btn_branch = icon_button("git-branch", tc.text, t("Switch or Create Branch..."));
        let btn_more = icon_button("dots", tc.text, t("More"));
        for button in [&btn_more, &btn_refresh, &btn_push, &btn_pull, &btn_branch] {
            button.set_dock(ui::DOCK_RIGHT);
            button.set_margin(0, 3, 4, 3);
            repo_bar.add(button);
        }
        let branch_label = ui::Label::new("");
        branch_label.set_dock(ui::DOCK_FILL);
        branch_label.set_font_size(12);
        branch_label.set_text_color(tc.text);
        branch_label.set_margin(8, 7, 4, 0);
        repo_bar.add(&branch_label);

        let waiting_bar = ui::View::new();
        waiting_bar.set_dock(ui::DOCK_TOP);
        waiting_bar.set_size(200, 30);
        waiting_bar.set_color(tc.sidebar_bg);
        waiting_bar.set_visible(false);
        panel.add(&waiting_bar);
        let btn_abort = icon_button("x", tc.text, t("Go Back to the State Before..."));
        btn_abort.set_dock(ui::DOCK_RIGHT);
        btn_abort.set_margin(0, 3, 4, 3);
        waiting_bar.add(&btn_abort);
        let waiting_label = ui::Label::new("");
        waiting_label.set_dock(ui::DOCK_FILL);
        waiting_label.set_font_size(12);
        waiting_label.set_text_color(tc.text_secondary);
        waiting_label.set_margin(8, 7, 4, 0);
        waiting_bar.add(&waiting_label);

        // Commit message field
        let commit_field = ui::TextField::new();
        commit_field.set_dock(ui::DOCK_TOP);
        commit_field.set_size(200, 28);
        commit_field.set_margin(4, 2, 4, 2);
        commit_field.set_placeholder(t("Commit message..."));
        panel.add(&commit_field);

        // Button row
        let btn_bar = ui::FlowPanel::new();
        btn_bar.set_dock(ui::DOCK_TOP);
        btn_bar.set_size(200, 32);
        btn_bar.set_color(tc.sidebar_bg);
        btn_bar.set_padding(6, 0, 4, 0);
        panel.add(&btn_bar);

        let btn_commit = action_button(
            "git-commit",
            t("Commit"),
            tc.accent,
            78,
            t("Commit staged changes"),
        );
        btn_commit.set_tooltip(t("Commit staged changes"));
        btn_bar.add(&btn_commit);

        let btn_stage_all =
            action_button("plus", t("Stage All"), tc.text, 132, t("Stage all changes"));
        btn_stage_all.set_tooltip(t("Stage all changes"));
        btn_bar.add(&btn_stage_all);

        let changes_label = super::section(t("Changes"));
        changes_label.set_dock(ui::DOCK_FILL);
        changes_label.set_margin(14, 5, 0, 0);
        let changes_bar = ui::View::new();
        changes_bar.set_dock(ui::DOCK_TOP);
        changes_bar.set_size(200, 30);
        changes_bar.set_color(tc.sidebar_bg);
        panel.add(&changes_bar);
        // The first one is at the right end.
        let btn_stage = icon_button("plus", tc.text, t("Stage"));
        let btn_discard = icon_button("arrow-back-up", tc.text, t("Discard Changes"));
        let btn_compare = icon_button("file-diff", tc.text, t("Show Changes"));
        for button in [&btn_stage, &btn_discard, &btn_compare] {
            button.set_dock(ui::DOCK_RIGHT);
            button.set_margin(0, 3, 4, 3);
            button.set_visible(false);
            changes_bar.add(button);
        }
        changes_bar.add(&changes_label);
        let menu = |items: &str| {
            let menu = ui::ContextMenu::new(t(items));
            panel.add(&menu);
            menu
        };
        let changed_menu = menu("Open File|Show Changes|-|Stage|Discard Changes...");
        let staged_menu = menu("Open File|Show Changes|-|Unstage");
        let conflict_menu = menu("Open File|Show Changes|-|Mark as Resolved");

        let init_bar = ui::FlowPanel::new();
        init_bar.set_dock(ui::DOCK_TOP);
        init_bar.set_size(200, 30);
        init_bar.set_color(tc.sidebar_bg);
        init_bar.set_padding(6, 0, 6, 0);
        panel.add(&init_bar);

        let btn_init = action_button(
            "git-branch",
            t("Initialize Repository"),
            tc.accent,
            178,
            t("Create a Git repository in the current project root"),
        );
        init_bar.add(&btn_init);
        let btn_clone = action_button("download", t("Clone Repository..."), tc.accent, 178, t("Copy a repository from a server"));
        init_bar.add(&btn_clone);
        let btn_install = action_button("download", t("Install Git..."), tc.accent, 142, "");
        init_bar.add(&btn_install);

        // Repository timeline graph at the bottom of source control.
        let timeline_panel = ui::View::new();
        timeline_panel.set_dock(ui::DOCK_BOTTOM);
        timeline_panel.set_size(200, 170);
        timeline_panel.set_color(tc.sidebar_bg);
        panel.add(&timeline_panel);

        let timeline_header = super::section(t("Timeline"));
        timeline_header.set_dock(ui::DOCK_FILL);
        timeline_header.set_margin(14, 5, 0, 0);
        let timeline_bar = ui::View::new();
        timeline_bar.set_dock(ui::DOCK_TOP);
        timeline_bar.set_size(200, 30);
        timeline_bar.set_color(tc.sidebar_bg);
        timeline_panel.add(&timeline_bar);
        let btn_commits = icon_button("git-compare", tc.text, t("Compare Commits"));
        btn_commits.set_dock(ui::DOCK_RIGHT);
        btn_commits.set_margin(0, 3, 4, 3);
        timeline_bar.add(&btn_commits);
        timeline_bar.add(&timeline_header);

        let timeline_tree = ui::TreeView::new(200, 140);
        timeline_tree.set_color(tc.sidebar_bg);
        timeline_tree.set_dock(ui::DOCK_FILL);
        timeline_tree.set_indent_width(12);
        timeline_tree.set_row_height(20);
        timeline_panel.add(&timeline_tree);

        // Tree view for changed files
        let tree = ui::TreeView::new(200, 300);
        tree.set_color(tc.sidebar_bg);
        tree.set_dock(ui::DOCK_FILL);
        tree.set_indent_width(16);
        tree.set_row_height(22);
        panel.add(&tree);

        Self {
            panel,
            branch_label,
            repo_bar,
            waiting_bar,
            waiting_label,
            btn_abort,
            btn_bar,
            init_bar,
            changes_label,
            btn_compare,
            btn_stage,
            btn_discard,
            changed_menu,
            staged_menu,
            conflict_menu,
            commit_field,
            btn_commit,
            btn_stage_all,
            btn_init,
            btn_clone,
            btn_install,
            btn_push,
            btn_pull,
            btn_refresh,
            btn_branch,
            btn_more,
            btn_commits,
            tree,
            timeline_tree,
            rows: Vec::new(),
            shown: None,
        }
    }

    /// Update the panel from a GitState snapshot.
    pub fn update(&mut self, state: &GitState) {
        // A new list would lose the chosen row.
        if self.shown.as_ref() == Some(state) {
            return;
        }
        let chosen = self.chosen().cloned();
        let scroll = self.tree.scroll();
        self.shown = Some(state.clone());
        let tc = ui::theme::colors();
        let t = anyos_std::i18n::t;

        self.branch_label.set_text(if state.branch.is_empty() { t("No branch") } else { &state.branch });
        self.show_controls(true, false);
        self.waiting_bar.set_visible(state.waiting.is_some());
        self.waiting_label.set_text(state.waiting.map_or("", |join| t(join.text())));

        // Rebuild tree
        self.tree.clear();
        self.rows.clear();

        let staged: Vec<&ChangedFile> = state.changed_files.iter().filter(|f| f.staged).collect();
        let unstaged: Vec<&ChangedFile> =
            state.changed_files.iter().filter(|f| !f.staged).collect();
        self.changes_label
            .set_text(&format!("{}  {}", t("Changes"), state.changed_files.len()));

        self.add_section(t("Staged Changes"), &staged);
        self.add_section(t("Changes"), &unstaged);

        if !state.error.is_empty() {
            for line in state.error.lines() {
                let node = self.tree.add_root(line);
                self.tree.set_node_text_color(node, tc.text_secondary);
                self.rows.push(None);
            }
        } else if staged.is_empty() && unstaged.is_empty() {
            let node = self.tree.add_root(t("No changes detected"));
            self.tree.set_node_text_color(node, tc.text_secondary);
            self.rows.push(None);
        }

        // The same file, also when it has moved to the other section.
        let row = chosen.and_then(|old| {
            let same = |exact: bool| {
                self.rows.iter().position(|row| {
                    row.as_ref().is_some_and(|new| new.path == old.path && (!exact || new.staged == old.staged))
                })
            };
            same(true).or_else(|| same(false))
        });
        if let Some(row) = row {
            self.tree.set_selected(row as u32);
        }
        self.tree.set_scroll(scroll);
        self.show_actions();
        self.update_timeline(state);
    }

    fn add_section(&mut self, title: &str, files: &[&ChangedFile]) {
        if files.is_empty() {
            return;
        }
        let tc = ui::theme::colors();
        let root = self.tree.add_root(&format!("{} ({})", title, files.len()));
        self.tree.set_node_style(root, STYLE_BOLD);
        self.tree.set_node_text_color(root, tc.text);
        self.rows.push(None);
        for file in files {
            // The name comes first, a long folder may be cut off.
            let path = file.path.trim_end_matches('/');
            let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
            let node = self.tree.add_child(root, &format!("{name}   {folder}"));
            self.tree.set_node_text_color(node, tc.text);
            let (icon, color) = status_icon(file.status);
            if let Some(icon) = ui::Icon::system(icon, IconType::Outline, color, 16) {
                self.tree.set_node_icon(node, &icon.pixels, icon.width, icon.height);
            }
            let menu = match file.status {
                FileStatus::Conflicted => &self.conflict_menu,
                _ if file.staged => &self.staged_menu,
                _ => &self.changed_menu,
            };
            if self.details() {
                self.tree.set_node_menu(node, menu);
            }
            self.rows.push(Some((*file).clone()));
        }
        self.tree.set_expanded(root, true);
    }

    /// Whether this Git can handle single files.
    fn details(&self) -> bool {
        self.shown.as_ref().is_some_and(|s| crate::logic::git::handles_files(&s.root))
    }

    pub fn chosen(&self) -> Option<&ChangedFile> {
        self.rows.get(self.tree.selected() as usize)?.as_ref()
    }

    /// Offers what is possible with the chosen file.
    pub fn show_actions(&self) {
        let tc = ui::theme::colors();
        let t = anyos_std::i18n::t;
        let file = self.chosen().filter(|_| self.details());
        let conflict = file.is_some_and(|f| f.status == FileStatus::Conflicted);
        let staged = file.is_some_and(|f| f.staged);
        self.btn_stage.set_visible(file.is_some());
        self.btn_compare.set_visible(file.is_some_and(|f| f.status != FileStatus::Untracked));
        self.btn_discard.set_visible(file.is_some() && !staged && !conflict);
        let (icon, tooltip) = match (staged, conflict) {
            (true, _) => ("minus", t("Unstage")),
            (_, true) => ("check", t("Mark as Resolved")),
            _ => ("plus", t("Stage")),
        };
        self.btn_stage.set_system_icon(icon, IconType::Outline, tc.text_secondary, 17);
        self.btn_stage.set_tooltip(tooltip);
    }

    /// Only what can be used now is there.
    fn show_controls(&self, repository: bool, create: bool) {
        self.repo_bar.set_visible(repository);
        self.commit_field.set_visible(repository);
        self.btn_bar.set_visible(repository);
        self.init_bar.set_visible(!repository);
        let installed = crate::logic::workloads::ALL[crate::logic::workloads::GIT].installed();
        self.btn_init.set_visible(create);
        self.btn_clone.set_visible(installed);
        self.btn_install.set_visible(!installed);
        self.init_bar.set_size(200, if create { 58 } else { 30 });
        if !repository {
            self.waiting_bar.set_visible(false);
            for button in [&self.btn_compare, &self.btn_stage, &self.btn_discard] {
                button.set_visible(false);
            }
        }
    }

    /// Show a "git not installed" message.
    pub fn show_not_installed(&mut self) {
        let tc = ui::theme::colors();
        let t = anyos_std::i18n::t;
        self.changes_label.set_text(t("Changes"));
        self.shown = None;
        self.show_controls(false, false);
        self.tree.clear();
        self.rows.clear();
        let node = self
            .tree
            .add_root(t("Install git to enable source control"));
        self.tree.set_node_text_color(node, tc.text_secondary);
        self.rows.push(None);
        self.timeline_tree.clear();
        let tnode = self.timeline_tree.add_root(t("No timeline available"));
        self.timeline_tree
            .set_node_text_color(tnode, tc.text_secondary);
    }

    /// Show a "no repo" message.
    pub fn show_no_repo(&mut self) {
        let tc = ui::theme::colors();
        let t = anyos_std::i18n::t;
        self.changes_label.set_text(t("Changes"));
        self.shown = None;
        let folder = crate::app().current_project.is_some();
        self.show_controls(false, folder);
        self.tree.clear();
        self.rows.clear();
        let node = self
            .tree
            .add_root(t(if folder { "This folder has no repository yet" } else { "No folder is open" }));
        self.tree.set_node_text_color(node, tc.text_secondary);
        self.rows.push(None);
        self.timeline_tree.clear();
        let tnode = self.timeline_tree.add_root(t("No timeline available"));
        self.timeline_tree
            .set_node_text_color(tnode, tc.text_secondary);
    }

    fn update_timeline(&mut self, state: &GitState) {
        let tc = ui::theme::colors();
        let t = anyos_std::i18n::t;
        self.timeline_tree.clear();
        if !state.is_repo {
            let node = self.timeline_tree.add_root(t("No timeline available"));
            self.timeline_tree
                .set_node_text_color(node, tc.text_secondary);
            return;
        }
        if state.timeline.is_empty() {
            let node = self.timeline_tree.add_root(t("No commits detected"));
            self.timeline_tree
                .set_node_text_color(node, tc.text_secondary);
            return;
        }

        for entry in &state.timeline {
            let node = self.timeline_tree.add_root(&entry.line);
            self.timeline_tree.set_node_text_color(node, tc.text);
        }
    }
}

fn action_button(icon: &str, text: &str, color: u32, width: u32, tooltip: &str) -> ui::PlainButton {
    let btn = ui::PlainButton::new(text);
    btn.set_size(width, 24);
    btn.set_system_icon(icon, IconType::Outline, color, 15);
    btn.set_text_color(color);
    btn.set_tooltip(tooltip);
    btn
}

fn icon_button(icon: &str, color: u32, tooltip: &str) -> ui::PlainButton {
    let btn = ui::PlainButton::new("");
    btn.set_size(24, 24);
    btn.set_system_icon(icon, IconType::Outline, color, 17);
    btn.set_tooltip(tooltip);
    btn
}

pub(super) fn status_icon(s: FileStatus) -> (&'static str, u32) {
    let tc = ui::theme::colors();
    match s {
        FileStatus::Modified => ("pencil", tc.warning),
        FileStatus::Added => ("plus", tc.success),
        FileStatus::Deleted => ("minus", tc.destructive),
        FileStatus::Renamed => ("arrow-right", tc.warning),
        FileStatus::Untracked => ("question-mark", tc.text_secondary),
        FileStatus::Conflicted => ("alert-triangle", tc.destructive),
    }
}
