use alloc::string::String;
use libanyui_client as anyui;

use crate::logic::{
    ai, build, config, debugging, designer, diagnostic_pipeline, diagnostics,
    file_manager, git, project, solution, symbol_index, tasks, testing,
};
use crate::ui::{
    activity_bar, ai_panel, command_palette, editor_view, extensions_panel, git_panel,
    inspector_panel, output_panel, problems_panel, run_panel, search_panel, sidebar, status_bar,
    symbols_panel, welcome_tab,
};

pub struct AppState {
    // Core
    pub file_mgr: file_manager::FileManager,
    pub config: config::Config,
    pub current_project: Option<project::Project>,
    pub solution: Option<solution::SolutionMetadata>,

    // Subsystems
    pub task_mgr: tasks::TaskManager,
    pub testing: testing::Testing,
    pub diagnostics: diagnostics::DiagnosticSet,
    pub symbol_index: symbol_index::SymbolIndex,
    pub assist: crate::logic::assist::Assist,
    pub places: crate::logic::places::Places,
    pub active_completions: alloc::vec::Vec<crate::logic::intellisense::CompletionItem>,
    pub active_completion_prefix: String,
    pub debug: debugging::Debugging,
    pub bookmarks: alloc::vec::Vec<crate::logic::bookmarks::Bookmark>,
    pub machine_panel: crate::ui::machine_panel::MachinePanel,
    pub performance_panel: crate::ui::performance_panel::PerformancePanel,
    pub terminals: crate::ui::terminals::Terminals,
    pub profiling: Option<crate::logic::profiling::Profiling>,
    pub crash_report: Option<crate::logic::crash_report::CrashReport>,
    pub extensions: crate::logic::extensions::Extensions,
    pub webviews: crate::logic::webviews::WebViews,
    pub ai_client: ai::AiClient,

    // Build
    pub build_process: Option<build::BuildProcess>,
    /// Runs when the build before it succeeds.
    /// Folder and name of the app that is installed after its build.
    pub install_after_build: Option<(alloc::string::String, alloc::string::String)>,
    pub run_after_build: Option<tasks::Task>,
    /// Waits for the packages of a Python project.
    pub after_packages: Option<alloc::boxed::Box<dyn Fn()>>,
    /// The running build fills the environment of a Python project.
    pub installs_packages: bool,
    /// The page that the running program serves.
    pub web: crate::logic::web_address::Listener,
    /// The task whose `before` runs now.
    pub next_step: Option<tasks::Task>,
    /// A driver project runs its first build, which loads the anyOS sources.
    pub sources_wanted: bool,
    pub active_task_category: Option<tasks::TaskCategory>,
    pub build_rules: build::BuildRules,
    pub build_timer_id: u32,
    pub build_output_buffer: String,

    // Live analysis
    pub live_check_process: Option<build::BuildProcess>,
    pub live_check: diagnostic_pipeline::LiveCheckState,

    // Git
    pub git_state: git::GitState,
    pub git_process: Option<git::GitProcess>,
    pub git_pending_op: Option<git::GitOp>,
    /// Repository of the running command. The project may change before it ends.
    pub git_running_in: String,
    pub git_timer_id: u32,
    /// Ticks since Git was last asked for changes.
    pub git_idle: u32,
    /// What the user wants from Git once the running command has ended.
    pub git_next: Option<fn()>,
    pub git_sign_ins: crate::logic::git_sign_in::SignIns,
    /// The file whose changes are to be discarded.
    pub git_wanted: Option<git::ChangedFile>,
    /// A pull left conflicts, show the first one.
    pub git_pulled: bool,
    /// The command that leads to the branch the user has chosen.
    pub git_switch: anyos_std::String,
    /// What the next Git command is about.
    pub git_argument: anyos_std::String,
    /// Merges, applies or reverts, see `logic::joins`.
    pub git_join: anyos_std::String,
    pub line_history: crate::logic::line_history::Known,
    pub line_changes: crate::logic::line_changes::LineChanges,
    pub stage_lines: crate::logic::stage_lines::StageLines,
    pub rescue: crate::logic::rescue::Rescue,
    pub text_view: crate::logic::text_view::TextView,
    pub parameters: crate::logic::parameters::Parameters,
    pub peek: crate::logic::peek::Peek,
    pub git_comparison: Option<crate::logic::source_control::Comparison>,
    /// The view shown beside the editor.
    pub sidebar_view: u32,

    // UI panels
    pub editor_view: editor_view::EditorView,
    pub side_editor_view: editor_view::EditorView,
    pub welcome: welcome_tab::WelcomeTab,
    pub sidebar: sidebar::Sidebar,
    pub git_panel: git_panel::GitPanel,
    pub search_panel: search_panel::SearchPanel,
    pub finder: crate::logic::find_in_files::Finder,
    pub run_panel: run_panel::RunPanel,
    pub testing_panel: crate::ui::testing_panel::TestingPanel,
    pub symbols_panel: symbols_panel::SymbolsPanel,
    pub relations: crate::logic::relations::Relations,
    pub relations_panel: crate::ui::relations_panel::RelationsPanel,
    pub ai_panel: ai_panel::AiPanel,
    pub extensions_panel: extensions_panel::ExtensionsPanel,
    pub views_panel: crate::ui::views_panel::ViewsPanel,
    pub output: output_panel::OutputPanel,
    pub problems_panel: problems_panel::ProblemsPanel,
    pub inspector_panel: inspector_panel::InspectorPanel,
    pub status: status_bar::StatusBar,
    pub activity_bar: activity_bar::ActivityBar,
    pub command_palette: command_palette::CommandPalette,
    pub editor_groups_split: anyui::SplitView,
    pub side_file_mgr: file_manager::FileManager,
    pub split_visible: bool,
    /// The user works in the editor beside, not in the main one.
    pub side_active: bool,
    pub panel_ids: [u32; 10],

    pub restoring_session: bool,
    pub title_bar: crate::ui::title_bar::TitleBar,
    pub window: u32,
    pub workbench_split: anyui::SplitView,
    pub sidebar_split: anyui::SplitView,
    pub tools: anyui::ScrollView,

    // Designer interaction state
    pub form_editor: crate::logic::form_editor::FormEditor,
    /// Files with a window that the user wants to see as text.
    pub text_files: alloc::vec::Vec<alloc::string::String>,
    pub window_editor: crate::logic::window_editor::WindowEditor,
    pub selected_storyboard_file: String,
    pub selected_storyboard_segue: String,
}

impl AppState {
    /// Dialogs belong to this window and stay in front of it.
    pub fn main_window(&self) -> anyui::Window {
        anyui::Window::from_id(self.window)
    }

    pub fn fit_workspace(&self) {
        let (w, h) = anyui::Control::from_id(self.window).get_size();
        let editing = self.file_mgr.count() > 0;
        self.status.fit(w, editing);
        if !editing {
            self.welcome
                .fit(h.saturating_sub(28) * self.output.editor_ratio() / 100);
        }
        let inspect = self.config.inspector_visible;
        let width = self.config.inspector_width.clamp(16, 45);
        self.workbench_split
            .set_split_ratio(if inspect { 100 - width } else { 100 });
        self.workbench_split.set_resizable(inspect);
        self.inspector_panel.panel.set_visible(inspect);
        self.command_palette.fit(w, h);
        crate::ui::notice::fit();
    }
}
