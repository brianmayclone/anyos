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
    pub active_completions: alloc::vec::Vec<crate::logic::intellisense::CompletionItem>,
    pub active_completion_prefix: String,
    pub debug: debugging::Debugging,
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
    /// The file whose changes are to be discarded.
    pub git_wanted: Option<git::ChangedFile>,
    /// A pull left conflicts, show the first one.
    pub git_pulled: bool,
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
    pub panel_ids: [u32; 9],

    pub restoring_session: bool,
    pub toolbar: crate::ui::toolbar::AppToolbar,
    pub window: u32,
    pub workbench_split: anyui::SplitView,
    pub sidebar_split: anyui::SplitView,
    pub tools: anyui::ScrollView,

    // Designer interaction state
    pub selected_designer_file: String,
    pub selected_designer_control: String,
    pub selected_storyboard_file: String,
    pub selected_storyboard_segue: String,
    pub pending_designer_event_file: String,
    pub pending_designer_event_x: i32,
    pub pending_designer_event_y: i32,
    pub pending_designer_event_kind: u32,
    pub pending_designer_event_payload: String,
    pub designer_event_timer_id: u32,
    pub designer_drag_file: String,
    pub designer_drag_control: String,
    pub designer_drag_mode: u32,
    pub designer_drag_start_x: i32,
    pub designer_drag_start_y: i32,
    pub designer_drag_orig_x: i32,
    pub designer_drag_orig_y: i32,
    pub designer_drag_orig_w: u32,
    pub designer_drag_orig_h: u32,
    pub designer_drag_moved: bool,
    pub designer_undo: alloc::vec::Vec<DesignerHistoryEntry>,
    pub designer_redo: alloc::vec::Vec<DesignerHistoryEntry>,
    pub designer_clipboard: Option<designer::DesignerControl>,
}

pub struct DesignerHistoryEntry {
    pub label: String,
    pub file_path: String,
    pub before: designer::DesignerDocument,
    pub after: designer::DesignerDocument,
    pub selected_before: String,
    pub selected_after: String,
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
                .fit(h.saturating_sub(72) * self.output.editor_ratio() / 100);
        }
        self.toolbar.fit(
            w,
            self.current_project.is_some(),
            self.current_project
                .as_ref()
                .is_some_and(|p| p.dotnet.is_some()),
            self.current_project
                .as_ref()
                .is_some_and(|p| p.project_type != crate::logic::project::ProjectType::Generic)
                || !self.task_mgr.tasks.is_empty(),
            self.build_process.is_some() || self.debug.active(),
            self.debug.active().then(|| self.debug.stopped()),
        );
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
