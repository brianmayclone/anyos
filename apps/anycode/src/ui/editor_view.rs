use alloc::string::String;
use alloc::vec::Vec;
use libanyui_client as ui;

use crate::logic::config::Config;
use crate::logic::designer;
use crate::logic::storyboard;
use crate::ui::designer_surface::DesignerSurface;
use crate::ui::window_surface::WindowSurface;
use crate::ui::storyboard_surface::StoryboardSurface;
use crate::util::{path, syntax_map};

/// Row height of the suggestion list.
const ROW_HEIGHT: u32 = 26;

/// UI wrapper for a single open editor tab.
/// Colours that an extension brings.
pub struct Theme {
    /// Background, text, selection, current line, line numbers. 0 is ours.
    pub editor: [u32; 5],
    /// Lines for a syntax file.
    pub kinds: String,
}

static mut THEME: Option<Theme> = None;

fn theme() -> &'static mut Option<Theme> {
    unsafe { &mut *core::ptr::addr_of_mut!(THEME) }
}

/// Shows all open files in other colours.
pub fn set_theme(new: Option<Theme>) {
    *theme() = new;
    recolor();
}

/// Gives the open files the colours that hold now.
pub fn recolor() {
    let s = crate::app();
    for (i, file) in s.file_mgr.files.iter().enumerate() {
        if let Some(editor) = s.editor_view.editor_widget(i) {
            color(editor, &file.path, &s.config.syntax_dir);
        }
    }
    super::notebook_view::recolor();
    super::database_view::recolor();
    for (i, file) in s.side_file_mgr.files.iter().enumerate() {
        if let Some(editor) = s.side_editor_view.editor_widget(i) {
            color(editor, &file.path, &s.config.syntax_dir);
        }
    }
}

pub fn color(editor: &ui::TextEditor, file_path: &str, syntax_dir: &str) {
    let theme = theme().as_ref();
    // Those of the old theme. The extension host sends new ones.
    editor.set_line_colors(0, u32::MAX, &[]);
    editor.set_palette(theme.map_or([0; 5], |x| x.editor));
    let Some(file) = syntax_map::syntax_for_filename(syntax_dir, path::basename(file_path)) else {
        return;
    };
    if let Ok(mut syntax) = anyos_std::fs::read_to_vec(&file) {
        // Syntax files are shared with dark-only tools. The parser honors the
        // last assignment, so colours of our own follow.
        syntax.extend_from_slice(match theme {
            Some(theme) => theme.kinds.as_bytes(),
            None if ui::get_theme() == 1 => b"\nkeyword_color=0xFF7D329C\ntype_color=0xFF086F83\nbuiltin_color=0xFF965315\nstring_color=0xFF9B401F\ncomment_color=0xFF4F785B\nnumber_color=0xFF2255B8\noperator_color=0xFF4A5E75\n",
            None => b"\nkeyword_color=0xFFC9A3FF\ntype_color=0xFF75D4CB\nbuiltin_color=0xFFFFCC83\nstring_color=0xFFAEDE91\ncomment_color=0xFF86A395\nnumber_color=0xFFFFAC7F\noperator_color=0xFF92C7F5\n",
        });
        editor.load_syntax_from_bytes(&syntax);
    }
}

enum EditorTab {
    Text { editor: ui::TextEditor },
    Designer { surface: DesignerSurface },
    Window { surface: WindowSurface },
    Storyboard { surface: StoryboardSurface },
    Image { panel: ui::View },
    /// A page of an extension. It belongs to `webviews`.
    Page { panel: ui::View },
    /// Belongs to `database_view`.
    Database { id: u32, panel: ui::View },
    /// Belongs to `notebook_view`.
    Notebook { id: u32, panel: ui::View },
}

/// Manages the tab bar and TextEditor instances (UI layer).
pub struct EditorView {
    pub tab_bar: ui::TabBar,
    /// For usual tabs and for pinned ones.
    pub tab_menus: [ui::ContextMenu; 2],
    pub panel: ui::View,
    pub context_menu: ui::ContextMenu,
    /// The one beside the main editor, see `logic::side_editor`.
    pub beside: bool,
    pub completion_panel: ui::Card,
    pub completion_list: ui::TreeView,
    pub completion_detail: ui::Label,
    pub parameter_hint: super::parameter_hint::ParameterHint,
    pub definition: super::definition_card::DefinitionCard,
    /// Entries of the open suggestion list, 0 while it is closed.
    completions: core::cell::Cell<u32>,
    pub conflict_bar: super::conflict_bar::ConflictBar,
    pub find_bar: ui::FindBar,
    breadcrumb_bar: ui::View,
    breadcrumb_label: ui::Label,
    line_history: ui::Label,
    design: ui::PlainButton,
    back: ui::PlainButton,
    forward: ui::PlainButton,
    editors: Vec<EditorTab>,
}

impl EditorView {
    /// Create the editor view with a tab bar and editor panel.
    pub fn new(_config: &Config) -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_color(tc.editor_bg);

        let tab_bar = ui::TabBar::new("");
        tab_bar.set_dock(ui::DOCK_TOP);
        tab_bar.set_size(600, 38);
        tab_bar.set_color(tc.toolbar_bg);
        panel.add(&tab_bar);
        let tab_menus = ["Pin Tab", "Unpin Tab"].map(|pin| {
            let items = ["Close", "Close Others", "Close Saved", "Close All", "-", pin, "Copy Path"].map(anyos_std::i18n::t);
            let menu = ui::ContextMenu::new(&items.join("|"));
            panel.add(&menu);
            menu
        });

        let breadcrumb_bar = ui::View::new();
        breadcrumb_bar.set_dock(ui::DOCK_TOP);
        breadcrumb_bar.set_size(600, 32);
        breadcrumb_bar.set_color(tc.editor_bg);
        panel.add(&breadcrumb_bar);

        let breadcrumb_accent = ui::View::new();
        breadcrumb_accent.set_dock(ui::DOCK_BOTTOM);
        breadcrumb_accent.set_size(600, 1);
        breadcrumb_accent.set_color(tc.separator);
        breadcrumb_bar.add(&breadcrumb_accent);

        let design = ui::PlainButton::new("");
        design.set_dock(ui::DOCK_RIGHT);
        design.set_size(28, 26);
        design.set_margin(0, 2, 8, 2);
        design.set_system_icon("layout", ui::IconType::Outline, tc.text, 18);
        design.set_tooltip(anyos_std::i18n::t("Show as window"));
        design.set_visible(false);
        design.on_click(|_| crate::logic::commands::design_current_file());
        breadcrumb_bar.add(&design);

        let line_history = ui::Label::new("");
        line_history.set_dock(ui::DOCK_RIGHT);
        line_history.set_margin(8, 7, 12, 7);
        line_history.set_font_size(12);
        line_history.set_text_align(ui::TEXT_ALIGN_RIGHT);
        line_history.set_text_color(tc.text_secondary);
        line_history.set_visible(false);
        line_history.on_click(|_| crate::logic::line_history::open_commit());
        breadcrumb_bar.add(&line_history);

        // Back stands left of Forward, as in the Finder.
        let way = |icon, margin, back| {
            let button = ui::PlainButton::new("");
            button.set_dock(ui::DOCK_LEFT);
            button.set_size(28, 26);
            button.set_margin(margin, 2, 0, 2);
            button.set_system_icon(icon, ui::IconType::Outline, tc.text, 18);
            button.set_enabled(false);
            button.on_click(move |_| crate::logic::commands::go_back(back));
            breadcrumb_bar.add(&button);
            button
        };
        let back = way("chevron-left", 8, true);
        let forward = way("chevron-right", 2, false);

        let breadcrumb_label = ui::Label::new(anyos_std::i18n::t("No file open"));
        breadcrumb_label.set_dock(ui::DOCK_FILL);
        breadcrumb_label.set_margin(8, 7, 12, 7);
        breadcrumb_label.set_size(560, 15);
        breadcrumb_label.set_font_size(13);
        breadcrumb_label.set_text_color(tc.text_secondary);
        breadcrumb_bar.add(&breadcrumb_label);

        let conflict_bar = super::conflict_bar::ConflictBar::new();
        panel.add(&conflict_bar.panel);

        let find_bar = ui::FindBar::new();
        panel.add(&find_bar);

        let context_menu = ui::ContextMenu::new(
            anyos_std::i18n::t("Complete Word|Go to Definition|Show Definition Here|Fold Block|Cut|Copy|Paste|Select All|Explain with AI"),
        );
        panel.add(&context_menu);

        let definition = super::definition_card::DefinitionCard::new(&panel);
        let parameter_hint = super::parameter_hint::ParameterHint::new(&panel);
        let completion_panel = ui::Card::new();
        completion_panel.set_size(400, 252);
        completion_panel.set_color(tc.sidebar_bg);
        completion_panel.set_visible(false);
        panel.add(&completion_panel);

        let completion_detail = ui::Label::new("");
        completion_detail.set_dock(ui::DOCK_BOTTOM);
        completion_detail.set_size(400, 18);
        completion_detail.set_font_size(11);
        completion_detail.set_text_color(tc.text_secondary);
        completion_detail.set_margin(12, 2, 10, 6);
        completion_panel.add(&completion_detail);

        let completion_list = ui::TreeView::new(400, 220);
        completion_list.set_indent_width(0);
        completion_list.set_row_height(ROW_HEIGHT);
        completion_list.set_dock(ui::DOCK_FILL);
        completion_list.set_color(tc.sidebar_bg);
        completion_list.set_margin(4, 4, 4, 4);
        completion_panel.add(&completion_list);

        Self {
            tab_bar,
            tab_menus,
            panel,
            context_menu,
            beside: false,
            completion_panel,
            completion_list,
            completions: core::cell::Cell::new(0),
            completion_detail,
            parameter_hint,
            definition,
            conflict_bar,
            find_bar,
            breadcrumb_bar,
            breadcrumb_label,
            line_history,
            design,
            back,
            forward,
            editors: Vec::new(),
        }
    }

    /// Create a new TextEditor for an opened file and add it to the panel.
    /// Returns the editor index.
    pub fn create_editor(
        &mut self,
        file_path: &str,
        content: Option<&[u8]>,
        config: &Config,
    ) -> usize {
        // Hide current active editor
        if let Some(last) = self.editors.last() {
            last.set_visible(false);
        }

        if designer::may_be_form(file_path) && !crate::logic::design::is_text(file_path) {
            if let Some(doc) = designer::load_designer(file_path) {
                let surface = DesignerSurface::new(file_path, doc);
                self.panel.add(&surface.panel);
                let idx = self.editors.len();
                self.editors.push(EditorTab::Designer { surface });
                return idx;
            }
        }

        if let Some(doc) = crate::logic::window_editor::load(file_path) {
            let surface = WindowSurface::new(file_path, doc);
            self.panel.add(&surface.panel);
            self.editors.push(EditorTab::Window { surface });
            return self.editors.len() - 1;
        }

        if storyboard::is_storyboard_file(file_path) {
            if let Some(doc) = storyboard::load_storyboard(file_path) {
                let surface = StoryboardSurface::new(file_path, doc);
                self.panel.add(&surface.panel);
                let idx = self.editors.len();
                self.editors.push(EditorTab::Storyboard { surface });
                return idx;
            }
        }

        if !self.beside && crate::logic::databases::is_database(file_path) {
            let (id, panel) = super::database_view::open(file_path);
            self.panel.add(&panel);
            self.editors.push(EditorTab::Database { id, panel });
            return self.editors.len() - 1;
        }

        if !self.beside && crate::logic::notebooks::is_notebook(file_path) {
            if let Some((id, panel)) = super::notebook_view::open(file_path, content.unwrap_or(&[])) {
                self.panel.add(&panel);
                self.editors.push(EditorTab::Notebook { id, panel });
                return self.editors.len() - 1;
            }
        }

        if is_image_file(file_path) {
            let image_panel = self.create_image_viewer(file_path, content);
            let idx = self.editors.len();
            self.editors.push(EditorTab::Image { panel: image_panel });
            return idx;
        }

        let editor = ui::TextEditor::new(600, 400);
        editor.set_dock(ui::DOCK_FILL);
        editor.set_margin(0, 6, 4, 0);
        config.apply_to_file(&editor, file_path);
        editor.set_read_only(self.beside && !crate::logic::side_editor::can_write(file_path));
        editor.set_reads_with_caret(true);
        editor.set_context_menu(&self.context_menu);

        // Load content
        if let Some(data) = content {
            editor.set_text_bytes(data);
        }

        color(&editor, file_path, &config.syntax_dir);

        self.panel.add(&editor);

        let idx = self.editors.len();
        self.editors.push(EditorTab::Text { editor });

        // Wire text-changed event for modification tracking
        match self.beside {
            true => crate::ui::events::wire_side_editor(idx),
            false => crate::ui::events::wire_editor_text_changed(idx),
        }

        idx
    }

    /// Adds a tab for a page of an extension.
    pub fn add_page(&mut self, panel: &ui::View) {
        panel.set_visible(false);
        self.panel.add(panel);
        self.editors.push(EditorTab::Page { panel: panel.clone() });
    }

    fn create_image_viewer(&self, file_path: &str, content: Option<&[u8]>) -> ui::View {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.editor_bg);

        let header = ui::View::new();
        header.set_dock(ui::DOCK_TOP);
        header.set_size(600, 34);
        header.set_color(tc.toolbar_bg);
        panel.add(&header);

        let title = ui::Label::new(path::basename(file_path));
        title.set_position(12, 7);
        title.set_size(360, 18);
        title.set_font_size(12);
        title.set_text_color(tc.text);
        header.add(&title);

        let image = ui::ImageView::new(800, 520);
        image.set_dock(ui::DOCK_FILL);
        image.set_scale_mode(ui::SCALE_FIT);
        image.set_color(tc.editor_bg);
        if let Some(data) = content {
            image.load_from_bytes(data);
        } else {
            image.load_from_file(file_path);
        }
        panel.add(&image);

        let (w, h) = image.image_size();
        let meta = if w > 0 && h > 0 {
            alloc::format!("{} x {}", w, h)
        } else {
            String::from("Image preview")
        };
        let subtitle = ui::Label::new(&meta);
        subtitle.set_position(388, 7);
        subtitle.set_size(190, 18);
        subtitle.set_font_size(11);
        subtitle.set_text_color(tc.text_secondary);
        header.add(&subtitle);

        self.panel.add(&panel);
        panel
    }

    /// Shows a tab without giving it the keys.
    pub fn show_tab(&self, index: usize) {
        for (i, tab) in self.editors.iter().enumerate() {
            tab.set_visible(i == index);
        }
        self.tab_bar.set_state(index as u32);
    }

    /// Switch to a specific editor tab (hide others, show this one).
    pub fn set_active(&self, index: usize) {
        self.show_tab(index);
        crate::app().side_active = self.beside;
        self.find_bar.attach(self.editor_widget(index));
        if let Some(EditorTab::Text { editor }) = self.editors.get(index) {
            editor.focus();
        }
        if let Some(EditorTab::Database { id, .. }) = self.editors.get(index) {
            if let Some(view) = super::database_view::of(*id) {
                view.focus();
            }
        }
        if let Some(EditorTab::Notebook { id, .. }) = self.editors.get(index) {
            if let Some(view) = super::notebook_view::of(*id) {
                view.focus_chosen();
            }
        }
    }

    /// Remove an editor tab at the given index.
    pub fn remove_editor(&mut self, index: usize) {
        if index < self.editors.len() {
            self.find_bar.attach(None);
            self.editors[index].remove();
            self.editors.remove(index);
        }
    }

    pub fn move_editor(&mut self, from: usize, to: usize) {
        if from.max(to) < self.editors.len() {
            let editor = self.editors.remove(from);
            self.editors.insert(to, editor);
        }
    }

    /// Update the tab bar labels.
    pub fn update_tab_labels(&self, labels: &str, active: usize) {
        self.tab_bar.set_text(labels);
        if !self.beside {
            self.tab_bar.set_pinned(crate::app().file_mgr.pinned() as u32, &self.tab_menus[1]);
        }
        self.tab_bar.set_state(active as u32);
        for (i, label) in labels.split('|').filter(|l| !l.is_empty()).enumerate() {
            let name = label.trim_end_matches(" *");
            let tc = ui::theme::colors();
            let (glyph, tint) = match self.editors.get(i) {
                Some(EditorTab::Page { .. }) => ("browser", tc.accent),
                _ => super::sidebar::file_symbol(name).unwrap_or(("file-text", tc.text_secondary)),
            };
            if let Some(icon) = ui::Icon::system(glyph, ui::IconType::Outline, tint, 16) {
                self.tab_bar
                    .set_tab_icon(i as u32, &icon.pixels, icon.width, icon.height);
            }
        }
    }

    /// Whether there are places to go back and forward to.
    /// Names the ways back and forward with their keys.
    pub fn name_ways(&self, keys: impl Fn(u32) -> String) {
        for (button, name, command) in [(&self.back, "Back", 239), (&self.forward, "Forward", 240)] {
            let (name, keys) = (anyos_std::i18n::t(name), keys(command));
            button.set_tooltip(&if keys.is_empty() { String::from(name) } else { alloc::format!("{} ({})", name, keys) });
        }
    }

    pub fn set_ways(&self, back: bool, forward: bool) {
        self.back.set_enabled(back);
        self.forward.set_enabled(forward);
    }

    /// Says who changed the line, with more in the tooltip. In a narrow editor
    /// the path is more important.
    pub fn show_line_history(&self, texts: Option<(&str, &str)>, new: bool) {
        let width = self.panel.get_size().0;
        let texts = texts.filter(|_| width >= 520);
        self.line_history.set_visible(texts.is_some());
        if let Some((text, tooltip)) = texts {
            let most = (width / 2).min(560).min(ui::measure_text(text, 0, 12).0 + 6);
            if self.line_history.get_size().0 != most {
                self.line_history.set_size(most, 15);
            }
            if new {
                self.line_history.set_text(text);
                self.line_history.set_tooltip(tooltip);
            }
        }
    }

    /// Makes this the editor beside. The ways back and forward are those of
    /// the main one.
    pub fn put_beside(&mut self) {
        self.beside = true;
        self.back.set_visible(false);
        self.forward.set_visible(false);
    }

    pub fn set_breadcrumb(&self, text: &str) {
        self.breadcrumb_label.set_tooltip(text);
        let path = text.trim_start_matches('/');
        let trail = path.replace('/', "   ›   ");
        self.breadcrumb_label.set_text(&trail);
        self.breadcrumb_bar.set_visible(!text.is_empty());
        self.design.set_visible(false);
    }

    /// Offers the way back from the text of a window to the window.
    pub fn offer_design(&self, index: usize, path: &str) {
        self.design.set_visible(matches!(self.editors.get(index), Some(EditorTab::Text { .. })) && crate::logic::design::window_of(path).is_some());
    }

    pub fn apply_config(&self, config: &Config, files: &crate::logic::file_manager::FileManager) {
        for (tab, file) in self.editors.iter().zip(&files.files) {
            if let EditorTab::Text { editor } = tab {
                config.apply_to_file(editor, &file.path);
            }
        }
        super::notebook_view::recolor();
    }

    pub fn is_text_editor(&self, index: usize) -> bool {
        matches!(self.editors.get(index), Some(EditorTab::Text { .. }))
    }

    /// Opens the list below the caret of the given editor, or above it when
    /// there is more room.
    pub fn show_completions(&self, index: usize, items: &[(&str, u32, &str)], detail: &str) {
        let Some(editor) = self.editor_widget(index) else {
            return;
        };
        let count = items.len() as u32;
        let rows = count.clamp(1, 9);
        let detail_height = if detail.is_empty() { 0 } else { 26 };
        let (w, h) = (400, rows * ROW_HEIGHT + 12 + detail_height);
        let (ex, ey) = editor.get_position();
        let (cx, cy) = editor.caret_position();
        let (pw, ph) = self.panel.get_size();
        let x = (ex + cx).min(pw as i32 - w as i32 - 8).max(0);
        let below = ey + cy + 2;
        let line = 24;
        let y = if below + h as i32 > ph as i32 && ey + cy > ph as i32 / 2 {
            (below - line - h as i32 - 4).max(0)
        } else {
            below
        };
        self.completion_panel.set_position(x, y);
        self.completion_panel.set_size(w, h);
        self.completion_list.clear();
        for (icon, tint, label) in items {
            let node = self.completion_list.add_root(label);
            if let Some(icon) = ui::Icon::system(icon, ui::IconType::Outline, *tint, 16) {
                self.completion_list
                    .set_node_icon(node, &icon.pixels, icon.width, icon.height);
            }
        }
        self.completion_list.set_selected(0);
        self.completion_detail.set_visible(!detail.is_empty());
        self.completion_detail.set_text(detail);
        self.completion_panel.set_visible(true);
        self.completion_panel.bring_to_front();
        self.completions.set(count);
        editor.set_suggesting(true);
    }

    pub fn completion_count(&self) -> u32 {
        self.completions.get()
    }

    pub fn hide_completions(&self) {
        self.completions.set(0);
        self.completion_panel.set_visible(false);
        for tab in &self.editors {
            if let EditorTab::Text { editor } = tab {
                editor.set_suggesting(false);
            }
        }
    }

    pub fn set_completion_detail(&self, detail: &str) {
        self.completion_detail.set_text(detail);
    }

    /// Get the text content of an editor at the given index.
    pub fn get_editor_text(&self, index: usize, buf: &mut [u8]) -> u32 {
        if let Some(tab) = self.editors.get(index) {
            match tab {
                EditorTab::Text { editor } => editor.get_text(buf),
                _ => 0,
            }
        } else {
            0
        }
    }

    /// Get cursor position of the active editor.
    pub fn get_cursor(&self, index: usize) -> (u32, u32) {
        if let Some(tab) = self.editors.get(index) {
            match tab {
                EditorTab::Text { editor } => editor.cursor(),
                _ => (0, 0),
            }
        } else {
            (0, 0)
        }
    }

    /// Get the active editor's TextEditor widget (for event wiring).
    pub fn index_of(&self, id: u32) -> Option<usize> {
        self.editors.iter().position(
            |tab| matches!(tab, EditorTab::Text { editor } if ui::Widget::id(editor) == id),
        )
    }

    pub fn editor_widget(&self, index: usize) -> Option<&ui::TextEditor> {
        self.editors.get(index).and_then(|tab| match tab {
            EditorTab::Text { editor } => Some(editor),
            _ => None,
        })
    }

    /// Get the count of editor tabs.
    pub fn count(&self) -> usize {
        self.editors.len()
    }

    pub fn designer_surface(&mut self, file_path: &str) -> Option<&mut DesignerSurface> {
        self.editors.iter_mut().find_map(|tab| match tab {
            EditorTab::Designer { surface } if surface.file_path() == file_path => Some(surface),
            _ => None,
        })
    }

    pub fn window_surface(&mut self, file_path: &str) -> Option<&mut WindowSurface> {
        self.editors.iter_mut().find_map(|tab| match tab {
            EditorTab::Window { surface } if surface.file_path() == file_path => Some(surface),
            _ => None,
        })
    }

    pub fn refresh_storyboards_for_designer(&self, designer_path: &str) {
        for tab in &self.editors {
            if let EditorTab::Storyboard { surface } = tab {
                surface.refresh_if_uses_designer(designer_path);
            }
        }
    }

    pub fn refresh_storyboards(&self) {
        for tab in &self.editors {
            if let EditorTab::Storyboard { surface } = tab {
                surface.refresh_from_disk();
            }
        }
    }
}

impl EditorTab {
    fn set_visible(&self, visible: bool) {
        match self {
            EditorTab::Text { editor } => editor.set_visible(visible),
            EditorTab::Designer { surface } => surface.set_visible(visible),
            EditorTab::Window { surface } => surface.panel.set_visible(visible),
            EditorTab::Storyboard { surface } => surface.set_visible(visible),
            EditorTab::Image { panel } | EditorTab::Page { panel } | EditorTab::Database { panel, .. } | EditorTab::Notebook { panel, .. } => panel.set_visible(visible),
        }
    }

    fn remove(&self) {
        match self {
            EditorTab::Text { editor } => editor.remove(),
            EditorTab::Designer { surface } => surface.remove(),
            EditorTab::Window { surface } => surface.panel.remove(),
            EditorTab::Storyboard { surface } => surface.remove(),
            EditorTab::Image { panel } => panel.remove(),
            EditorTab::Page { .. } => {}
            EditorTab::Notebook { id, .. } => super::notebook_view::close(*id),
            EditorTab::Database { id, .. } => super::database_view::close(*id),
        }
    }
}

fn is_image_file(file_path: &str) -> bool {
    let lower = path::basename(file_path).to_ascii_lowercase();
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".gif")
        || lower.ends_with(".bmp")
        || lower.ends_with(".ico")
        || lower.ends_with(".webp")
}

impl Config {
    /// Apply configuration to a TextEditor instance.
    pub fn apply_to_editor(&self, editor: &ui::TextEditor) {
        editor.set_editor_font(self.font_id, self.font_size);
        editor.set_line_height(self.line_height);
        editor.set_tab_width(self.tab_width);
        editor.set_show_line_numbers(self.show_line_numbers);
        editor.set_show_blanks(self.show_blanks);
        editor.set_wraps(self.word_wrap);
        editor.set_keeps_headings(self.block_headings);
        editor.set_overview(true);
        editor.set_wheel_zooms(true);
        editor.set_app_keys(&self.app_keys);
    }

    /// The rules of the project come before the settings.
    pub fn apply_to_file(&self, editor: &ui::TextEditor, file: &str) {
        self.apply_to_editor(editor);
        let rules = crate::logic::editorconfig::of_file(file);
        editor.set_tab_width(rules.width(self.tab_width));
        editor.set_indents_with_tabs(rules.tabs);
    }
}
