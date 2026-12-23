use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use libanyui_client as ui;

/// Numbers from here on belong to extensions.
pub const EXTENSIONS: u32 = 10_000;

/// A command in the palette.
#[derive(Clone)]
pub struct PaletteCommand {
    pub id: u32,
    pub label: String,
    pub category: String,
    pub shortcut: String,
}

#[derive(Clone)]
struct PaletteFile {
    display: String,
    path: String,
}

#[derive(Clone, Copy, PartialEq)]
pub enum PaletteMode {
    Commands,
    Files,
    Projects,
}

pub struct CommandPalette {
    pub overlay: ui::View,
    palette: ui::View,
    pub input_field: ui::TextField,
    pub list: ui::TreeView,
    title_label: ui::Label,
    hint_label: ui::Label,
    commands: Vec<PaletteCommand>,
    files: Vec<PaletteFile>,
    projects: Vec<String>,
    /// So many of them were used recently, the next one was typed.
    recent: usize,
    filtered: Vec<usize>,
    mode: PaletteMode,
    pub visible: bool,
}

impl CommandPalette {
    pub fn new(parent: &ui::Window) -> Self {
        let tc = ui::theme::colors();

        let overlay = ui::View::new();
        overlay.set_dock(ui::DOCK_FILL);
        overlay.set_color(0x80000000);
        overlay.set_visible(false);
        parent.add(&overlay);

        let palette = ui::View::new();
        palette.set_size(640, 420);
        palette.set_color(tc.sidebar_bg);
        overlay.add(&palette);

        let title_bar = ui::View::new();
        title_bar.set_dock(ui::DOCK_TOP);
        title_bar.set_size(672, 36);
        title_bar.set_color(tc.editor_bg);
        palette.add(&title_bar);

        let title_label = ui::Label::new(anyos_std::i18n::t("Command Palette"));
        title_label.set_position(14, 9);
        title_label.set_font_size(14);
        title_label.set_text_color(tc.text);
        title_bar.add(&title_label);

        let input_field = ui::TextField::new();
        input_field.set_dock(ui::DOCK_TOP);
        input_field.set_size(672, 36);
        input_field.set_margin(10, 8, 10, 0);
        input_field.set_font(4);
        input_field.set_font_size(14);
        input_field.set_color(tc.control_bg);
        input_field.set_text_color(tc.text);
        input_field.set_placeholder(anyos_std::i18n::t("> Type a command..."));
        palette.add(&input_field);

        let hint_bar = ui::View::new();
        hint_bar.set_dock(ui::DOCK_TOP);
        hint_bar.set_size(672, 28);
        hint_bar.set_color(tc.sidebar_bg);
        palette.add(&hint_bar);

        let hint_label = ui::Label::new(anyos_std::i18n::t("Ctrl+Shift+P for commands"));
        hint_label.set_position(14, 6);
        // Other texts follow, so the first one must not set the width.
        hint_label.set_size(600, 16);
        hint_label.set_font_size(11);
        hint_label.set_text_color(tc.text_secondary);
        hint_bar.add(&hint_label);

        let sep = ui::View::new();
        sep.set_dock(ui::DOCK_TOP);
        sep.set_size(672, 1);
        sep.set_color(tc.tab_border_active);
        palette.add(&sep);

        let list = ui::TreeView::new(672, 336);
        list.set_dock(ui::DOCK_FILL);
        list.set_indent_width(0);
        list.set_row_height(28);
        palette.add(&list);

        let mut cp = Self {
            overlay,
            palette,
            input_field,
            list,
            title_label,
            hint_label,
            commands: Vec::new(),
            files: Vec::new(),
            projects: Vec::new(),
            recent: 0,
            filtered: Vec::new(),
            mode: PaletteMode::Commands,
            visible: false,
        };
        cp.register_commands();
        cp
    }

    pub fn fit(&self, width: u32, height: u32) {
        let w = width.saturating_sub(114).clamp(236, 640);
        let h = height.saturating_sub(116).clamp(148, 420);
        // Snap the list to a whole number of rows.
        let h = 109 + (h.saturating_sub(109) / 28) * 28;
        self.palette.set_size(w, h);
        self.palette
            .set_position((width.saturating_sub(48 + w) / 2) as i32, 18);
    }

    fn register_commands(&mut self) {
        let cmds = [
            (100, "New Item", "File", ""),
            (99, "New File", "File", "Ctrl+N"),
            (108, "New Project", "File", ""),
            (109, "New Storyboard / Workflow", "File", ""),
            (101, "Open Folder", "File", "Ctrl+O"),
            (213, "Open With...", "File", ""),
            (102, "Save", "File", "Ctrl+S"),
            (214, "Save As...", "File", ""),
            (103, "Save All", "File", "Ctrl+Shift+S"),
            (104, "Close Tab", "File", "Ctrl+W"),
            (105, "Split Editor Right", "View", "Ctrl+\\"),
            (106, "Open Active File to Side", "View", ""),
            (107, "Open Recent Project", "File", ""),
            (110, "Build", "Build", "F7"),
            (111, "Run", "Build", "F5"),
            (112, "Test", "Build", ""),
            (113, "Check", "Build", ""),
            (114, "Clean", "Build", ""),
            (115, "Stop", "Build", "Shift+F5"),
            (150, "Manage Packages", "Build", ""),
            (215, "Find...", "Code", "Ctrl+F"),
            (216, "Replace...", "Code", "Ctrl+H"),
            (170, "Quick Actions...", "Code", "Ctrl+."),
            (171, "Go to Definition", "Code", "F12"),
            (207, "Go to Line...", "Code", "Ctrl+G"),
            (172, "Find All References", "Code", "Shift+F12"),
            (173, "Rename...", "Code", "F2"),
            (174, "Format Document", "Code", ""),
            (189, "Design Form from This File", "Code", ""),
            (175, "Restart Language Server", "Code", ""),
            (176, "Install Tools...", "Build", ""),
            (177, "Drivers on This Computer...", "Build", ""),
            (141, "Configuration: Debug", "Build", ""),
            (142, "Configuration: Release", "Build", ""),
            (144, "Debug: Start Debugging", "Debug", "F5"),
            (145, "Debug: Toggle Breakpoint", "Debug", "F9"),
            (146, "Debug: Continue", "Debug", "F5"),
            (147, "Debug: Pause", "Debug", ""),
            (148, "Debug: Step Over", "Debug", "F10"),
            (180, "Debug: Step Into", "Debug", "F11"),
            (181, "Debug: Step Out", "Debug", "Shift+F11"),
            (182, "Debug: Run to Cursor", "Debug", "Ctrl+F10"),
            (186, "Debug: Restart", "Debug", "Ctrl+Shift+F5"),
            (183, "Debug: Breakpoint Condition...", "Debug", ""),
            (184, "Debug: Remove All Breakpoints", "Debug", ""),
            (185, "Debug: Program and Arguments...", "Debug", ""),
            (187, "Debug: Attach to Running Program...", "Debug", ""),
            (188, "Debug: Record Performance", "Debug", ""),
            (116, "Analyze Active File", "Analyze", ""),
            (117, "Restart Live Analysis", "Analyze", ""),
            (118, "Clear Problems", "Analyze", ""),
            (119, "Next Problem", "Analyze", "F8"),
            (143, "IntelliSense: Rebuild Symbol Index", "Analyze", ""),
            (137, "Error List: Show All", "Analyze", ""),
            (138, "Error List: Errors Only", "Analyze", ""),
            (139, "Error List: Warnings Only", "Analyze", ""),
            (140, "Error List: Current File", "Analyze", ""),
            (120, "Show Explorer", "View", ""),
            (121, "Show Source Control", "View", ""),
            (122, "Show Search", "View", "Ctrl+Shift+F"),
            (123, "Show Run and Debug", "View", ""),
            (124, "Show Outline", "View", ""),
            (125, "Show Extensions", "View", ""),
            (126, "Show AI Assistant", "View", "Ctrl+Shift+A"),
            (127, "Show Output", "View", ""),
            (128, "Show Problems", "View", ""),
            (129, "Show Terminal", "View", "Ctrl+`"),
            (208, "New Terminal", "View", ""),
            (209, "Show Tests", "View", ""),
            (210, "Run Failed Tests", "Test", ""),
            (211, "Run All Tests with Coverage", "Test", ""),
            (212, "Hide Coverage", "Test", ""),
            (149, "Show Debug Console", "View", ""),
            (130, "AI: Explain Code", "AI", ""),
            (131, "AI: Refactor Code", "AI", ""),
            (132, "AI: Fix Code", "AI", ""),
            (133, "AI: Generate Code", "AI", ""),
            (134, "AI: Generate Tests", "AI", ""),
            (135, "AI: Review Code", "AI", ""),
            (136, "Previous Problem", "Analyze", "Shift+F8"),
            (160, "Preferences: Open Settings", "Settings", "Ctrl+,"),
            (161, "Preferences: AI Settings", "Settings", ""),
            (201, "Extensions: Settings", "Extensions", ""),
            (202, "Extensions: Show Output...", "Extensions", ""),
            (203, "Extensions: Install from File...", "Extensions", ""),
            (206, "Debug with Extension...", "Debug", ""),
            (205, "Extensions: Colour Theme...", "Extensions", ""),
            (204, "Extensions: Restart", "Extensions", ""),
            (199, "About anyOS Code", "Help", ""),
        ];

        for (id, label, category, shortcut) in cmds {
            self.commands.push(PaletteCommand {
                id,
                label: String::from(label),
                category: String::from(category),
                shortcut: String::from(shortcut),
            });
        }
    }

    /// Commands of extensions follow our own. The number is their index.
    pub fn set_extension_commands(&mut self, commands: Vec<(String, String)>) {
        self.commands.retain(|c| c.id < EXTENSIONS);
        for (i, (label, category)) in commands.into_iter().enumerate() {
            self.commands.push(PaletteCommand {
                id: EXTENSIONS + i as u32,
                label,
                category,
                shortcut: String::new(),
            });
        }
    }

    pub fn show_commands(&mut self) {
        self.mode = PaletteMode::Commands;
        self.visible = true;
        self.overlay.set_visible(true);
        self.title_label.set_text(anyos_std::i18n::t("Command Palette"));
        self.hint_label
            .set_text(anyos_std::i18n::t("Run editor, workspace and AI commands"));
        self.input_field.set_placeholder(anyos_std::i18n::t("> Type a command..."));
        self.input_field.set_text("");
        self.input_field.focus();
        self.update_list("");
    }

    pub fn show_files(&mut self, root: Option<&str>) {
        self.mode = PaletteMode::Files;
        self.visible = true;
        self.overlay.set_visible(true);
        self.title_label.set_text(anyos_std::i18n::t("Quick Open"));
        self.hint_label
            .set_text(anyos_std::i18n::t("Jump to files in the current workspace"));
        self.input_field
            .set_placeholder(anyos_std::i18n::t("Type a file name or path..."));
        self.input_field.set_text("");
        self.files.clear();
        if let Some(root) = root {
            collect_project_files(root, root, &mut self.files, 0, 4000);
        }
        self.input_field.focus();
        self.update_list("");
    }

    pub fn show_recent_projects(&mut self, projects: &[String]) {
        self.mode = PaletteMode::Projects;
        self.visible = true;
        self.overlay.set_visible(true);
        self.title_label.set_text(anyos_std::i18n::t("Open Recent"));
        self.hint_label
            .set_text(anyos_std::i18n::t("Switch between recently used workspaces"));
        self.input_field.set_placeholder(anyos_std::i18n::t("Type a workspace path..."));
        self.input_field.set_text("");
        self.projects.clear();
        for project in projects {
            self.projects.push(project.clone());
        }
        self.recent = self.projects.len();
        self.input_field.focus();
        self.update_list("");
    }

    pub fn hide(&mut self) {
        self.visible = false;
        self.overlay.set_visible(false);
    }

    pub fn update_list(&mut self, filter: &str) {
        let tc = ui::theme::colors();
        self.list.clear();
        self.filtered.clear();

        let filter_lower = ascii_lower(filter);
        match self.mode {
            PaletteMode::Commands => {
                let mut found: Vec<(u8, usize)> = Vec::new();
                for (i, cmd) in self.commands.iter().enumerate() {
                    if let Some(rank) = rank(&filter_lower, &cmd.category, &cmd.label) {
                        found.push((rank, i));
                    }
                }
                found.sort();
                for (_, i) in found {
                    let cmd = &self.commands[i];
                    // Some names begin with their group already.
                    let named = cmd.label.strip_prefix(cmd.category.as_str()).is_some_and(|l| l.starts_with(':'));
                    let display = if named {
                        match cmd.shortcut.is_empty() {
                            true => cmd.label.clone(),
                            false => format!("{}    ({})", cmd.label, cmd.shortcut),
                        }
                    } else if cmd.shortcut.is_empty() {
                        format!("{}:  {}", cmd.category, cmd.label)
                    } else {
                        format!("{}:  {}    ({})", cmd.category, cmd.label, cmd.shortcut)
                    };
                    let node = self.list.add_root(&display);
                    self.list.set_node_text_color(node, tc.text);
                    self.filtered.push(i);
                }
            }
            PaletteMode::Files => {
                for (i, file) in self.files.iter().enumerate() {
                    if !filter.is_empty() {
                        let display_lower = ascii_lower(&file.display);
                        let path_lower = ascii_lower(&file.path);
                        if !display_lower.contains(&filter_lower)
                            && !path_lower.contains(&filter_lower)
                        {
                            continue;
                        }
                    }

                    let node = self.list.add_root(&file.display);
                    self.list.set_node_text_color(node, tc.text);
                    self.filtered.push(i);
                }
            }
            PaletteMode::Projects => {
                // A typed folder or project can be opened, too.
                self.projects.truncate(self.recent);
                let typed = match filter.trim().trim_end_matches('/') {
                    "" => "/",
                    typed => typed,
                };
                if filter.starts_with('/') && crate::logic::project::valid_entry(typed) && !self.projects.iter().any(|p| p == typed) {
                    self.projects.push(String::from(typed));
                }
                for (i, project) in self.projects.iter().enumerate() {
                    if !filter.is_empty() {
                        let path_lower = ascii_lower(project);
                        if !path_lower.contains(&filter_lower) {
                            continue;
                        }
                    }
                    let node = self.list.add_root(project);
                    self.list.set_node_text_color(node, tc.text);
                    self.filtered.push(i);
                }
            }
        }
        // Enter runs the best match without reaching for the list.
        if !self.filtered.is_empty() {
            self.list.set_selected(0);
        }
    }

    /// The arrow keys move through the list while the text field has the focus.
    pub fn step(&self, down: bool) {
        let Some(last) = self.filtered.len().checked_sub(1).map(|n| n as u32) else { return };
        let at = self.list.selected();
        self.list.set_selected(match (at, down) {
            (u32::MAX, _) => 0,
            (at, true) => (at + 1).min(last),
            (at, false) => at.saturating_sub(1),
        });
    }

    pub fn selected_command_id(&self) -> Option<u32> {
        if self.mode != PaletteMode::Commands {
            return None;
        }
        let sel = self.list.selected();
        if sel == u32::MAX {
            return None;
        }
        let idx = *self.filtered.get(sel as usize)?;
        Some(self.commands[idx].id)
    }

    pub fn selected_file_path(&self) -> Option<&str> {
        if self.mode != PaletteMode::Files {
            return None;
        }
        let sel = self.list.selected();
        if sel == u32::MAX {
            return None;
        }
        let idx = *self.filtered.get(sel as usize)?;
        Some(self.files.get(idx)?.path.as_str())
    }

    pub fn is_file_mode(&self) -> bool {
        self.mode == PaletteMode::Files
    }

    pub fn is_project_mode(&self) -> bool {
        self.mode == PaletteMode::Projects
    }

    pub fn selected_project_path(&self) -> Option<&str> {
        if self.mode != PaletteMode::Projects {
            return None;
        }
        let sel = self.list.selected();
        if sel == u32::MAX {
            return None;
        }
        let idx = *self.filtered.get(sel as usize)?;
        Some(self.projects.get(idx)?.as_str())
    }

    pub fn get_filter(&self) -> String {
        let mut buf = [0u8; 256];
        let len = self.input_field.get_text(&mut buf);
        match core::str::from_utf8(&buf[..len as usize]) {
            Ok(s) => String::from(s),
            Err(_) => String::new(),
        }
    }
}

fn collect_project_files(
    root: &str,
    dir: &str,
    out: &mut Vec<PaletteFile>,
    depth: u32,
    limit: usize,
) {
    if depth > 10 || out.len() >= limit {
        return;
    }
    let entries = match anyos_std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return,
    };

    for entry in entries {
        if entry.name == "." || entry.name == ".." {
            continue;
        }
        let full = if dir.ends_with('/') {
            format!("{}{}", dir, entry.name)
        } else {
            format!("{}/{}", dir, entry.name)
        };
        if entry.is_dir() {
            if entry.name == ".git" || entry.name == "target" || entry.name == "build" {
                continue;
            }
            collect_project_files(root, &full, out, depth + 1, limit);
            if out.len() >= limit {
                return;
            }
        } else {
            let display = relativize(root, &full);
            out.push(PaletteFile {
                display,
                path: full,
            });
            if out.len() >= limit {
                return;
            }
        }
    }
}

fn relativize(root: &str, path: &str) -> String {
    if path.starts_with(root) {
        let rel = &path[root.len()..];
        if let Some(stripped) = rel.strip_prefix('/') {
            return String::from(stripped);
        }
    }
    String::from(path)
}

/// How well a command fits: 0 is best, None if a word is missing.
fn rank(filter: &str, category: &str, label: &str) -> Option<u8> {
    let label = ascii_lower(label);
    let whole = format!("{}: {label}", ascii_lower(category));
    if !filter.split_whitespace().all(|word| whole.contains(word)) {
        return None;
    }
    let filter = filter.trim();
    Some(match label.starts_with(filter) || whole.starts_with(filter) {
        true => 0,
        false => 1 + !label.split(' ').any(|word| word.starts_with(filter)) as u8,
    })
}

fn ascii_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c >= 'A' && c <= 'Z' {
            out.push((c as u8 + 32) as char);
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::rank;

    #[test]
    fn commands_are_found_by_their_words() {
        assert_eq!(rank("", "File", "Save"), Some(0));
        assert_eq!(rank("start", "compare", "Start"), Some(0));
        assert_eq!(rank("compare: start", "compare", "Start"), Some(0));
        assert_eq!(rank("start", "Code", "Restart Language Server"), Some(2));
        assert_eq!(rank("server", "Code", "Restart Language Server"), Some(1));
        assert_eq!(rank("git graph view", "Git Graph", "View Git Graph"), Some(2));
        assert_eq!(rank("save x", "File", "Save"), None);
    }
}
