use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use libanyui_client as ui;

use crate::logic::project::{Project, ProjectType, TargetKind};
use crate::logic::tasks::{TaskCategory, TaskManager};
use crate::util::{path, syntax_map};

const STYLE_BOLD: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarContextKind {
    Empty,
    File,
    Directory,
    Project,
    Crates,
    ConnectedServices,
    BuildRun,
    Configurations,
    Solution,
    Virtual,
}

/// Simple icon cache: stores decoded 16x16 ARGB icons keyed by file path.
struct IconCache {
    entries: Vec<(String, Vec<u32>, u32, u32)>, // (icon_path, pixels, w, h)
}

impl IconCache {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    fn symbol(&mut self, name: &str, color: u32) -> Option<(&[u32], u32, u32)> {
        let key = format!("{}-{}", name, color);
        let idx = match self.entries.iter().position(|e| e.0 == key) {
            Some(idx) => idx,
            None => {
                let icon = ui::Icon::system(name, ui::IconType::Outline, color, 16)?;
                self.entries
                    .push((key, icon.pixels, icon.width, icon.height));
                self.entries.len() - 1
            }
        };
        let item = &self.entries[idx];
        Some((&item.1, item.2, item.3))
    }

    /// Get or load an icon from an ICO file. Returns (pixels, w, h) or None.
    fn get_or_load(&mut self, icon_path: &str) -> Option<(&[u32], u32, u32)> {
        // Check cache first
        if let Some(idx) = self.entries.iter().position(|e| e.0 == icon_path) {
            let e = &self.entries[idx];
            return Some((&e.1, e.2, e.3));
        }
        // Load from disk
        if let Some(icon) = ui::Icon::load(icon_path, 16) {
            self.entries.push((
                String::from(icon_path),
                icon.pixels,
                icon.width,
                icon.height,
            ));
            let e = self.entries.last().unwrap();
            Some((&e.1, e.2, e.3))
        } else {
            None
        }
    }
}

/// Sidebar panel with Explorer (tree view) — tab switching done via activity bar.
pub struct Sidebar {
    pub panel: ui::View,
    pub explorer_panel: ui::View,
    pub search: ui::SearchField,
    pub tree: ui::TreeView,
    pub context_menu: ui::ContextMenu,
    pub rename_field: ui::TextField,
    pub rename_node: u32,
    pub paths: Vec<String>,
    pub virtual_nodes: Vec<bool>,
    pub context_kind: SidebarContextKind,
    mime_db: anyos_std::icons::MimeDb,
    icon_cache: IconCache,
}

impl Sidebar {
    /// Create the sidebar panel with explorer view.
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.sidebar_bg);

        // Explorer panel (header + search + tree)
        let explorer_panel = ui::View::new();
        explorer_panel.set_dock(ui::DOCK_FILL);
        explorer_panel.set_color(tc.sidebar_bg);
        panel.add(&explorer_panel);

        let t = anyos_std::i18n::t;
        let strip = ui::View::new();
        strip.set_dock(ui::DOCK_TOP);
        strip.set_size(220, 38);
        strip.set_margin(14, 3, 8, 2);
        explorer_panel.add(&strip);
        let create = ui::PlainButton::new("");
        create.set_system_icon("plus", ui::IconType::Outline, tc.text, 17);
        create.set_size(26, 26);
        create.set_dock(ui::DOCK_RIGHT);
        create.set_margin(0, 6, 0, 6);
        create.set_tooltip(t("New Item"));
        create.on_click(|_| crate::logic::commands::new_file());
        strip.add(&create);
        let header = ui::Label::new(t("Explorer"));
        header.set_dock(ui::DOCK_FILL);
        header.set_font_size(14);
        header.set_font(1);
        header.set_text_color(tc.text);
        header.set_margin(0, 10, 0, 4);
        strip.add(&header);

        let search = ui::SearchField::new();
        search.set_dock(ui::DOCK_TOP);
        search.set_size(200, 28);
        search.set_margin(11, 0, 11, 10);
        search.set_placeholder(t("Filter files..."));
        explorer_panel.add(&search);

        let tree = ui::TreeView::new(200, 400);
        tree.set_dock(ui::DOCK_FILL);
        tree.set_indent_width(12);
        tree.set_row_height(26);
        tree.set_draggable(true);
        tree.set_drop_target(true);
        explorer_panel.add(&tree);

        // Context menu for folders
        let ctx_items = alloc::format!(
            "{}|{}|{}|{}|-|{}|-|{}",
            t("New File"),
            t("New UI Form..."),
            t("New Storyboard / Workflow..."),
            t("New Folder"),
            t("Delete"),
            t("New Rust UI Project...")
        );
        let context_menu = ui::ContextMenu::new(&ctx_items);
        tree.set_context_menu(&context_menu);
        explorer_panel.add(&context_menu);

        // Inline rename field (hidden by default, DOCK_TOP overlay)
        let rename_field = ui::TextField::new();
        rename_field.set_size(200, 22);
        rename_field.set_font_size(12);
        rename_field.set_color(tc.control_bg);
        rename_field.set_text_color(tc.text);
        rename_field.set_visible(false);
        explorer_panel.add(&rename_field);

        Self {
            panel,
            explorer_panel,
            search,
            tree,
            context_menu,
            rename_field,
            rename_node: u32::MAX,
            paths: Vec::new(),
            virtual_nodes: Vec::new(),
            context_kind: SidebarContextKind::Empty,
            mime_db: anyos_std::icons::MimeDb::load(),
            icon_cache: IconCache::new(),
        }
    }

    pub fn populate_project(&mut self, project: &Project, task_mgr: &TaskManager) {
        // A filesystem root at index zero also keeps live filtering anchored
        // to an actual directory. Keep project actions as a separate branch
        // instead of nesting every source file below four virtual ancestors.
        self.populate(&project.root);
        let tc = ui::theme::colors();
        let project_node = self.tree.add_root(anyos_std::i18n::t("Project"));
        self.remember_path(project_node, "anycode://project", true);
        self.tree.set_node_style(project_node, STYLE_BOLD);
        self.set_system_icon(project_node, "settings", tc.text_secondary);
        self.tree.set_expanded(project_node, true);

        self.add_solution_nodes(project_node, project);
        self.add_config_nodes(project_node, project);
        if project.target_count() > 0 {
            self.add_target_nodes(project_node, project);
        }
        if matches!(
            project.project_type,
            ProjectType::Cargo | ProjectType::RustFolder | ProjectType::NodeJS
        ) {
            self.add_crate_nodes(project_node, project);
            self.add_connected_service_nodes(project_node, project);
        }
        if !task_mgr.tasks.is_empty() {
            self.add_task_nodes(project_node, task_mgr);
        }
    }

    fn add_solution_nodes(&mut self, parent: u32, project: &Project) {
        let solution = crate::app()
            .solution
            .as_ref()
            .cloned()
            .unwrap_or_else(|| crate::logic::solution::SolutionMetadata::load(project));
        let tc = ui::theme::colors();
        let root = self.tree.add_child(parent, anyos_std::i18n::t("Solution"));
        self.remember_path(root, "anycode://solution", true);
        self.tree.set_node_text_color(root, tc.text);
        self.set_system_icon(root, "layout-dashboard", tc.text_secondary);

        let startup = self.tree.add_child(
            root,
            &anyos_std::i18n::tf("Startup Project: {}", &[&(solution.startup_project)]),
        );
        self.remember_virtual(startup);
        self.set_system_icon(startup, "rocket", tc.success);

        if !solution.startup_form.is_empty() {
            let form = self
                .tree
                .add_child(root, &anyos_std::i18n::tf("Startup Form: {}", &[&(solution.startup_form)]));
            self.remember_virtual(form);
            self.set_system_icon(form, "panel-top", tc.text_secondary);
        }

        if !solution.startup_storyboard.is_empty() {
            let storyboard = self.tree.add_child(
                root,
                &anyos_std::i18n::tf("Startup Storyboard: {}", &[&(crate::util::path::basename(&solution.startup_storyboard))]),
            );
            self.remember_virtual(storyboard);
            self.set_system_icon(storyboard, "route", tc.accent);
        }

        let order = self.tree.add_child(
            root,
            &anyos_std::i18n::tf("Build Order ({})", &[&(solution.build_order.len())]),
        );
        self.remember_virtual(order);
        self.set_system_icon(order, "list-ordered", tc.text_secondary);
        for name in &solution.build_order {
            let node = self.tree.add_child(order, name);
            self.remember_virtual(node);
            self.set_system_icon(node, "box", tc.text_secondary);
        }
        self.tree.set_expanded(order, false);
        self.tree.set_expanded(root, false);
    }

    fn add_crate_nodes(&mut self, parent: u32, project: &Project) {
        if project.project_type == ProjectType::NodeJS {
            self.add_node_package_nodes(parent, project);
            return;
        }
        let deps = crate::logic::crates::dependencies_for_project(project);
        let tc = ui::theme::colors();
        let crates_node = self
            .tree
            .add_child(parent, &anyos_std::i18n::tf("Crates ({})", &[&(deps.len())]));
        self.remember_path(crates_node, "anycode://crates", true);
        self.tree.set_node_style(crates_node, STYLE_BOLD);
        self.tree.set_node_text_color(crates_node, tc.accent);
        self.set_system_icon(crates_node, "package", tc.accent);
        let manage_node = self.tree.add_child(crates_node, anyos_std::i18n::t("Manage Crates..."));
        self.remember_path(manage_node, "anycode://manage-crates", true);
        self.set_system_icon(manage_node, "package-search", tc.text_secondary);

        for kind in [
            crate::logic::crates::DependencyKind::Normal,
            crate::logic::crates::DependencyKind::Dev,
            crate::logic::crates::DependencyKind::Build,
        ] {
            let section = self.tree.add_child(crates_node, kind.display_name());
            self.remember_virtual(section);
            self.set_system_icon(section, "boxes", tc.text_secondary);
            for dep in deps.iter().filter(|dep| dep.kind == kind) {
                let node = self.tree.add_child(
                    section,
                    &format!("{} {} ({})", dep.name, dep.version, dep.package_name),
                );
                self.remember_virtual(node);
                self.set_system_icon(node, "box", tc.text_secondary);
            }
            self.tree.set_expanded(section, false);
        }
        self.tree.set_expanded(crates_node, false);
    }

    fn add_node_package_nodes(&mut self, parent: u32, project: &Project) {
        let packages = crate::logic::node_packages::packages_for_project(project);
        let tc = ui::theme::colors();
        let packages_node = self
            .tree
            .add_child(parent, &anyos_std::i18n::tf("NPM Packages ({})", &[&(packages.len())]));
        self.remember_path(packages_node, "anycode://crates", true);
        self.tree.set_node_style(packages_node, STYLE_BOLD);
        self.tree.set_node_text_color(packages_node, tc.accent);
        self.set_system_icon(packages_node, "package", tc.accent);
        let manage_node = self.tree.add_child(packages_node, anyos_std::i18n::t("Manage NPM Packages..."));
        self.remember_path(manage_node, "anycode://manage-crates", true);
        self.set_system_icon(manage_node, "package-search", tc.text_secondary);

        for kind in [
            crate::logic::node_packages::NodeDependencyKind::Runtime,
            crate::logic::node_packages::NodeDependencyKind::Dev,
            crate::logic::node_packages::NodeDependencyKind::Optional,
        ] {
            let section = self.tree.add_child(packages_node, kind.display_name());
            self.remember_virtual(section);
            self.set_system_icon(section, "boxes", tc.text_secondary);
            for package in packages.iter().filter(|package| package.kind == kind) {
                let node = self
                    .tree
                    .add_child(section, &format!("{} {}", package.name, package.version));
                self.remember_virtual(node);
                self.set_system_icon(node, "box", tc.text_secondary);
            }
            self.tree.set_expanded(section, false);
        }
        self.tree.set_expanded(packages_node, false);
    }

    fn add_connected_service_nodes(&mut self, parent: u32, project: &Project) {
        let services = crate::logic::connected_services::services_for_project(project);
        let tc = ui::theme::colors();
        let root = self
            .tree
            .add_child(parent, &anyos_std::i18n::tf("Connected Services ({})", &[&(services.len())]));
        self.remember_path(root, "anycode://connected-services", true);
        self.tree.set_node_text_color(root, tc.text);
        self.set_system_icon(root, "cloud", tc.text_secondary);

        let add_node = self.tree.add_child(root, anyos_std::i18n::t("Add Connected Service..."));
        self.remember_path(add_node, "anycode://connected-services", true);
        self.set_system_icon(add_node, "plug", tc.accent);
        self.tree.set_node_text_color(add_node, tc.accent);

        for service in &services {
            let node = self.tree.add_child(
                root,
                &format!("{} ({})", service.name, service.kind.display_name()),
            );
            self.remember_virtual(node);
            self.set_system_icon(node, "cloud-cog", tc.text_secondary);
            self.tree.set_node_text_color(node, tc.text_secondary);
            let module = self
                .tree
                .add_child(node, &anyos_std::i18n::tf("module {}", &[&(service.module_name)]));
            self.remember_virtual(module);
            let endpoint = self.tree.add_child(node, &service.endpoint);
            self.remember_virtual(endpoint);
            self.tree.set_expanded(node, false);
        }
        self.tree.set_expanded(root, false);
    }

    /// Populate the tree from a root directory.
    pub fn populate(&mut self, root: &str) {
        self.tree.clear();
        self.paths.clear();
        self.virtual_nodes.clear();

        let dir_name = path::basename(root);
        let tc = ui::theme::colors();
        let root_node = self.tree.add_root(dir_name);
        self.remember_path(root_node, root, false);
        self.tree.set_node_style(root_node, STYLE_BOLD);
        self.tree.set_node_text_color(root_node, tc.text);
        // Folder icon for root
        self.set_folder_icon(root_node);

        self.add_dir_entries(root_node, root, 0, false);
        self.tree.set_expanded(root_node, true);
    }

    /// Refresh the tree from the same root.
    pub fn refresh(&mut self, root: &str) {
        self.populate(root);
    }

    /// Get the file path for a given node index.
    pub fn path_for_node(&self, index: u32) -> Option<&str> {
        self.paths.get(index as usize).map(|s| s.as_str())
    }

    pub fn is_virtual_node(&self, index: u32) -> bool {
        self.virtual_nodes
            .get(index as usize)
            .copied()
            .unwrap_or(true)
    }

    pub fn is_file_node(&self, index: u32) -> bool {
        !self.is_virtual_node(index)
            && self
                .path_for_node(index)
                .map(|p| !p.is_empty() && !path::is_directory(p))
                .unwrap_or(false)
    }

    pub fn is_manage_crates_node(&self, index: u32) -> bool {
        self.path_for_node(index)
            .map(|path| path == "anycode://manage-crates")
            .unwrap_or(false)
    }

    pub fn is_connected_services_node(&self, index: u32) -> bool {
        self.path_for_node(index)
            .map(|path| path == "anycode://connected-services")
            .unwrap_or(false)
    }

    pub fn prepare_context_menu(&mut self) {
        let hovered = self.tree.hovered();
        let selected = self.tree.selected();
        let node = if hovered != u32::MAX {
            hovered
        } else {
            selected
        };
        if node != u32::MAX {
            self.tree.set_selected(node);
        }
        self.context_kind = self.context_kind_for_node(node);
        self.context_menu
            .set_text(context_menu_items(self.context_kind));
    }

    fn context_kind_for_node(&self, index: u32) -> SidebarContextKind {
        if index == u32::MAX {
            return SidebarContextKind::Empty;
        }
        let Some(node_path) = self.path_for_node(index) else {
            return SidebarContextKind::Empty;
        };
        match node_path {
            "anycode://project" => return SidebarContextKind::Project,
            "anycode://solution" => return SidebarContextKind::Solution,
            "anycode://crates" | "anycode://manage-crates" => return SidebarContextKind::Crates,
            "anycode://connected-services" => return SidebarContextKind::ConnectedServices,
            "anycode://build-run" | "anycode://targets" => return SidebarContextKind::BuildRun,
            "anycode://configurations" => return SidebarContextKind::Configurations,
            _ => {}
        }
        if self.is_virtual_node(index) {
            return SidebarContextKind::Virtual;
        }
        if path::is_directory(node_path) {
            SidebarContextKind::Directory
        } else {
            SidebarContextKind::File
        }
    }

    /// Check if the given node index is a directory.
    pub fn is_directory(&self, index: u32) -> bool {
        if self.is_virtual_node(index) {
            return false;
        }
        match self.path_for_node(index) {
            Some(p) => path::is_directory(p),
            None => false,
        }
    }

    /// Get the directory path for context menu actions.
    /// If selected node is a file, returns its parent directory.
    pub fn selected_dir(&self) -> Option<String> {
        let sel = self.tree.selected();
        if sel == u32::MAX {
            return None;
        }
        match self.path_for_node(sel) {
            Some(p) => {
                if self.is_virtual_node(sel) {
                    return None;
                }
                if path::is_directory(p) {
                    Some(String::from(p))
                } else {
                    Some(String::from(path::parent(p)))
                }
            }
            None => None,
        }
    }

    /// Path of the currently hovered node during drag-and-drop.
    pub fn hovered_path(&self) -> Option<String> {
        let hovered = self.tree.hovered();
        if hovered == u32::MAX {
            return None;
        }
        self.path_for_node(hovered).map(String::from)
    }

    /// Resolve the current drag target directory from the hovered node.
    /// Directories accept drops directly; files route to their parent directory.
    pub fn hovered_drop_dir(&self) -> Option<String> {
        let hovered = self.tree.hovered();
        if hovered == u32::MAX {
            return None;
        }
        match self.path_for_node(hovered) {
            Some(_) if self.is_virtual_node(hovered) => None,
            Some(p) if path::is_directory(p) => Some(String::from(p)),
            Some(p) => Some(String::from(path::parent(p))),
            None => None,
        }
    }

    pub fn begin_drag_from_selection(&self) {
        let sel = self.tree.selected();
        if sel == u32::MAX {
            ui::drag_set_text("");
            return;
        }
        if let Some(p) = self.path_for_node(sel) {
            if self.is_virtual_node(sel) {
                ui::drag_set_text("");
            } else {
                ui::drag_set_text(p);
            }
        } else {
            ui::drag_set_text("");
        }
    }

    pub fn move_drag_payload_to_hovered_dir(&self) -> Option<(String, String)> {
        let src = ui::drag_get_text();
        if src.is_empty() {
            return None;
        }

        let dest_dir = self.hovered_drop_dir()?;
        if src == dest_dir {
            return None;
        }

        let name = path::basename(&src);
        let dest_path = path::join(&dest_dir, name);
        if dest_path == src {
            return None;
        }
        if dest_path.starts_with(&src) && path::is_directory(&src) {
            return None;
        }
        if path::exists(&dest_path) {
            return None;
        }

        if anyos_std::fs::rename(&src, &dest_path) == 0 {
            Some((src, dest_path))
        } else {
            None
        }
    }

    /// Start inline rename for the currently selected node.
    pub fn start_rename(&mut self) {
        let sel = self.tree.selected();
        if sel == u32::MAX {
            return;
        }
        let name = match self.path_for_node(sel) {
            Some(p) if !self.is_virtual_node(sel) => String::from(path::basename(p)),
            None => return,
            _ => return,
        };
        self.rename_node = sel;
        self.rename_field.set_text(&name);
        self.rename_field.set_visible(true);
        self.rename_field.focus();
    }

    /// Complete inline rename — called when the rename field is submitted.
    /// Returns the new full path if rename succeeded, or None.
    pub fn finish_rename(&mut self) -> Option<(String, String)> {
        let node = self.rename_node;
        self.rename_node = u32::MAX;
        self.rename_field.set_visible(false);

        if node == u32::MAX {
            return None;
        }

        let mut buf = [0u8; 256];
        let len = self.rename_field.get_text(&mut buf);
        if len == 0 {
            return None;
        }
        let new_name = match core::str::from_utf8(&buf[..len as usize]) {
            Ok(s) => s.trim(),
            Err(_) => return None,
        };
        if new_name.is_empty() {
            return None;
        }

        let old_path = match self.path_for_node(node) {
            Some(p) => String::from(p),
            None => return None,
        };
        let dir = path::parent(&old_path);
        let new_path = path::join(dir, new_name);

        if anyos_std::fs::rename(&old_path, &new_path) == 0 {
            Some((old_path, new_path))
        } else {
            None
        }
    }

    /// Filter the tree to show only files matching the filter string.
    pub fn filter_tree(&mut self, filter: &str) {
        if self.paths.is_empty() {
            return;
        }
        // Get root path (index 0)
        let root = self.paths[0].clone();
        self.tree.clear();
        self.paths.clear();
        self.virtual_nodes.clear();

        let tc = ui::theme::colors();
        let dir_name = path::basename(&root);
        let root_node = self.tree.add_root(dir_name);
        self.remember_path(root_node, &root, false);
        self.tree.set_node_style(root_node, STYLE_BOLD);
        self.tree.set_node_text_color(root_node, tc.text);
        self.set_folder_icon(root_node);

        // Recursively add only files matching filter
        self.add_filtered_entries(root_node, &root, filter, 0);
        self.tree.set_expanded(root_node, true);
    }

    fn add_filtered_entries(&mut self, parent_node: u32, dir_path: &str, filter: &str, depth: u32) {
        if depth > 8 {
            return;
        }
        let entries = match anyos_std::fs::read_dir(dir_path) {
            Ok(rd) => rd,
            Err(_) => return,
        };

        let filter_lower = ascii_lower(filter);
        let tc = ui::theme::colors();

        for entry in entries {
            if matches!(entry.name.as_str(), "." | ".." | ".anycode-workspace") {
                continue;
            }
            if entry.is_dir() && is_hidden_dir(&entry.name) {
                continue;
            }

            let full = path::join(dir_path, &entry.name);

            if entry.is_dir() {
                let node = self.tree.add_child(parent_node, &entry.name);
                self.remember_path(node, &full, false);
                self.tree.set_node_style(node, STYLE_BOLD);
                self.tree.set_node_text_color(node, tc.text);
                self.set_folder_icon(node);
                self.add_filtered_entries(node, &full, filter, depth + 1);
                self.tree.set_expanded(node, true);
            } else {
                let name_lower = ascii_lower(&entry.name);
                if name_lower.contains(filter_lower.as_str()) {
                    let node = self.tree.add_child(parent_node, &entry.name);
                    self.remember_path(node, &full, false);
                    self.set_file_icon(node, &entry.name);
                }
            }
        }
    }

    /// Cancel inline rename.
    pub fn cancel_rename(&mut self) {
        self.rename_node = u32::MAX;
        self.rename_field.set_visible(false);
    }

    /// Set a folder icon on a tree node.
    fn set_folder_icon(&mut self, node: u32) {
        if let Some((pixels, w, h)) = self.icon_cache.symbol("folder", ui::theme::colors().accent) {
            self.tree.set_node_icon(node, pixels, w, h);
        }
    }

    fn set_system_icon(&self, node: u32, name: &str, color: u32) {
        if let Some(icon) = ui::Icon::system(name, ui::IconType::Outline, color, 16) {
            self.tree
                .set_node_icon(node, &icon.pixels, icon.width, icon.height);
        }
    }

    /// Set a file icon on a tree node based on its filename extension.
    fn set_file_icon(&mut self, node: u32, filename: &str) {
        if let Some((glyph, tint)) = file_symbol(filename) {
            if let Some((pixels, w, h)) = self.icon_cache.symbol(glyph, tint) {
                self.tree.set_node_icon(node, pixels, w, h);
                return;
            }
        }
        let ext = match filename.rsplit('.').next() {
            Some(e) if e != filename => e,
            _ => return, // no extension
        };
        let icon_path = self.mime_db.icon_for_ext(ext);
        if let Some((pixels, w, h)) = self.icon_cache.get_or_load(icon_path) {
            self.tree.set_node_icon(node, pixels, w, h);
        }
    }

    fn add_dir_entries(
        &mut self,
        parent_node: u32,
        dir_path: &str,
        depth: u32,
        parent_is_source: bool,
    ) {
        if depth > 8 {
            return;
        }

        let entries = match anyos_std::fs::read_dir(dir_path) {
            Ok(rd) => rd,
            Err(_) => return,
        };

        let mut dirs: Vec<(String, String)> = Vec::new();
        let mut files: Vec<(String, String)> = Vec::new();

        for entry in entries {
            if matches!(entry.name.as_str(), "." | ".." | ".anycode-workspace") {
                continue;
            }
            // Hide common build/VCS directories
            if entry.is_dir() && is_hidden_dir(&entry.name) {
                continue;
            }
            let full = path::join(dir_path, &entry.name);
            if entry.is_dir() {
                dirs.push((entry.name.clone(), full));
            } else {
                files.push((entry.name.clone(), full));
            }
        }

        dirs.sort_by(|a, b| a.0.cmp(&b.0));
        files.sort_by(|a, b| a.0.cmp(&b.0));

        for (name, full_path) in &dirs {
            let node = self.tree.add_child(parent_node, name);
            self.remember_path(node, full_path, false);
            self.set_folder_icon(node);
            let source_dir = parent_is_source || is_source_dir(name);
            self.add_dir_entries(node, full_path, depth + 1, source_dir);
            self.tree.set_expanded(node, source_dir);
        }

        for (name, full_path) in &files {
            let node = self.tree.add_child(parent_node, name);
            self.remember_path(node, full_path, false);

            self.set_file_icon(node, name);
        }
    }

    fn add_config_nodes(&mut self, project_node: u32, project: &Project) {
        let tc = ui::theme::colors();
        let root = self.tree.add_child(project_node, anyos_std::i18n::t("Configurations"));
        self.remember_path(root, "anycode://configurations", true);
        self.tree.set_node_text_color(root, tc.text);
        self.set_system_icon(root, "settings", tc.text_secondary);
        self.tree.set_expanded(root, false);

        for config in &project.configurations {
            let prefix = if *config == project.active_configuration {
                "* "
            } else {
                "  "
            };
            let label = format!("{}{}", prefix, config.display_name());
            let node = self.tree.add_child(root, &label);
            self.remember_virtual(node);
            self.set_system_icon(node, "sliders-horizontal", tc.text_secondary);
            self.tree.set_node_text_color(
                node,
                if *config == project.active_configuration {
                    tc.accent
                } else {
                    tc.text_secondary
                },
            );
        }
    }

    fn add_target_nodes(&mut self, project_node: u32, project: &Project) {
        let tc = ui::theme::colors();
        let count = project.target_count();
        let label = format!("Targets ({})", count);
        let root = self.tree.add_child(project_node, &label);
        self.remember_path(root, "anycode://targets", true);
        self.tree.set_node_text_color(root, tc.text);
        self.set_system_icon(root, "crosshair", tc.text_secondary);
        self.tree.set_expanded(root, false);

        for target in &project.cargo_targets {
            let label = format!("{} {}", target.kind.label(), target.name);
            let node = self.tree.add_child(root, &label);
            self.remember_virtual(node);
            self.set_system_icon(
                node,
                icon_for_target_kind(&target.kind),
                target_color(&target.kind),
            );
            self.tree
                .set_node_text_color(node, target_color(&target.kind));
        }

        for member in &project.workspace_members {
            let member_label = format!("member {}", member.name);
            let member_node = self.tree.add_child(root, &member_label);
            self.remember_virtual(member_node);
            self.tree.set_node_style(member_node, STYLE_BOLD);
            self.tree
                .set_node_text_color(member_node, tc.text_secondary);
            self.set_system_icon(member_node, "folder-git-2", tc.text_secondary);
            for target in &member.targets {
                let label = format!("{} {}", target.kind.label(), target.name);
                let node = self.tree.add_child(member_node, &label);
                self.remember_virtual(node);
                self.set_system_icon(
                    node,
                    icon_for_target_kind(&target.kind),
                    target_color(&target.kind),
                );
                self.tree
                    .set_node_text_color(node, target_color(&target.kind));
            }
            self.tree.set_expanded(member_node, false);
        }

        for target in &project.make_targets {
            let label = if target.is_phony {
                format!("make {} (phony)", target.name)
            } else {
                format!("make {}", target.name)
            };
            let node = self.tree.add_child(root, &label);
            self.remember_virtual(node);
            self.set_system_icon(node, "terminal", tc.text_secondary);
            self.tree.set_node_text_color(node, tc.text_secondary);
        }

        for script in &project.npm_scripts {
            let label = format!("npm {} - {}", script.name, script.command);
            let node = self.tree.add_child(root, &label);
            self.remember_virtual(node);
            self.set_system_icon(node, "terminal", tc.text_secondary);
            self.tree.set_node_text_color(node, tc.text_secondary);
        }
    }

    fn add_task_nodes(&mut self, project_node: u32, task_mgr: &TaskManager) {
        let tc = ui::theme::colors();
        let label = format!("Build & Run ({})", task_mgr.tasks.len());
        let root = self.tree.add_child(project_node, &label);
        self.remember_path(root, "anycode://build-run", true);
        self.tree.set_node_text_color(root, tc.text);
        self.set_system_icon(root, "player-play", tc.text_secondary);
        self.tree.set_expanded(root, false);

        for category in [
            TaskCategory::Build,
            TaskCategory::Run,
            TaskCategory::Test,
            TaskCategory::Check,
            TaskCategory::Clean,
            TaskCategory::Custom,
        ] {
            let tasks = task_mgr.tasks_by_category(category);
            if tasks.is_empty() {
                continue;
            }
            let cat_label = format!("{} ({})", category.label(), tasks.len());
            let cat_node = self.tree.add_child(root, &cat_label);
            self.remember_virtual(cat_node);
            self.tree.set_node_style(cat_node, STYLE_BOLD);
            self.tree.set_node_text_color(cat_node, tc.text_secondary);
            self.set_system_icon(
                cat_node,
                icon_for_task_category(category),
                tc.text_secondary,
            );
            self.tree.set_expanded(cat_node, false);
            for task in tasks {
                let node = self.tree.add_child(cat_node, &task.display_label);
                self.remember_virtual(node);
                self.set_system_icon(node, icon_for_task_category(category), tc.text_secondary);
                self.tree.set_node_text_color(node, tc.text_secondary);
            }
        }
    }

    fn remember_path(&mut self, node: u32, path: &str, is_virtual: bool) {
        let idx = node as usize;
        while self.paths.len() <= idx {
            self.paths.push(String::new());
        }
        while self.virtual_nodes.len() <= idx {
            self.virtual_nodes.push(true);
        }
        self.paths[idx] = String::from(path);
        self.virtual_nodes[idx] = is_virtual;
    }

    fn remember_virtual(&mut self, node: u32) {
        self.remember_path(node, "", true);
    }
}

fn context_menu_items(kind: SidebarContextKind) -> &'static str {
    match kind {
        SidebarContextKind::File => "Open|-|Rename|Delete",
        SidebarContextKind::Directory => {
            "New File|New UI Form...|New Storyboard / Workflow...|New Folder|-|Rename|Delete"
        }
        SidebarContextKind::Project => {
            "Project Properties...|-|New UI Form...|New Storyboard / Workflow...|-|Manage Packages...|Connected Services..."
        }
        SidebarContextKind::Crates => "Manage Packages...|Refresh Dependencies",
        SidebarContextKind::ConnectedServices => {
            "Add Connected Service...|Manage Connected Services..."
        }
        SidebarContextKind::BuildRun => {
            "Configure Run Profiles...|-|Build|Run|Test"
        }
        SidebarContextKind::Configurations => "Project Properties...|Configure Run Profiles...",
        SidebarContextKind::Solution => {
            "Project Properties...|-|Add New Project...|Add Existing Project..."
        }
        SidebarContextKind::Virtual => "Project Properties...|Refresh",
        SidebarContextKind::Empty => "New Rust UI Project...|Open Folder...",
    }
}

fn target_color(kind: &TargetKind) -> u32 {
    match kind {
        TargetKind::Binary => 0xFF4EC9B0,
        TargetKind::Library => 0xFF569CD6,
        TargetKind::Example => 0xFFDCDCAA,
        TargetKind::Test => 0xFFB5CEA8,
        TargetKind::Bench => 0xFFC586C0,
    }
}

fn icon_for_target_kind(kind: &TargetKind) -> &'static str {
    match kind {
        TargetKind::Binary => "terminal",
        TargetKind::Library => "library",
        TargetKind::Example => "flask-conical",
        TargetKind::Test => "test-tube",
        TargetKind::Bench => "gauge",
    }
}

fn icon_for_task_category(category: TaskCategory) -> &'static str {
    match category {
        TaskCategory::Build => "hammer",
        TaskCategory::Run => "play",
        TaskCategory::Test => "test-tube",
        TaskCategory::Check => "check-circle",
        TaskCategory::Clean => "trash-2",
        TaskCategory::Custom => "terminal",
    }
}

fn is_source_dir(name: &str) -> bool {
    matches!(
        name,
        "src"
            | "tests"
            | "test"
            | "examples"
            | "example"
            | "benches"
            | "bench"
            | "crates"
            | "libs"
            | "lib"
            | "apps"
            | "app"
    )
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

/// Directories to hide from the explorer tree.
fn is_hidden_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".svn"
            | ".hg"
            | ".vscode"
            | ".idea"
            | "target"
            | "build"
            | "node_modules"
            | "__pycache__"
            | ".cache"
            | ".npm"
            | "dist"
            | ".next"
    )
}

pub fn file_symbol(name: &str) -> Option<(&'static str, u32)> {
    let light = ui::get_theme() == 1;
    let accent = ui::theme::colors().accent;
    let violet = if light { 0xFF7641AB } else { 0xFFBE96F7 };
    let amber = if light { 0xFFA85910 } else { 0xFFFFB269 };
    let mint = if light { 0xFF08765E } else { 0xFF58CEBF };
    Some(match syntax_map::language_for_filename(name) {
        "Rust" => ("code", amber),
        "C" | "TypeScript" => ("code", accent),
        "Python" => ("code", mint),
        "JavaScript" => ("braces", amber),
        "JSON" | "TOML" => ("braces", violet),
        "Shell" => ("terminal", mint),
        "Makefile" => ("hammer", amber),
        "Markdown" => ("file-text", accent),
        _ if name.ends_with(".Designer") => ("layout", mint),
        _ if name.ends_with(".Storyboard") => ("sitemap", violet),
        _ if name.ends_with(".css") => ("palette", violet),
        _ if name.ends_with(".html") => ("code", amber),
        _ => return None,
    })
}
