//! All commits of the repository, and the files that differ between a commit
//! and another one or the files as they are now.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{date_time, t, tf};
use libanyui_client as ui;
use ui::Widget;

use super::pick_dialog::{self, Row};
use crate::app;
use crate::logic::commits::{self, Commit, With};
use crate::logic::git::{self, ChangedFile, GitOp};
use crate::logic::join::Join;
use crate::logic::{joins, source_control};

const WIDTH: u32 = 860;
const HEIGHT: u32 = 580;
const FILES: u32 = 216;

struct Window {
    id: u32,
    /// The repository it was opened for.
    root: String,
    search: ui::SearchField,
    grid: ui::DataGrid,
    about: ui::Label,
    with_button: ui::Button,
    more_button: ui::PlainButton,
    show_button: ui::Button,
    tree: ui::TreeView,
    commits: Vec<Commit>,
    /// Places in the list of commits, as they are shown.
    rows: Vec<usize>,
    /// Chosen as soon as the commits are there.
    wanted: String,
    with: With,
    /// Shown in place of what is compared.
    message: String,
    /// The commit whose files are asked for or shown, and against what.
    asked: Option<(String, With)>,
    files: Vec<ChangedFile>,
}

static mut WINDOW: Option<Window> = None;

fn this() -> Option<&'static mut Window> {
    unsafe { (*core::ptr::addr_of_mut!(WINDOW)).as_mut() }
}

/// Shows the commits, with this one chosen if an id is given.
pub fn show(commit: &str) {
    let root = &app().git_state.root;
    if !git::handles_files(root) {
        return app().status.set_analysis_status(t("Open a project with a repository in the Linux environment"));
    }
    // A new window is in front of the others.
    close();
    open(root.clone());
    let Some(w) = this() else { return };
    w.wanted = commit.into();
    w.search.focus();
    crate::when_git_is_free(|| {
        crate::run_git(GitOp::Commits, commits::LIST);
    });
}

fn open(root: String) {
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Commits"), -1, -1, WIDTH, HEIGHT);
    let id = win.id();
    let bar = |dock, height| {
        let bar = ui::View::new();
        bar.set_dock(dock);
        bar.set_size(WIDTH, height);
        bar.set_color(tc.window_bg);
        bar
    };

    let head = bar(ui::DOCK_TOP, 52);
    win.add(&head);
    let search = ui::SearchField::new();
    search.set_dock(ui::DOCK_FILL);
    search.set_margin(14, 10, 14, 10);
    search.set_placeholder(t("Search for a message, a person or a branch"));
    head.add(&search);

    let below = bar(ui::DOCK_BOTTOM, FILES);
    win.add(&below);
    let about_bar = bar(ui::DOCK_TOP, 46);
    below.add(&about_bar);
    let button = |text: &str, width, right| {
        let button = ui::Button::new(text);
        button.set_dock(ui::DOCK_RIGHT);
        button.set_size(width, 30);
        button.set_margin(0, 8, right, 8);
        about_bar.add(&button);
        button
    };
    let show_button = button(t("Show Changes"), 160, 14);
    show_button.set_color(tc.accent);
    let with_button = button(t("Compare With..."), 170, 8);
    let more_button = ui::PlainButton::new("");
    more_button.set_dock(ui::DOCK_RIGHT);
    more_button.set_size(30, 30);
    more_button.set_margin(0, 8, 8, 8);
    more_button.set_system_icon("dots", ui::IconType::Outline, tc.text, 17);
    more_button.set_tooltip(t("More"));
    about_bar.add(&more_button);
    let about = ui::Label::new("");
    about.set_dock(ui::DOCK_FILL);
    about.set_margin(14, 15, 8, 0);
    about.set_text_color(tc.text_secondary);
    about_bar.add(&about);
    let tree = ui::TreeView::new(WIDTH, FILES - 46);
    tree.set_dock(ui::DOCK_FILL);
    tree.set_indent_width(0);
    tree.set_row_height(26);
    below.add(&tree);

    let grid = ui::DataGrid::new(WIDTH, HEIGHT - 52 - FILES);
    grid.set_dock(ui::DOCK_FILL);
    grid.set_columns(&[
        ui::ColumnDef::new(t("Message")).width(330),
        ui::ColumnDef::new(t("Branches")).width(150),
        ui::ColumnDef::new(t("Author")).width(130),
        ui::ColumnDef::new(t("Date")).width(140),
        ui::ColumnDef::new(t("Commit")).width(100),
    ]);
    grid.set_row_height(28);
    grid.set_empty_text(t("Loading..."));
    win.add(&grid);
    let menu = ui::ContextMenu::new(&[t(ACTIONS[0]), t(ACTIONS[1]), "-", t(ACTIONS[2]), t(ACTIONS[3])].join("|"));
    win.add(&menu);
    menu.on_item_click(|e| act(if e.index > 2 { e.index as usize - 1 } else { e.index as usize }));
    grid.set_context_menu(&menu);

    search.on_text_changed(|_| {
        if let Some(w) = this() {
            w.fill();
        }
    });
    grid.on_selection_changed(|_| {
        if let Some(w) = this() {
            w.message.clear();
        }
        ask();
    });
    tree.on_selection_changed(|_| {
        if let Some(w) = this() {
            w.show_actions();
        }
    });
    tree.on_enter(|_| compare());
    tree.on_double_click(|_| compare());
    show_button.on_click(|_| compare());
    with_button.on_click(|_| choose_other());
    more_button.on_click(|_| more());
    win.on_key_down(|e| {
        if e.keycode == ui::KEY_ESCAPE {
            close();
        }
    });
    win.on_close(|_| close());
    let window = Window {
        id,
        root,
        search,
        grid,
        about,
        with_button,
        more_button,
        show_button,
        tree,
        commits: Vec::new(),
        rows: Vec::new(),
        wanted: String::new(),
        with: With::Before,
        message: String::new(),
        asked: None,
        files: Vec::new(),
    };
    window.show_actions();
    unsafe { WINDOW = Some(window) };
}

/// Shows a message until another commit is chosen.
pub fn say(text: &str) {
    if let Some(w) = this() {
        w.message = text.into();
        w.show_actions();
    }
}

/// Asks for the commits again after one was added.
pub fn refresh() {
    if this().is_some_and(|w| w.root == app().git_state.root) {
        crate::when_git_is_free(|| {
            crate::run_git(GitOp::Commits, commits::LIST);
        });
    }
}

/// What can be done with the chosen commit.
const ACTIONS: [&str; 4] = ["Apply to This Branch", "Revert Commit", "New Branch From Here...", "Copy ID"];

fn act(action: usize) {
    let Some(w) = this().filter(|w| w.root == app().git_state.root) else { return };
    let Some(commit) = w.chosen() else { return };
    match action {
        0 => joins::begin(Join::Apply, &commit.id, commit.joins),
        1 => joins::begin(Join::Revert, &commit.id, commit.joins),
        2 => joins::branch_from(&commit.id),
        _ => {
            ui::clipboard_set(&commit.id);
        }
    }
}

fn more() {
    let Some(w) = this() else { return };
    let rows = ACTIONS.iter().map(|a| Row { label: t(a).into(), detail: String::new(), picked: false }).collect();
    let title = w.chosen().map_or("", |c| &c.message);
    pick_dialog::show_over(&ui::Window::from_id(w.id), title, rows, false, |chosen| {
        if let Some(action) = chosen.and_then(|c| c.first().copied()) {
            act(action);
        }
    });
}

pub fn close() {
    if let Some(w) = unsafe { (*core::ptr::addr_of_mut!(WINDOW)).take() } {
        ui::Window::from_id(w.id).destroy();
    }
}

/// Git has listed the commits.
pub fn commits_arrived(output: &str, bad: bool) {
    let Some(w) = this() else { return };
    w.commits = commits::parse(output);
    w.grid.set_empty_text(t(if bad { "No commits detected" } else { "No matching commits" }));
    w.asked = None;
    w.fill();
}

/// Git has named the files that differ.
pub fn differences_arrived(output: &str, bad: bool) {
    let Some(w) = this() else { return };
    if w.asked != w.question() {
        return ask();
    }
    w.files = if bad { Vec::new() } else { commits::parse_differences(output) };
    let tc = ui::theme::colors();
    w.tree.clear();
    for file in &w.files {
        let (folder, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
        let node = w.tree.add_root(&format!("{name}   {folder}"));
        let (icon, color) = super::git_panel::status_icon(file.status);
        if let Some(icon) = ui::Icon::system(icon, ui::IconType::Outline, color, 16) {
            w.tree.set_node_icon(node, &icon.pixels, icon.width, icon.height);
        }
    }
    if w.files.is_empty() {
        let node = w.tree.add_root(t(if bad { "Git could not do this." } else { "No differences" }));
        w.tree.set_node_text_color(node, tc.text_secondary);
    }
    w.tree.set_selected(0);
    w.show_actions();
}

/// Asks Git for the files of the chosen commit, once it has time.
fn ask() {
    let Some(w) = this() else { return };
    let question = w.question();
    if question == w.asked {
        return;
    }
    w.files.clear();
    w.tree.clear();
    w.show_actions();
    if question.is_none() {
        w.asked = None;
        return;
    }
    crate::when_git_is_free(|| {
        let Some(w) = this().filter(|w| w.root == app().git_state.root) else { return };
        w.asked = w.question();
        if let Some(commit) = w.chosen() {
            crate::run_git(GitOp::Differences, &commits::differences(commit, &w.with));
        }
    });
}

/// Opens both versions of the chosen file.
fn compare() {
    let Some(w) = this().filter(|w| w.root == app().git_state.root) else { return };
    let (Some(file), Some(commit)) = (w.files.get(w.tree.selected() as usize), w.chosen()) else { return };
    let this_one = String::from(commit.short());
    let labels = match &w.with {
        With::Before => [t("Before").into(), this_one],
        With::Now => [this_one, t("Now").into()],
        With::Other(other) => [commits::short(other).into(), this_one],
    };
    source_control::compare_versions(file, w.with == With::Now, labels);
}

fn choose_other() {
    let Some(w) = this() else { return };
    let row = |label: &str, detail: String, with: With| Row { label: label.into(), detail, picked: w.with == with };
    let first = [
        row(t("The commit before"), String::new(), With::Before),
        row(t("The files as they are now"), String::new(), With::Now),
    ];
    let others = w.commits.iter().map(|c| {
        let names = if c.names.is_empty() { String::new() } else { format!("({}) ", c.names) };
        row(&format!("{names}{}", c.message), String::from(c.short()), With::Other(c.id.clone()))
    });
    let ids: Vec<String> = w.commits.iter().map(|c| c.id.clone()).collect();
    pick_dialog::show_over(&ui::Window::from_id(w.id), t("Compare With"), first.into_iter().chain(others).collect(), false, move |chosen| {
        let (Some(w), Some(at)) = (this(), chosen.and_then(|c| c.first().copied())) else { return };
        w.with = match at {
            0 => With::Before,
            1 => With::Now,
            _ => ids.get(at - 2).map_or(With::Before, |id| With::Other(id.clone())),
        };
        ask();
    });
}

impl Window {
    fn chosen(&self) -> Option<&Commit> {
        self.commits.get(*self.rows.get(self.grid.selected_row() as usize)?)
    }

    fn question(&self) -> Option<(String, With)> {
        Some((self.chosen()?.id.clone(), self.with.clone()))
    }

    /// Fills the list. The chosen commit stays chosen.
    fn fill(&mut self) {
        let wanted = core::mem::take(&mut self.wanted);
        let before = if wanted.is_empty() { self.chosen().map_or(String::new(), |c| c.id.clone()) } else { wanted };
        let mut buf = [0u8; 256];
        let length = (ui::Control::from_id(self.search.id()).get_text(&mut buf) as usize).min(buf.len());
        let words = core::str::from_utf8(&buf[..length]).unwrap_or("").to_lowercase();
        let fits = |c: &Commit| {
            let all = format!("{} {} {} {}", c.message, c.names, c.author, c.id).to_lowercase();
            words.split_whitespace().all(|word| all.contains(word))
        };
        self.rows = (0..self.commits.len()).filter(|i| fits(&self.commits[*i])).collect();
        let shown: Vec<&Commit> = self.rows.iter().map(|i| &self.commits[*i]).collect();
        let dates: Vec<String> = shown.iter().map(|c| date_time(&anyos_std::timezone::local(c.seconds as _))).collect();
        let data: Vec<Vec<&str>> = shown
            .iter()
            .zip(&dates)
            .map(|(c, date)| Vec::from([c.message.as_str(), c.names.as_str(), c.author.as_str(), date.as_str(), c.short()]))
            .collect();
        self.grid.set_data(&data);
        let row = shown.iter().position(|c| !before.is_empty() && c.id.starts_with(&before)).unwrap_or(0);
        if !shown.is_empty() {
            self.grid.set_selected_row(row as u32);
        }
        ask();
    }

    fn show_actions(&self) {
        let chosen = self.chosen();
        self.with_button.set_enabled(chosen.is_some());
        self.more_button.set_enabled(chosen.is_some());
        self.show_button.set_enabled(self.files.get(self.tree.selected() as usize).is_some());
        let with = match &self.with {
            With::Before => t("Compared with the commit before").into(),
            With::Now => t("Compared with the files now").into(),
            With::Other(id) => tf("Compared with {}", &[&commits::short(id)]),
        };
        let count = if self.files.is_empty() { String::new() } else { format!(" ({})", self.files.len()) };
        if !self.message.is_empty() {
            return self.about.set_text(&self.message);
        }
        self.about.set_text(&if chosen.is_some() { format!("{with}{count}") } else { String::new() });
    }
}
