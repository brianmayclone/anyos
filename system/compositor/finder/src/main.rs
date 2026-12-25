#![no_std]
#![no_main]

use anyos_std::fs;
use anyos_std::i18n;
use anyos_std::icons;
use anyos_std::process;
use anyos_std::String;
use anyos_std::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use libconf_schema::{default_string, manifest, RegistryScope, ServiceSchema};

use libanyui_client as ui;
use ui::{Icon, Widget};

anyos_std::entry!(main);

// ============================================================================
// Constants
// ============================================================================

const TYPE_FILE: u8 = 0;
const TYPE_DIR: u8 = 1;

const ICON_SIZE_SMALL: u32 = 16;
const ICON_SIZE_LARGE: u32 = 56;
const GRID_CELL_W: u32 = 104;
const GRID_CELL_H: u32 = 92;
const SIDEBAR_WIDTH: u32 = 190;

const MAX_LOCATIONS: usize = 16;
const MIGRATION_MARKER: &str = "#migrated-management";

// Default sidebar locations (used if no user configuration exists yet)
const DEFAULT_LOCATIONS: [(&str, &str); 7] = [
    ("Root", "/"),
    ("Applications", "/Applications"),
    ("Management", "/Applications/Management"),
    ("Programs", "/System/bin"),
    ("System", "/System"),
    ("Libraries", "/Libraries"),
    ("Icons", "/System/media/icons"),
];

const FINDER_LOCATIONS_DEFAULT: &str = "\
#migrated-management\n\
Root=/\n\
Applications=/Applications\n\
Management=/Applications/Management\n\
Programs=/System/bin\n\
System=/System\n\
Libraries=/Libraries\n\
Icons=/System/media/icons\n";
const DOCK_ITEMS_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] =
    &[default_string("config/pinned_items_blob", "")];
const DOCK_ITEMS_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[];
const DOCK_ITEMS_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "profile/dock_items",
    RegistryScope::User,
    1,
    &["config"],
    DOCK_ITEMS_DEFAULTS,
    DOCK_ITEMS_MIGRATIONS,
);

fn dock_schema() -> ServiceSchema<'static> {
    ServiceSchema::new("finder", &DOCK_ITEMS_MANIFEST)
}

const FINDER_LOCATIONS_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[default_string(
    "config/sidebar_locations_blob",
    FINDER_LOCATIONS_DEFAULT,
)];
const FINDER_LOCATIONS_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[];
const FINDER_LOCATIONS_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "profile/finder",
    RegistryScope::User,
    1,
    &["config"],
    FINDER_LOCATIONS_DEFAULTS,
    FINDER_LOCATIONS_MIGRATIONS,
);

fn finder_schema() -> ServiceSchema<'static> {
    ServiceSchema::new("finder", &FINDER_LOCATIONS_MANIFEST)
}

// View modes
const VIEW_LIST: u32 = 0;
const VIEW_ICONS: u32 = 1;
const VIEW_COMPACT: u32 = 2;
const VIEW_GLYPHS: [&str; 3] = ["list-details", "layout-grid", "list"];

// ============================================================================
// Sidebar location (loaded from config)
// ============================================================================

struct Location {
    name: String,
    path: String,
}

mod disc_image;
mod volumes;
#[path = "../../../daemons/desktopd/src/label.rs"]
#[allow(dead_code)]
mod label;
mod unc;
mod network;
mod transfers;
use volumes::{Volume, discover_volumes};

fn load_locations() -> Vec<Location> {
    let _ = finder_schema().register();
    let mut locations = Vec::new();
    let raw = finder_schema()
        .read_string("config/sidebar_locations_blob")
        .unwrap_or_else(|| String::from(FINDER_LOCATIONS_DEFAULT));

    // One-time migration: add "Management" to configs saved before it was a default.
    let custom = raw.lines().any(|line| line == "#favorites");
    let migrate = !raw.contains(MIGRATION_MARKER);
    let pristine = raw.trim() == FINDER_LOCATIONS_DEFAULT.trim();

    for line in raw.split('\n') {
        if locations.len() >= MAX_LOCATIONS {
            break;
        }
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(eq_pos) = line.find('=') {
            let name = line[..eq_pos].trim();
            let path = line[eq_pos + 1..].trim();
            if !name.is_empty() && !path.is_empty() {
                locations.push(Location {
                    name: String::from(name),
                    path: String::from(path),
                });
            }
        }
    }

    if locations.is_empty() && !custom {
        // Fallback to defaults
        for &(name, path) in &DEFAULT_LOCATIONS {
            locations.push(Location {
                name: String::from(name),
                path: String::from(path),
            });
        }
    }

    if migrate {
        let path = "/Applications/Management";
        if locations.len() < MAX_LOCATIONS && !locations.iter().any(|loc| loc.path == path) {
            let at = locations
                .iter()
                .position(|loc| loc.path == "/Applications")
                .map_or(locations.len(), |i| i + 1);
            locations.insert(at, Location { name: String::from("Management"), path: String::from(path) });
        }
        save_locations(&locations);
    }

    if pristine {
        locations.retain(|loc| !matches!(loc.path.as_str(), "/" | "/System/media/icons" | "/System/bin" | "/Libraries"));
    }
    if !custom {
        if let Some(desktop) = volumes::desktop_path() {
            if let Some(home) = desktop.strip_suffix("/Desktop") {
                for name in ["Pictures", "Documents", "Downloads"] {
                    let path = anyos_std::format!("{home}/{name}");
                    let mut st = [0; 7];
                    if locations.len() < MAX_LOCATIONS && !locations.iter().any(|loc| loc.path == path)
                        && fs::stat(&path, &mut st) == 0 && st[0] == 1 {
                        locations.insert(0, Location { name: String::from(i18n::t(name)), path });
                    }
                }
            }
        }
        if let Some(path) = volumes::desktop_path() {
            if locations.len() < MAX_LOCATIONS && !locations.iter().any(|loc| loc.path == path) {
                locations.insert(0, Location { name: String::from(i18n::t("Desktop")), path });
            }
        }
    }
    // Display the current user's launchers without granting access to the
    // system Applications directory or modifying the default sidebar.
    if let Some(path) = personal_applications().filter(|_| !raw.lines().any(|v| v == "#hide-personal")) {
        let mut stat = [0; 7];
        if locations.len() < MAX_LOCATIONS && !locations.iter().any(|loc| loc.path == path)
            && fs::lstat(&path, &mut stat) == 0 && stat[0] == 1 && stat[2] & 1 == 0 {
            let at = locations.iter().position(|loc| loc.path == "/Applications")
                .map_or(locations.len(), |i| i + 1);
            locations.insert(at, Location { name: String::from(i18n::t("My Applications")), path });
        }
    }
    locations
}

fn personal_applications() -> Option<String> {
    if process::getuid() == 0 {
        Some(String::from("/System/axe/Applications"))
    } else {
        volumes::desktop_path().and_then(|path| path.strip_suffix("/Desktop")
            .map(|home| anyos_std::format!("{home}/Applications")))
    }
}

fn save_locations(locations: &[Location]) {
    let _ = finder_schema().register();
    let mut content = String::from(MIGRATION_MARKER);
    content.push_str("\n#favorites");
    if let Some(path) = personal_applications() {
        if !locations.iter().any(|loc| loc.path == path) && fs::lstat(&path, &mut [0; 7]) == 0 {
            content.push_str("\n#hide-personal");
        }
    }
    content.push('\n');
    for loc in locations.iter().take(MAX_LOCATIONS) {
        content.push_str(&loc.name);
        content.push('=');
        content.push_str(&loc.path);
        content.push('\n');
    }
    let _ = finder_schema().write_string("config/sidebar_locations_blob", content.trim_end());
}

fn location_name_for_path(path: &str) -> String {
    if path == "/" {
        return String::from("Root");
    }
    let trimmed = path.trim_end_matches('/');
    let last = trimmed.rsplit('/').next().unwrap_or(trimmed);
    if last.is_empty() {
        String::from(path)
    } else {
        String::from(last)
    }
}

// ============================================================================
// File entry
// ============================================================================

struct FileEntry {
    name: String,
    entry_type: u8,
    size: u32,
}

impl FileEntry {
    fn name_str(&self) -> &str {
        &self.name
    }

    /// `dir` is the folder this entry is in.
    fn shown_name(&self, dir: &str) -> &str {
        i18n::shown_name(dir, &self.name, self.entry_type == TYPE_DIR)
    }

    fn is_app_bundle(&self) -> bool {
        self.entry_type == TYPE_DIR && self.name_str().ends_with(".app")
    }
}

// ============================================================================
// Icon cache: decoded icons in physical pixels
// ============================================================================

struct CachedIcon {
    path: String,
    pixels: Vec<u32>,
    width: u32,
    height: u32,
}

struct IconCache {
    entries: Vec<CachedIcon>,
}

impl IconCache {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Load an icon for a square of `logical` units at the current scale.
    fn get_or_load(&mut self, path: &str, logical: u32) -> Option<(&[u32], u32, u32)> {
        let size = ui::dpi::scale_size(logical, ui::theme::get_scale_factor());
        let found = self.entries.iter().position(|e| e.path == path && e.width == size);
        let index = match found {
            Some(index) => index,
            None => {
                let icon = Icon::load_scaled(path, size)?;
                self.entries.push(CachedIcon {
                    path: String::from(path),
                    pixels: icon.pixels,
                    width: icon.width,
                    height: icon.height,
                });
                self.entries.len() - 1
            }
        };
        let e = &self.entries[index];
        Some((&e.pixels, e.width, e.height))
    }
}

// ============================================================================
// Application state
// ============================================================================

struct AppState {
    cwd: String,
    entries: Vec<FileEntry>,
    history: Vec<String>,
    history_pos: usize,
    sidebar_sel: usize,
    view_mode: u32,
    mimetypes: icons::MimeDb,
    icon_cache: IconCache,
    locations: Vec<Location>,
    // UI controls
    grid: ui::DataGrid,
    icon_scroll: ui::ScrollView,
    icon_flow: ui::FlowPanel,
    icon_empty: ui::Label,
    icon_item_ids: Vec<u32>,  // track created items for cleanup
    icon_selected: Vec<bool>, // per-item selection state in icon view
    icon_anchor: usize,       // anchor index for Shift+Click range selection
    path_field: ui::TextField,
    path_box: ui::View,
    crumbs: ui::View,
    editing_path: bool,
    view_buttons: [ui::IconButton; 3],
    btn_back: ui::IconButton,
    btn_fwd: ui::IconButton,
    sidebar_panel: ui::View,
    sidebar_item_ids: Vec<u32>,
    root_id: u32,
    quick_access_drop_idx: Option<usize>,
    quick_access_append: bool,
    volumes: Vec<Volume>,
    volume_item_ids: Vec<u32>,
    /// Full names of the rows in volume_item_ids.
    volume_names: Vec<String>,
    sidebar_scroll: ui::ScrollView,
    // Status bar
    network_task: Option<process::Thread>,
    share_names: Vec<(String, String, String)>,
    sb_items_label: ui::Label,
    sb_sel_label: ui::Label,
    // Context menu
    ctx_menu: ui::ContextMenu,
    ctx_menu_variant: u32, // 0=app, 1=dir, 2=file — set at right-click time
    // Rename panel
    rename_panel: ui::View,
    rename_field: ui::TextField,
    rename_active: bool,
    rename_idx: usize,
    // Clipboard for file copy/paste
    clip_files: Vec<String>,
    clip_is_cut: bool,
    // Copy/move operation state
    copy_op: Option<CopyOperation>,
}

/// State for an ongoing copy/move operation (timer-driven).
struct CopyOperation {
    sources: Vec<String>,
    dest_dir: String,
    is_cut: bool,
    current_idx: usize,
    total_files: u32,
    done_files: u32,
    cancelled: bool,
    // Dialog widgets
    win_id: u32,
    file_label_id: u32,
    progress_id: u32,
    count_label_id: u32,
    timer_id: u32,
}

anyos_std::global_app_state!(AppState);

// ============================================================================
// Directory reading
// ============================================================================

fn read_directory(path: &str) -> Vec<FileEntry> {
    read_entries(path).unwrap_or_default()
}

/// Everything in a folder, whatever the number and length of the names.
fn read_entries(path: &str) -> Option<Vec<FileEntry>> {
    let hidden = shows_hidden();
    let mut entries: Vec<FileEntry> = fs::read_dir(path)
        .ok()?
        .filter(|entry| hidden || !entry.name.starts_with('.'))
        .map(|entry| FileEntry { name: entry.name, entry_type: entry.file_type, size: entry.size })
        .collect();
    // Folders first, then in the order of the names that are shown
    entries.sort_by_cached_key(|e| {
        (core::cmp::Reverse(e.entry_type), anyos_std::names::sort_key(e.shown_name(path)), e.name.clone())
    });
    Some(entries)
}

const MENU_HIDDEN: u32 = 33;
static SHOW_HIDDEN: AtomicBool = AtomicBool::new(false);

/// Names that start with a dot are settings of programs. The menu "View" shows them.
fn shows_hidden() -> bool {
    SHOW_HIDDEN.load(Ordering::Relaxed)
}

fn hidden_flags() -> u32 {
    if shows_hidden() { ui::MENU_FLAG_CHECKED } else { 0 }
}

fn toggle_hidden(menu: &ui::MenuBar) {
    let show = !shows_hidden();
    SHOW_HIDDEN.store(show, Ordering::Relaxed);
    menu.update_item(MENU_HIDDEN, hidden_flags());
    let _ = finder_schema().write_bool("config/show_hidden", show);
    refresh_current();
}

// ============================================================================
// Path utilities
// ============================================================================

fn build_full_path(cwd: &str, name: &str) -> String {
    if cwd == "/" {
        let mut s = String::from("/");
        s.push_str(name);
        s
    } else {
        let mut s = String::from(cwd);
        s.push('/');
        s.push_str(name);
        s
    }
}

fn parent_path(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) => "/",
        Some(pos) => &path[..pos],
        None => "/",
    }
}

fn get_extension(name: &str) -> Option<&str> {
    match name.rfind('.') {
        Some(pos) if pos + 1 < name.len() => Some(&name[pos + 1..]),
        _ => None,
    }
}

fn fmt_size(size: u32) -> String {
    anyos_std::i18n::size(size as u64)
}

// ============================================================================
// File name helpers
// ============================================================================

/// Split "file.txt" into ("file", ".txt"). If no extension, ext is "".
fn split_name_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(pos) if pos > 0 => (&name[..pos], &name[pos..]),
        _ => (name, ""),
    }
}

/// Generate a unique destination path. If `dir/name` exists, try "Copy of name",
/// "Copy 2 of name", etc.
fn unique_dest_path(dir: &str, name: &str) -> String {
    let dest = build_full_path(dir, name);
    let mut stat_buf = [0u32; 7];
    if fs::stat(&dest, &mut stat_buf) != 0 {
        return dest; // Doesn't exist, use as-is
    }
    let (stem, ext) = split_name_ext(name);
    for i in 1..100u32 {
        let new_name = if i == 1 {
            i18n::tf("Copy of {}{}", &[&(stem), &(ext)])
        } else {
            i18n::tf("Copy {} of {}{}", &[&(i), &(stem), &(ext)])
        };
        let p = build_full_path(dir, &new_name);
        if fs::stat(&p, &mut stat_buf) != 0 {
            return p;
        }
    }
    build_full_path(dir, &i18n::tf("Copy of {}", &[&(name)]))
}

// ============================================================================
// Trash helpers
// ============================================================================

fn get_trash_dir() -> String {
    let mut buf = [0u8; 256];
    let len = anyos_std::env::get("HOME", &mut buf);
    let home = buf.get(..len as usize).and_then(|home| core::str::from_utf8(home).ok());
    let trash = match home.filter(|home| home.starts_with('/')) {
        Some(home) => anyos_std::format!("{}/.Trash", home.trim_end_matches('/')),
        None => {
            let len = anyos_std::process::getusername(anyos_std::process::getuid(), &mut buf);
            match buf.get(..len as usize).and_then(|name| core::str::from_utf8(name).ok()) {
                Some(name) if !name.is_empty() => anyos_std::format!("/Users/{}/.Trash", name),
                _ => String::from("/tmp/.Trash"),
            }
        }
    };
    // Ensure directory exists
    let mut stat_buf = [0u32; 7];
    if fs::stat(&trash, &mut stat_buf) != 0 {
        fs::mkdir(&trash);
    }
    trash
}

fn trash_info_path(trash_dir: &str) -> String {
    anyos_std::format!("{}/.trash_info.json", trash_dir)
}

fn load_trash_info(trash_dir: &str) -> anyos_std::json::Value {
    use anyos_std::json::Value;
    let path = trash_info_path(trash_dir);
    let fd = fs::open(&path, 0);
    if fd == u32::MAX {
        let mut root = Value::new_object();
        root.set("entries", Value::new_array());
        return root;
    }
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = fs::read(fd, &mut buf);
        if n == 0 || n == u32::MAX {
            break;
        }
        data.extend_from_slice(&buf[..n as usize]);
    }
    fs::close(fd);
    if let Ok(text) = core::str::from_utf8(&data) {
        if let Ok(val) = Value::parse(text) {
            return val;
        }
    }
    let mut root = Value::new_object();
    root.set("entries", Value::new_array());
    root
}

fn save_trash_info(trash_dir: &str, info: &anyos_std::json::Value) {
    let path = trash_info_path(trash_dir);
    let json_str = info.to_json_string_pretty();
    let _ = fs::write_bytes(&path, json_str.as_bytes());
}

fn now_string() -> String {
    let mut buf = [0u8; 8];
    anyos_std::timezone::local_time(&mut buf);
    let year = buf[0] as u16 | ((buf[1] as u16) << 8);
    let month = buf[2];
    let day = buf[3];
    let hour = buf[4];
    let min = buf[5];
    let sec = buf[6];
    anyos_std::format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        year,
        month,
        day,
        hour,
        min,
        sec
    )
}

/// Move a single file/dir to trash. Returns true on success.
fn move_to_trash_single(source_path: &str) -> bool {
    let trash_dir = get_trash_dir();
    let name = source_path.rsplit('/').next().unwrap_or("");
    if name.is_empty() {
        return false;
    }

    // Generate unique name in trash
    let trash_path = unique_dest_path(&trash_dir, name);
    let trash_name = trash_path.rsplit('/').next().unwrap_or(name);

    // Move file to trash
    if fs::rename(source_path, &trash_path) == u32::MAX {
        return false;
    }

    // Record metadata
    use anyos_std::json::Value;
    let mut info = load_trash_info(&trash_dir);
    let mut entry = Value::new_object();
    entry.set("name", Value::from(trash_name));
    entry.set("original_path", Value::from(source_path));
    entry.set("deleted_at", Value::from(now_string().as_str()));
    // Get mutable access to the "entries" array and push the new entry
    if let Some(obj) = info.as_object_mut() {
        if let Some(entries_val) = obj.get_mut("entries") {
            entries_val.push(entry);
        }
    }
    save_trash_info(&trash_dir, &info);
    true
}

/// Get the selected file indices (from grid multi-selection or icon view).
fn get_selected_indices() -> Vec<usize> {
    let s = app();
    let n = s.entries.len();
    let mut indices = Vec::new();

    if s.view_mode == VIEW_ICONS {
        for i in 0..s.icon_selected.len().min(n) {
            if s.icon_selected[i] {
                indices.push(i);
            }
        }
    }

    if s.view_mode != VIEW_ICONS {
        // Hidden views must never contribute stale selection.
        for i in 0..n {
            if s.grid.is_row_selected(i as u32) {
                indices.push(i);
            }
        }
    }

    indices
}

// ============================================================================
// Icon path resolution (same logic as original — folder, .app, mimetype)
// ============================================================================

fn resolve_icon_path(s: &AppState, entry_idx: usize) -> String {
    let entry = &s.entries[entry_idx];
    let path = build_full_path(&s.cwd, entry.name_str());
    icons::entry_icon_path(&path, entry.entry_type == TYPE_DIR, &s.mimetypes)
}

// ============================================================================
// Navigation
// ============================================================================

fn clear_selection() {
    let s = app();
    s.grid.set_selected_row(u32::MAX);
    s.icon_selected.clear();
    s.icon_anchor = 0;
}

fn navigate(path: &str) {
    // Validate that the path exists and is a directory.
    let mut stat_buf = [0u32; 7];
    let stat_ok = if path.len() > 255 || path.contains('\0') { u32::MAX } else { fs::stat(path, &mut stat_buf) };
    if stat_ok != 0 || stat_buf[0] != TYPE_DIR as u32 {
        let msg = i18n::tf("Path not found:\n{}", &[&(path)]);
        ui::MessageBox::show(ui::MessageBoxType::Alert, &msg, None);
        let s = app();
        s.path_field.set_text(&s.cwd);
        s.path_field.select_all();
        return;
    }

    open_directory(path, read_directory(path));
}

fn open_directory(path: &str, entries: Vec<FileEntry>) {
    clear_selection();
    let s = app();
    if s.history_pos + 1 < s.history.len() {
        s.history.truncate(s.history_pos + 1);
    }
    s.cwd = String::from(path);
    s.entries = entries;
    s.history.push(s.cwd.clone());
    s.history_pos = s.history.len() - 1;
    sync_sidebar(path);
    refresh_ui();
}

fn navigate_back() {
    let s = app();
    if s.history_pos == 0 {
        return;
    }
    s.history_pos -= 1;
    let path = s.history[s.history_pos].clone();
    s.cwd = path.clone();
    s.entries = read_directory(&path);
    clear_selection();
    sync_sidebar(&path);
    refresh_ui();
}

fn navigate_forward() {
    let s = app();
    if s.history_pos + 1 >= s.history.len() {
        return;
    }
    s.history_pos += 1;
    let path = s.history[s.history_pos].clone();
    s.cwd = path.clone();
    s.entries = read_directory(&path);
    clear_selection();
    sync_sidebar(&path);
    refresh_ui();
}

fn navigate_up() {
    let s = app();
    if s.cwd == "/" {
        return;
    }
    let parent = String::from(parent_path(&s.cwd));
    navigate(&parent);
}

fn refresh_current() {
    let s = app();
    let path = s.cwd.clone();
    s.entries = read_directory(&path);
    refresh_ui();
}

fn sync_sidebar(path: &str) {
    let s = app();
    s.sidebar_sel = s.locations.len(); // none
    for (i, loc) in s.locations.iter().enumerate() {
        if loc.path.eq_ignore_ascii_case(path) {
            s.sidebar_sel = i;
            break;
        }
    }
}

// ============================================================================
// Open / launch
// ============================================================================

fn open_entry(idx: usize) {
    let s = app();
    if idx >= s.entries.len() {
        return;
    }

    let name = String::from(s.entries[idx].name_str());
    let entry_type = s.entries[idx].entry_type;
    let is_app = s.entries[idx].is_app_bundle();

    if entry_type == TYPE_DIR {
        if is_app {
            let full_path = build_full_path(&s.cwd, &name);
            process::launch_app(&full_path, "");
            return;
        }
        let new_path = build_full_path(&s.cwd, &name);
        navigate(&new_path);
    } else {
        let full_path = build_full_path(&s.cwd, &name);
        let ext = match name.rfind('.') {
            Some(pos) => &name[pos + 1..],
            None => "",
        };
        if !ext.is_empty() {
            if let Some(app_path) = s.mimetypes.app_for_ext(ext) {
                // spawn_piped has a 256-byte argument buffer. Never silently
                // launch a different file through a truncated path.
                if let Some(args) = open_arguments(app_path, &full_path) {
                    process::launch_app(app_path, &args);
                }
                return;
            }
        }
        if disc_image::is_image(&name) {
            match disc_image::open(&full_path) {
                Ok(folder) => navigate(&folder),
                Err(reason) => ui::MessageBox::show(ui::MessageBoxType::Alert, i18n::t(reason), None),
            }
        } else if is_program(&full_path) {
            process::spawn(&full_path, &full_path);
        } else {
            show_open_with(idx);
        }
    }
}

/// Whether a file holds machine code. Data must never be started: the loader
/// takes any bytes that are not an ELF image as a flat program.
fn is_program(path: &str) -> bool {
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return false;
    }
    let mut head = [0u8; 4];
    let read = fs::read(fd, &mut head);
    fs::close(fd);
    // Flat programs begin with the prologue of `_start`: push rax; call.
    read == 4 && (head == *b"\x7fELF" || head[..2] == [0x50, 0xE8])
}

fn show_package_contents(idx: usize) {
    let s = app();
    if idx >= s.entries.len() {
        return;
    }
    let name = String::from(s.entries[idx].name_str());
    let new_path = build_full_path(&s.cwd, &name);
    navigate(&new_path);
}

// ============================================================================
// Context menu handler
// ============================================================================

fn copy_path(idx: usize) {
    let s = app();
    if idx >= s.entries.len() {
        return;
    }
    let name = s.entries[idx].name_str();
    let fp = build_full_path(&s.cwd, name);
    copy_path_text(fp.as_str());
}

fn copy_path_text(path: &str) {
    let s = app();
    ui::clipboard_set(path);
    s.sb_sel_label.set_text(i18n::t("Path copied"));
}

fn copy_location_path(idx: usize) {
    let s = app();
    if idx < s.locations.len() {
        copy_path_text(&s.locations[idx].path);
    }
}

fn copy_volume_path(idx: usize) {
    let s = app();
    if idx < s.volumes.len() {
        copy_path_text(&s.volumes[idx].mount_path);
    }
}

fn open_location(idx: usize) {
    let s = app();
    if idx < s.locations.len() {
        let path = s.locations[idx].path.clone();
        navigate(&path);
    }
}

fn open_volume(idx: usize) {
    let s = app();
    if idx < s.volumes.len() {
        let path = s.volumes[idx].mount_path.clone();
        navigate(&path);
    }
}

fn eject_volume(idx: usize) {
    if app().volumes.get(idx).is_some_and(Volume::eject) {
        update_volumes();
    } else {
        ui::show_notification(i18n::t("Finder"), i18n::t("Could not eject this volume."), None, 3500);
    }
}

fn update_volumes() {
    let volumes = discover_volumes();
    let s = app();
    if s.volumes == volumes { return; }
    let lost = s.volumes.iter().any(|v| !volumes.contains(v) &&
        (s.cwd == v.mount_path || s.cwd.strip_prefix(&v.mount_path).is_some_and(|p| p.starts_with('/'))));
    rebuild_sidebar();
    if lost { navigate("/"); }
}

extern "C" fn sidebar_menu_handler(control_id: u32, _event_type: u32, userdata: u64) {
    let idx = userdata as usize;
    match ui::Control::from_id(control_id).get_state() {
        0 => open_location(idx),
        1 => copy_location_path(idx),
        2 if idx < app().locations.len() => {
            app().locations.remove(idx);
            save_and_rebuild_sidebar();
        }
        _ => {}
    }
}

extern "C" fn volume_menu_handler(control_id: u32, _event_type: u32, userdata: u64) {
    let idx = userdata as usize;
    let action = ui::Control::from_id(control_id).get_state();
    match action {
        0 => open_volume(idx),
        1 => copy_volume_path(idx),
        3 => eject_volume(idx),
        _ => {}
    }
}

fn attach_sidebar_menu(target: &ui::Label, panel: &ui::View, loc_idx: usize) {
    let menu = ui::ContextMenu::new(&anyos_std::format!("{}|{}|{}", i18n::t("Open"), i18n::t("Copy Path"), i18n::t("Remove from Favorites")));
    menu.on_click_raw(sidebar_menu_handler, loc_idx as u64);
    target.set_context_menu(&menu);
    panel.add(&menu);
}

fn attach_volume_menu(
    target: &ui::Label,
    panel: &ui::View,
    vol_idx: usize,
    is_network: bool,
    can_eject: bool,
) {
    let items = if is_network {
        i18n::t("Open|Copy Path|-|Unmount")
    } else if can_eject {
        i18n::t("Open|Copy Path|-|Eject")
    } else {
        i18n::t("Open|Copy Path")
    };
    let menu = ui::ContextMenu::new(items);
    menu.on_click_raw(volume_menu_handler, vol_idx as u64);
    target.set_context_menu(&menu);
    panel.add(&menu);
}

fn open_root_location() {
    navigate("/");
}

extern "C" fn root_menu_handler(control_id: u32, _event_type: u32, _userdata: u64) {
    match ui::Control::from_id(control_id).get_state() {
        0 => open_root_location(),
        1 => copy_path_text("/"),
        _ => {}
    }
}

fn attach_root_menu(target: &ui::Label, panel: &ui::View) {
    let menu = ui::ContextMenu::new(i18n::t("Open|Copy Path"));
    menu.on_click_raw(root_menu_handler, 0);
    target.set_context_menu(&menu);
    panel.add(&menu);
}

fn add_sidebar_section(panel: &ui::View, text: &str, top_margin: i32) -> ui::Label {
    let hdr = ui::Label::new(text);
    hdr.set_dock(ui::DOCK_TOP);
    hdr.set_size(160, 22);
    hdr.set_font_size(12);
    hdr.set_text_color(ui::theme::colors().text_secondary);
    hdr.set_padding(16, 3, 8, 0);
    hdr.set_margin(0, top_margin, 0, 2);
    panel.add(&hdr);
    hdr
}

fn save_and_rebuild_sidebar() {
    let s = app();
    save_locations(&s.locations);
    let cwd = s.cwd.clone();
    s.quick_access_drop_idx = None;
    s.quick_access_append = false;
    sync_sidebar(&cwd);
    rebuild_sidebar();
}

fn move_quick_access(from: usize, mut to: usize) {
    let s = app();
    if from >= s.locations.len() || to > s.locations.len() || from == to {
        return;
    }
    let loc = s.locations.remove(from);
    if from < to {
        to -= 1;
    }
    if to > s.locations.len() {
        to = s.locations.len();
    }
    s.locations.insert(to, loc);
    save_and_rebuild_sidebar();
}

fn add_quick_access_path(path: &str, mut insert_at: usize) {
    if !path.starts_with('/') || path.trim() != path || path.chars().any(char::is_control) { return; }
    let mut stat_buf = [0u32; 7];
    if fs::stat(path, &mut stat_buf) != 0 || stat_buf[0] != TYPE_DIR as u32 {
        return;
    }

    let s = app();
    if let Some(existing) = s.locations.iter().position(|loc| loc.path.as_str() == path) {
        move_quick_access(existing, insert_at);
        return;
    }
    if insert_at > s.locations.len() {
        insert_at = s.locations.len();
    }
    if s.locations.len() >= MAX_LOCATIONS {
        s.sb_sel_label.set_text(i18n::t("Favorites is full"));
        return;
    }
    s.locations.insert(
        insert_at,
        Location {
            name: location_name_for_path(path).replace('=', "＝"),
            path: String::from(path),
        },
    );
    save_and_rebuild_sidebar();
}

fn handle_quick_access_drop(target_idx: Option<usize>) {
    let at = target_idx.unwrap_or(app().locations.len());
    let paths = ui::drag_get_files();
    if paths.is_empty() {
        let text = ui::drag_get_text();
        if let Some(from) = text.strip_prefix("qa:").and_then(|v| v.parse().ok()) {
            move_quick_access(from, at);
        } else {
            add_quick_access_path(&text, at);
        }
    } else {
        for path in paths.iter().rev() {
            add_quick_access_path(path, at);
        }
    }
}

extern "C" fn sidebar_drag_start_handler(_control_id: u32, _event_type: u32, userdata: u64) {
    let idx = userdata as usize;
    ui::drag_set_text(&anyos_std::format!("qa:{}", idx));
}

extern "C" fn sidebar_drag_enter_handler(_control_id: u32, _event_type: u32, _userdata: u64) {
    let idx = Some(_userdata as usize);
    ui::drag_accept(ui::DND_EFFECT_COPY);
    set_quick_access_drop_preview(idx, false);
}

extern "C" fn sidebar_drag_leave_handler(_control_id: u32, _event_type: u32, _userdata: u64) {
    clear_quick_access_drop_preview();
}

extern "C" fn sidebar_drop_handler(_control_id: u32, _event_type: u32, userdata: u64) {
    clear_quick_access_drop_preview();
    handle_quick_access_drop(Some(userdata as usize));
}

extern "C" fn quick_access_header_drag_enter(control_id: u32, _event_type: u32, _userdata: u64) {
    let ctrl = ui::Control::from_id(control_id);
    ctrl.set_color(0x223C7CFF);
    ctrl.set_text_color(0xFFB0C7FF);
    ui::drag_accept(ui::DND_EFFECT_COPY);
    set_quick_access_drop_preview(None, true);
}

extern "C" fn quick_access_header_drag_leave(control_id: u32, _event_type: u32, _userdata: u64) {
    let ctrl = ui::Control::from_id(control_id);
    ctrl.set_color(0x00000000);
    ctrl.set_text_color(ui::theme::colors().text_secondary);
    clear_quick_access_drop_preview();
}

extern "C" fn quick_access_header_drop_handler(control_id: u32, _event_type: u32, _userdata: u64) {
    quick_access_header_drag_leave(control_id, 0, 0);
    handle_quick_access_drop(None);
}

extern "C" fn root_click(_: u32, _: u32, _: u64) {
    open_root_location();
}

fn sidebar_row(name: &str, glyph: &str, tint: u32, eject_index: Option<usize>) -> (ui::View, ui::Label, ui::ImageView) {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(176, 30);
    row.set_margin(7, 1, 7, 1);
    row.set_color(0);
    let label = ui::Label::new(name);
    label.set_dock(ui::DOCK_FILL);
    label.set_font_size(13);
    label.set_text_color(ui::theme::colors().text);
    label.set_padding(36, 7, 6, 0);
    if let Some(vi) = eject_index {
        let eject = ui::Label::new("\u{23CF}");
        eject.set_dock(ui::DOCK_RIGHT);
        eject.set_size(24, 30);
        eject.set_font_size(13);
        eject.set_text_align(ui::TEXT_ALIGN_CENTER);
        eject.set_text_color(tint);
        eject.on_click_raw(eject_click_handler, vi as u64);
        row.add(&eject);
    }
    row.add(&label);
    let image = ui::ImageView::new(18, 18);
    image.set_position(10, 6);
    if let Some(icon) = Icon::system(glyph, ui::IconType::Outline, tint, 18)
        .or_else(|| Icon::system("folder", ui::IconType::Outline, tint, 18)) {
        image.set_pixels(&icon.pixels, icon.width, icon.height);
    }
    row.add(&image);
    (row, label, image)
}

fn rebuild_sidebar() {
    let s = app();
    s.sidebar_panel.clear();
    s.sidebar_item_ids.clear();
    s.quick_access_drop_idx = None;
    s.quick_access_append = false;
    s.volume_item_ids.clear();
    s.volumes = discover_volumes();
    s.share_names.retain(|(root, _, _)| s.volumes.iter().any(|v| v.network && v.mount_path == *root));

    let tc = ui::theme::colors();
    let quick_header = add_sidebar_section(&s.sidebar_panel, i18n::t("Favorites"), 10);
    quick_header.set_drop_target(true);
    quick_header.on_drag_enter_raw(quick_access_header_drag_enter, 0);
    quick_header.on_drag_leave_raw(quick_access_header_drag_leave, 0);
    quick_header.on_drop_raw(quick_access_header_drop_handler, 0);

    for (i, loc) in s.locations.iter().enumerate() {
        let glyph = match loc.path.as_str() {
            "/Applications" => "apps",
            "/Applications/Management" => "tools",
            "/System" => "settings",
            "/Libraries" => "books",
            "/System/bin" => "terminal",
            "/" => "device-desktop",
            path if path.ends_with("/Desktop") => "device-desktop",
            path if path.ends_with("/Documents") => "files",
            path if path.ends_with("/Downloads") => "download",
            path if path.ends_with("/Pictures") => "photo",
            path if path.ends_with("/Applications") => "apps",
            _ => "folder",
        };
        let (row, item, icon) = sidebar_row(i18n::t(&loc.name), glyph, tc.accent, None);
        item.set_tooltip(&loc.path);
        for id in [item.id(), icon.id()] {
            let target = ui::Control::from_id(id);
            target.on_click_raw(sidebar_click_handler, i as u64);
            target.set_draggable(true);
            target.set_drop_target(true);
            target.on_drag_start_raw(sidebar_drag_start_handler, i as u64);
            target.on_drag_enter_raw(sidebar_drag_enter_handler, i as u64);
            target.on_drag_leave_raw(sidebar_drag_leave_handler, i as u64);
            target.on_drop_raw(sidebar_drop_handler, i as u64);
        }
        attach_sidebar_menu(&item, &s.sidebar_panel, i);
        s.sidebar_item_ids.push(item.id());
        s.sidebar_panel.add(&row);
    }

    add_sidebar_section(&s.sidebar_panel, i18n::t("Drives"), 12);
    let (row, root, icon) = sidebar_row("anyOS HD", "server", tc.text_secondary, None);
    root.on_click(|_| open_root_location());
    icon.on_click_raw(root_click, 0);
    attach_root_menu(&root, &s.sidebar_panel);
    s.root_id = root.id();
    s.sidebar_panel.add(&row);
    s.volume_item_ids.resize(s.volumes.len(), 0);
    s.volume_names = alloc::vec![String::new(); s.volumes.len()];
    let network = s.volumes.iter().any(|v| v.network);
    for remote in [false, true] {
        if remote {
            if !network { break; }
            add_sidebar_section(&s.sidebar_panel, i18n::t("Network"), 12);
        }
        for (vi, vol) in s.volumes.iter().enumerate().filter(|(_, v)| v.network == remote) {
            let glyph = if remote { "network" } else if vol.transport == 4 { "device-sd-card" } else if vol.transport == 3 { "device-usb" }
                else if vol.fs_type.eq_ignore_ascii_case("iso9660") { "disc" } else { "server" };
            let share = s.share_names.iter().find(|(root, _, _)| vol.mount_path == *root);
            let name = share.map_or(vol.name.as_str(), |(_, _, name)| name.as_str());
            let (row, label, icon) = sidebar_row(name, glyph, tc.text_secondary, vol.can_eject().then_some(vi));
            if let Some((_, host, share)) = share {
                label.set_tooltip(&anyos_std::format!(r"\\{}\{}", host, share));
            } else {
                label.set_tooltip(&anyos_std::format!("{} · {} · {}", name, vol.mount_path, vol.fs_type));
            }
            label.on_click_raw(volume_click_handler, vi as u64);
            icon.on_click_raw(volume_click_handler, vi as u64);
            attach_volume_menu(&label, &s.sidebar_panel, vi, remote, vol.can_eject());
            s.volume_item_ids[vi] = label.id();
            s.volume_names[vi] = String::from(name);
            s.sidebar_panel.add(&row);
        }
    }
    let rows = s.locations.len() + 1 + s.volumes.len();
    s.sidebar_panel.set_size(0, rows as u32 * 32 + if network { 114 } else { 78 });

    fit_volume_names();
    refresh_sidebar_selection_visuals();
}

/// Shortens drive names in the middle: the number at the end tells two drives
/// of one model apart.
fn fit_volume_names() {
    let s = app();
    // No size before the first layout
    let panel = match s.sidebar_scroll.get_size().0 { 0 => SIDEBAR_WIDTH, width => width };
    for ((&id, name), vol) in s.volume_item_ids.iter().zip(&s.volume_names).zip(&s.volumes) {
        // Margins and paddings of sidebar_row
        let taken = 56 + if vol.can_eject() { 24 } else { 0 };
        if id == 0 || panel <= taken { continue; }
        let text = label::shorten(name, |line| ui::measure_text(line, 0, 13).0 <= panel - taken);
        ui::Control::from_id(id).set_text(&text);
    }
}

fn pin_selection() {
    let selected = get_selected_indices();
    let s = app();
    let path = match selected.first().and_then(|&i| s.entries.get(i)) {
        Some(entry) if entry.entry_type == TYPE_DIR => build_full_path(&s.cwd, entry.name_str()),
        _ => s.cwd.clone(),
    };
    if !s.locations.iter().any(|loc| loc.path == path) {
        add_quick_access_path(&path, s.locations.len());
    }
}

fn transfer_to(moving: bool) {
    let selected = get_selected_indices();
    let s = app();
    if s.copy_op.is_some() { return; }
    if selected.is_empty() {
        s.sb_sel_label.set_text(i18n::t("Select files or folders first"));
        return;
    }
    let sources = selected.iter().map(|&i| build_full_path(&s.cwd, s.entries[i].name_str())).collect();
    if let Some(dir) = ui::FileDialog::open_folder() {
        start_copy_operation(sources, dir, moving);
    }
}

fn copy_selected() {
    let indices = get_selected_indices();
    if indices.is_empty() {
        return;
    }
    let s = app();
    s.clip_files.clear();
    for &idx in &indices {
        if idx < s.entries.len() {
            let name = s.entries[idx].name_str();
            s.clip_files.push(build_full_path(&s.cwd, name));
        }
    }
    s.clip_is_cut = false;
    let msg = if s.clip_files.len() == 1 {
        String::from(i18n::t("Copied"))
    } else {
        i18n::tf("{} items copied", &[&(s.clip_files.len())])
    };
    s.sb_sel_label.set_text(&msg);
}

fn cut_selected() {
    let indices = get_selected_indices();
    if indices.is_empty() {
        return;
    }
    let s = app();
    s.clip_files.clear();
    for &idx in &indices {
        if idx < s.entries.len() {
            let name = s.entries[idx].name_str();
            s.clip_files.push(build_full_path(&s.cwd, name));
        }
    }
    s.clip_is_cut = true;
    let msg = if s.clip_files.len() == 1 {
        String::from(i18n::t("Item cut"))
    } else {
        i18n::tf("{} items cut", &[&(s.clip_files.len())])
    };
    s.sb_sel_label.set_text(&msg);
}

/// Say so when nothing can be changed at this place.
fn refuse_read_only(path: &str) -> bool {
    let refuse = volumes::read_only(path);
    if refuse {
        app().sb_sel_label.set_text(i18n::t("This drive can only be read"));
    }
    refuse
}

fn paste_entry() {
    let s = app();
    if s.clip_files.is_empty() {
        s.sb_sel_label.set_text(i18n::t("Nothing to paste"));
        return;
    }

    let sources = s.clip_files.clone();
    let is_cut = s.clip_is_cut;
    let dest_dir = s.cwd.clone();

    if s.copy_op.is_some() || refuse_read_only(&dest_dir) { return; }
    if is_cut && sources.iter().any(|path| refused(path)) { return; }
    if sources.len() == 1 {
        let src = &sources[0];
        let ok = if is_cut {
            transfers::move_to(src, &dest_dir)
        } else {
            transfers::copy_to(src, &dest_dir).is_some()
        };
        if ok && is_cut { app().clip_files.clear(); }
        refresh_current();
        let status = match (is_cut, ok) {
            (true, true) => "Moved",
            (true, false) => "Move failed",
            (false, true) => "Pasted",
            (false, false) => "Paste failed",
        };
        app().sb_sel_label.set_text(i18n::t(status));
        return;
    }

    // Multiple files — show progress dialog
    start_copy_operation(sources, dest_dir, is_cut);
}

fn start_copy_operation(sources: Vec<String>, dest_dir: String, is_cut: bool) {
    if sources.is_empty() || app().copy_op.is_some() { return; }
    let tc = ui::theme::colors();
    let total = sources.len() as u32;
    let title = if is_cut {
        i18n::t("Moving Files")
    } else {
        i18n::t("Copying Files")
    };

    let win = ui::Window::new_with_flags(
        title,
        -1,
        -1,
        420,
        160,
        ui::WIN_FLAG_NOT_RESIZABLE
            | ui::WIN_FLAG_NO_MINIMIZE
            | ui::WIN_FLAG_NO_MAXIMIZE
            | ui::WIN_FLAG_ALWAYS_ON_TOP,
    );
    win.set_color(tc.window_bg);

    let file_label = ui::Label::new("");
    file_label.set_position(16, 16);
    file_label.set_size(388, 18);
    file_label.set_font_size(12);
    file_label.set_text_color(tc.text);
    win.add(&file_label);

    let dest_label = ui::Label::new(&anyos_std::format!("To: {}", dest_dir));
    dest_label.set_position(16, 38);
    dest_label.set_size(388, 18);
    dest_label.set_font_size(11);
    dest_label.set_text_color(tc.text_secondary);
    win.add(&dest_label);

    let count_label = ui::Label::new(&i18n::tf("0 of {} files", &[&(total)]));
    count_label.set_position(16, 60);
    count_label.set_size(388, 18);
    count_label.set_font_size(12);
    count_label.set_text_color(tc.text);
    win.add(&count_label);

    let progress = ui::ProgressBar::new(0);
    progress.set_position(16, 84);
    progress.set_size(388, 18);
    win.add(&progress);

    let cancel_btn = ui::Button::new(i18n::t("Cancel"));
    cancel_btn.set_position(330, 114);
    cancel_btn.set_size(74, 28);
    cancel_btn.on_click(|_| {
        if let Some(ref mut op) = app().copy_op {
            op.cancelled = true;
        }
    });
    win.add(&cancel_btn);

    let win_id = win.id();
    let file_label_id = file_label.id();
    let progress_id = progress.id();
    let count_label_id = count_label.id();

    let s = app();
    s.copy_op = Some(CopyOperation {
        sources,
        dest_dir,
        is_cut,
        current_idx: 0,
        total_files: total,
        done_files: 0,
        cancelled: false,
        win_id,
        file_label_id,
        progress_id,
        count_label_id,
        timer_id: 0,
    });

    let timer_id = ui::set_timer(10, || {
        copy_operation_tick();
    });
    if let Some(ref mut op) = app().copy_op {
        op.timer_id = timer_id;
    }
}

fn copy_operation_tick() {
    let s = app();
    let op = match s.copy_op.as_mut() {
        Some(o) => o,
        None => return,
    };

    if op.cancelled || op.current_idx >= op.sources.len() {
        // Done or cancelled — clean up
        let timer_id = op.timer_id;
        let win_id = op.win_id;
        let was_cut = op.is_cut;
        let cancelled = op.cancelled;
        let done = op.done_files;
        let failed = op.current_idx as u32 - done;
        let clear_cut = was_cut && !cancelled && failed == 0 && s.clip_is_cut && s.clip_files == op.sources;
        ui::kill_timer(timer_id);
        // Destroy dialog window by reconstructing Window from saved ID.
        // Window is a newtype wrapper (Container(Control(u32))), same size as u32.
        let dialog_win: ui::Window = unsafe { core::mem::transmute(win_id) };
        dialog_win.destroy();
        let s = app();
        s.copy_op = None;
        if clear_cut {
            s.clip_files.clear();
        }
        refresh_current();
        if failed != 0 {
            s.sb_sel_label.set_text(&anyos_std::format!("{} · {}", failed, i18n::t("items failed")));
        } else if cancelled {
            s.sb_sel_label
                .set_text(&i18n::tf("{} files processed (cancelled)", &[&(done)]));
        } else {
            let text = if was_cut { "{} files moved" } else { "{} files copied" };
            s.sb_sel_label.set_text(&i18n::tf(text, &[&done]));
        }
        return;
    }

    // Process one file per tick
    let src = op.sources[op.current_idx].clone();
    let dest_dir = op.dest_dir.clone();
    let is_cut = op.is_cut;

    let src_name = src.rsplit('/').next().unwrap_or("");
    let text = if is_cut { "Moving: {}" } else { "Copying: {}" };
    ui::Control::from_id(op.file_label_id).set_text(&i18n::tf(text, &[&src_name]));

    let ok = if is_cut {
        transfers::move_to(&src, &dest_dir)
    } else {
        transfers::copy_to(&src, &dest_dir).is_some()
    };
    let op = app().copy_op.as_mut().unwrap();
    op.current_idx += 1;
    if ok {
        op.done_files += 1;
    }

    let pct = if op.total_files > 0 {
        (op.done_files * 100 / op.total_files).min(100)
    } else {
        0
    };
    ui::Control::from_id(op.progress_id).set_state(pct);
    ui::Control::from_id(op.count_label_id).set_text(&i18n::tf("{} of {} files", &[&(op.done_files), &(op.total_files)]));
}

fn confirm_delete() {
    let indices = get_selected_indices();
    if indices.is_empty() {
        return;
    }

    // Collect names for the confirmation message
    let s = app();
    let mut paths = Vec::new();
    let mut names = Vec::new();
    for &idx in &indices {
        if idx < s.entries.len() {
            let name = String::from(s.entries[idx].name_str());
            paths.push(build_full_path(&s.cwd, &name));
            names.push(name);
        }
    }
    if paths.is_empty() {
        return;
    }
    if paths.iter().any(|path| refused(path)) {
        return;
    }
    if refuse_read_only(&paths[0]) {
        return;
    }
    if transfers::in_directory(&paths[0], &get_trash_dir()) {
        confirm_permanent_delete(paths, i18n::t("This cannot be undone."));
        return;
    }

    let msg = if names.len() == 1 {
        i18n::tf("Move \"{}\" to Trash?", &[&(names[0])])
    } else {
        i18n::tf("Move {} items to Trash?", &[&(names.len())])
    };

    ui::MessageBox::confirm(&msg, "", i18n::t("Move to Trash"), move || {
        let total = paths.len();
        // The trash is on the system volume. Files elsewhere stay for now.
        let left: Vec<String> = paths.into_iter().filter(|p| !move_to_trash_single(p)).collect();
        refresh_current();
        let moved = total - left.len();
        if moved == 1 {
            app().sb_sel_label.set_text(i18n::t("Moved to Trash"));
        } else if moved > 1 {
            let msg = i18n::tf("{} items moved to Trash", &[&moved]);
            app().sb_sel_label.set_text(&msg);
        }
        if !left.is_empty() {
            confirm_permanent_delete(left, i18n::t("Moving to the Trash is not possible here."));
        }
    });
}

/// For files that are in the trash already, or on another volume such as a
/// USB stick, which cannot go there.
fn confirm_permanent_delete(paths: Vec<String>, detail: &str) {
    let question = if paths.len() == 1 {
        let name = paths[0].rsplit('/').next().unwrap_or("");
        i18n::tf("Delete \"{}\" permanently?", &[&name])
    } else {
        i18n::tf("Delete {} items permanently?", &[&paths.len()])
    };
    ui::MessageBox::confirm(
        &question,
        detail,
        i18n::t("Delete"),
        move || {
            let failed = paths.iter().filter(|p| !fs::remove_tree(p)).count();
            refresh_current();
            app().sb_sel_label.set_text(if failed == 0 {
                i18n::t("Deleted")
            } else {
                i18n::t("Not everything could be deleted")
            });
        },
    );
}

/// Says why an item has to stay as it is, before anything is asked about it.
fn refused(path: &str) -> bool {
    let reason = if transfers::protected(path) {
        i18n::t("anyOS needs this item. It cannot be deleted, moved or renamed.")
    } else if transfers::for_all_users(path) && !anyos_std::authorization::Action::Applications.allowed() {
        i18n::t("This app is there for all users. Only an administrator can change it. You can remove it in Settings or in the App Store.")
    } else if volumes::in_use(path) {
        i18n::t("A drive is mounted in this folder. Eject the drive first, then you can move, rename or delete the folder.")
    } else {
        return false;
    };
    ui::MessageBox::show(ui::MessageBoxType::Info, reason, None);
    true
}

fn start_rename(idx: usize) {
    let s = app();
    if idx >= s.entries.len() {
        return;
    }
    if refused(&build_full_path(&s.cwd, s.entries[idx].name_str())) {
        return;
    }
    let name = s.entries[idx].name_str();
    s.rename_idx = idx;
    s.rename_active = true;
    s.rename_panel.set_visible(true);
    s.rename_field.set_text(name);
    s.rename_field.focus();
}

fn close_rename() {
    let s = app();
    s.rename_active = false;
    s.rename_panel.set_visible(false);
}

fn apply_rename() {
    let s = app();
    let idx = s.rename_idx;
    if idx >= s.entries.len() {
        close_rename();
        return;
    }

    let mut buf = [0u8; 256];
    let len = s.rename_field.get_text(&mut buf);
    if len == 0 {
        close_rename();
        return;
    }
    let new_name = match core::str::from_utf8(&buf[..len as usize]) {
        Ok(n) => n.trim(),
        Err(_) => {
            close_rename();
            return;
        }
    };
    if new_name.is_empty() {
        close_rename();
        return;
    }

    let old_name = s.entries[idx].name_str();
    if new_name == old_name {
        close_rename();
        return;
    }

    let old_path = build_full_path(&s.cwd, old_name);
    let new_path = build_full_path(&s.cwd, new_name);

    if fs::rename(&old_path, &new_path) == u32::MAX {
        if !refuse_read_only(&old_path) {
            s.sb_sel_label.set_text(i18n::t("Rename failed"));
        }
        close_rename();
        return;
    }

    // Update clipboard paths if the renamed file was in the clipboard
    for p in s.clip_files.iter_mut() {
        if p.as_str() == old_path.as_str() {
            *p = new_path.clone();
        }
    }

    s.sb_sel_label.set_text(i18n::t("Renamed"));
    close_rename();
    refresh_current();
}

/// Add an .app bundle to the user's dock config.
fn add_to_dock(idx: usize) {
    let s = app();
    if idx >= s.entries.len() {
        return;
    }

    let entry = &s.entries[idx];
    let name = entry.name_str();
    let full_path = build_full_path(&s.cwd, name);

    // Derive display name (strip .app suffix)
    let app_name = name.strip_suffix(".app").unwrap_or(name);

    let _ = dock_schema().register();
    let mut existing = dock_schema()
        .read_string("config/pinned_items_blob")
        .unwrap_or_default();

    // Check if already in dock
    for line in existing.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(path) = line.splitn(2, '|').nth(1) {
            if path.trim() == full_path {
                s.sb_sel_label.set_text(i18n::t("Already in Dock"));
                return;
            }
        }
    }

    // Append new entry
    if !existing.ends_with('\n') && !existing.is_empty() {
        existing.push('\n');
    }
    existing.push_str(app_name);
    existing.push('|');
    existing.push_str(&full_path);
    existing.push('\n');

    let _ = dock_schema().write_string("config/pinned_items_blob", &existing);

    // Notify the dock to reload its config via IPC channel
    let dock_chan = anyos_std::ipc::evt_chan_create("dock");
    anyos_std::ipc::evt_chan_emit(dock_chan, &[1, 0, 0, 0, 0]);

    s.sb_sel_label.set_text(i18n::t("Added to Dock"));
}

fn handle_context_action(index: u32) {
    // Use the menu variant that was stored at right-click time (by update_context_menu),
    // NOT the current entry type — the directory or selection may have changed since then.
    let mut variant = app().ctx_menu_variant;
    let mut index = index;
    if variant == 4 {
        if index == 2 {
            show_share_with();
            return;
        }
        variant = 2;
        index -= (index > 2) as u32;
    }

    // Variant 3 = background menu (no selection), only Paste at index 0
    if variant == 3 {
        if index == 0 {
            paste_entry();
        }
        return;
    }

    // Resolve paste index for the active variant (paste needs no selection)
    // variant 0: Open|Add to Dock|Show Package Contents|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties
    // variant 1: Open|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties
    // variant 2: Open|Open With...|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties
    // variant 4: like 2 with Share With... in third place
    let paste_idx = match variant {
        0 => 6u32,
        1 => 4,
        _ => 5,
    };
    if index == paste_idx {
        paste_entry();
        return;
    }

    // All other actions require a valid selection
    let s = app();
    let sel = s.grid.selected_row();
    if sel == u32::MAX {
        return;
    }
    let idx = sel as usize;
    if idx >= s.entries.len() {
        return;
    }

    if variant == 0 {
        // Open|Add to Dock|Show Package Contents|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties
        match index {
            0 => open_entry(idx),
            1 => add_to_dock(idx),
            2 => show_package_contents(idx),
            4 => cut_selected(),
            5 => copy_selected(),
            8 => start_rename(idx),
            9 => confirm_delete(),
            11 => copy_path(idx),
            12 => show_properties(idx),
            _ => {}
        }
    } else if variant == 1 {
        // Open|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties
        match index {
            0 => open_entry(idx),
            2 => cut_selected(),
            3 => copy_selected(),
            6 => start_rename(idx),
            7 => confirm_delete(),
            9 => copy_path(idx),
            10 => show_properties(idx),
            _ => {}
        }
    } else {
        // Open|Open With...|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties
        match index {
            0 => open_entry(idx),
            1 => show_open_with(idx),
            3 => cut_selected(),
            4 => copy_selected(),
            7 => start_rename(idx),
            8 => confirm_delete(),
            10 => copy_path(idx),
            11 => show_properties(idx),
            _ => {}
        }
    }
}

fn update_context_menu() {
    let s = app();
    let sel = s.grid.selected_row();

    if sel == u32::MAX || sel as usize >= s.entries.len() {
        // No selection — show a minimal menu with just Paste
        s.ctx_menu_variant = 3; // 3 = background (no selection)
        s.ctx_menu.set_text(i18n::t("Paste"));
        return;
    }

    let idx = sel as usize;
    let is_app = s.entries[idx].is_app_bundle();
    let is_dir = s.entries[idx].entry_type == TYPE_DIR;

    let (menu_text, variant) = if is_app {
        (i18n::t("Open|Add to Dock|Show Package Contents|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties"), 0u32)
    } else if is_dir {
        (
            i18n::t("Open|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties"),
            1u32,
        )
    } else if !sharing_apps(&selected_files()).is_empty() {
        (
            i18n::t("Open|Open With...|Share With...|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties"),
            4u32,
        )
    } else {
        (
            i18n::t("Open|Open With...|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties"),
            2u32,
        )
    };

    s.ctx_menu_variant = variant;

    // Update existing context menu text (don't create a new one — it wouldn't have a parent)
    s.ctx_menu.set_text(menu_text);
}

// ============================================================================
// Properties dialog
// ============================================================================

/// Recursively count files and sum sizes in a directory.
/// Returns (file_count, total_bytes). Caps recursion at `max_depth` levels.
fn count_dir_contents_inner(path: &str, max_depth: u32) -> (u32, u64) {
    if max_depth == 0 {
        return (0, 0);
    }

    let Ok(entries) = fs::read_dir(path) else { return (0, 0) };
    let mut files = 0u32;
    let mut bytes = 0u64;
    for entry in entries.filter(|entry| entry.name != "." && entry.name != "..") {
        if entry.file_type == TYPE_DIR {
            let (cf, cb) = count_dir_contents_inner(&build_full_path(path, &entry.name), max_depth - 1);
            files += cf;
            bytes += cb;
        } else {
            files += 1;
            bytes += entry.size as u64;
        }
    }

    (files, bytes)
}

fn count_dir_contents(path: &str) -> (u32, u64) {
    count_dir_contents_inner(path, 10)
}

/// Format a u64 byte count as a human-readable size string.
fn fmt_size64(size: u64) -> String {
    anyos_std::i18n::size(size)
}

/// The time of a file for people to read.
fn fmt_date(ts: u32) -> String {
    if ts == 0 {
        return String::from("--");
    }
    i18n::date_time(&anyos_std::timezone::local(ts as i64))
}

/// Format Unix permission bits as "rwxrwxrwx" string.
fn fmt_mode(mode: u32, is_dir: bool) -> String {
    let mut s = String::new();
    s.push(if is_dir { 'd' } else { '-' });
    let bits = [
        (mode >> 8) & 7, // owner
        (mode >> 4) & 7, // group (adjusted for 12-bit mode)
        mode & 7,        // other
    ];
    // Actually mode is stored as 12-bit: bits 11-9 = owner, 8-6 = group, 5-3 = other
    // But let's use the simpler 9-bit convention: rwx for owner (bits 8-6), group (5-3), other (2-0)
    for shift in [6u32, 3, 0] {
        let b = (mode >> shift) & 7;
        s.push(if b & 4 != 0 { 'r' } else { '-' });
        s.push(if b & 2 != 0 { 'w' } else { '-' });
        s.push(if b & 1 != 0 { 'x' } else { '-' });
    }
    s
}

// ============================================================================
// "Open With" dialog
// ============================================================================

#[derive(Clone)]
struct AppInfo {
    display_name: String,
    bundle_path: String,
    /// Says itself that it opens this kind of file.
    fits: bool,
}

/// Whether a list of extensions from an app names this one.
fn names(list: &str, ext: &str) -> bool {
    list.split(',').any(|e| e == "*" || !ext.is_empty() && e.eq_ignore_ascii_case(ext))
}

/// Personal apps that say they can open files with this extension.
fn personal_apps_for(ext: &str) -> Vec<String> {
    personal_apps(|path| fs::read_to_string(&anyos_std::format!("{path}/Opens")).is_ok_and(|list| names(&list, ext)))
}

fn personal_apps(fits: impl Fn(&str) -> bool) -> Vec<String> {
    let Some(dir) = personal_applications() else { return Vec::new() };
    let Ok(items) = fs::read_dir(&dir) else { return Vec::new() };
    items.into_iter()
        .filter(|item| item.name.ends_with(".app"))
        .map(|item| anyos_std::format!("{dir}/{}", item.name))
        .filter(|path| fits(path))
        .collect()
}

/// Paths of the selected files. Empty if something else is selected as well.
fn selected_files() -> Vec<String> {
    let s = app();
    let mut paths = Vec::new();
    for idx in get_selected_indices() {
        let Some(entry) = s.entries.get(idx) else { continue };
        if entry.entry_type == TYPE_DIR || entry.is_app_bundle() {
            return Vec::new();
        }
        paths.push(build_full_path(&s.cwd, entry.name_str()));
    }
    paths
}

/// Apps that take all of these files when they are shared with them. They
/// list the extensions for one file in the first line, for several in the second.
fn sharing_apps(files: &[String]) -> Vec<AppInfo> {
    if files.is_empty() {
        return Vec::new();
    }
    let mut apps: Vec<AppInfo> = personal_apps(|path| {
        fs::read_to_string(&anyos_std::format!("{path}/Shares")).is_ok_and(|text| {
            text.lines().nth((files.len() > 1) as usize).is_some_and(|list| {
                files.iter().all(|file| names(list, get_extension(file.rsplit('/').next().unwrap_or("")).unwrap_or("")))
            })
        })
    })
    .into_iter()
    .map(|bundle_path| AppInfo { display_name: icons::app_bundle_name(&bundle_path), bundle_path, fits: true })
    .collect();
    apps.sort_by(|a, b| a.display_name.as_str().cmp(b.display_name.as_str()));
    apps
}

fn show_share_with() {
    let files = selected_files();
    let apps = sharing_apps(&files);
    if apps.is_empty() {
        return;
    }
    let title = match files.as_slice() {
        [file] => i18n::tf("Share \"{}\" With...", &[&(file.rsplit('/').next().unwrap_or(""))]),
        _ => i18n::tf("Share {} Files With...", &[&(files.len())]),
    };
    // Nothing that a file can be called contains the separator.
    let list = anyos_std::format!("--share {}", files.join("\u{1f}"));
    choose_app(&title, i18n::t("Share"), apps, String::new(), list);
}

/// Arguments that open a file with an app. None if the path does not fit.
fn open_arguments(app_path: &str, file: &str) -> Option<String> {
    let args = anyos_std::format!("\"{}\" {}", app_path, file);
    if args.len() < process::ARGS_MAX {
        return Some(args);
    }
    ui::MessageBox::show(ui::MessageBoxType::Alert,
        i18n::t("The file path is too long. Move the file to a shorter path."), None);
    None
}

fn enumerate_applications(ext: &str) -> Vec<AppInfo> {
    let mut apps = Vec::new();
    let system = icons::collect_app_bundles().into_iter().map(|path| (path, false));
    for (bundle_path, fits) in system.chain(personal_apps_for(ext).into_iter().map(|path| (path, true))) {
        let display_name = icons::app_bundle_name(&bundle_path);
        apps.push(AppInfo {
            display_name,
            bundle_path,
            fits,
        });
    }

    apps.sort_by(|a, b| b.fits.cmp(&a.fits).then_with(|| a.display_name.as_str().cmp(b.display_name.as_str())));
    apps
}

fn show_open_with(idx: usize) {
    let s = app();
    if idx >= s.entries.len() {
        return;
    }

    let name = String::from(s.entries[idx].name_str());
    let full_path = build_full_path(&s.cwd, &name);
    let ext = match get_extension(&name) {
        Some(e) => String::from(e),
        None => String::new(),
    };


    // Find current default for this extension
    let current_default = s
        .mimetypes
        .app_for_ext(&ext)
        .map(String::from)
        .unwrap_or_default();

    // The usual app comes first, then those that fit.
    let mut apps = enumerate_applications(&ext);
    if apps.is_empty() {
        return;
    }
    if let Some(at) = apps.iter().position(|a| a.bundle_path == current_default) {
        apps[..=at].rotate_right(1);
        apps[0].fits = true;
    }

    let title = i18n::tf("Open \"{}\" With...", &[&(name)]);
    choose_app(&title, i18n::t("Open"), apps, ext, full_path);
}

/// Let the user choose one of `apps` and start it with `file`. With an
/// extension `ext` it can become the usual app for it.
fn choose_app(title: &str, action: &str, apps: Vec<AppInfo>, ext: String, full_path: String) {
    let tc = ui::theme::colors();
    let win = ui::Window::new_with_flags(
        title,
        -1,
        -1,
        380,
        420,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    win.set_color(tc.window_bg);

    // Header label
    let header = ui::Label::new(i18n::t("Choose an application:"));
    header.set_dock(ui::DOCK_TOP);
    header.set_size(380, 30);
    header.set_font_size(13);
    header.set_text_color(tc.text);
    header.set_margin(12, 8, 12, 4);
    win.add(&header);

    // ── Bottom panel (DOCK_BOTTOM before DOCK_FILL) ──
    let bottom = ui::View::new();
    bottom.set_dock(ui::DOCK_BOTTOM);
    bottom.set_size(0, 70);
    bottom.set_color(tc.window_bg);

    let div = ui::Divider::new();
    div.set_dock(ui::DOCK_TOP);
    div.set_size(0, 1);
    bottom.add(&div);

    let chk_default = ui::Checkbox::new(i18n::t("Always use for this file type"));
    chk_default.set_position(12, 8);
    chk_default.set_size(250, 20);
    chk_default.set_visible(!ext.is_empty());
    bottom.add(&chk_default);

    let ok_btn = ui::Button::new(action);
    ok_btn.set_size(80, 28);
    ok_btn.set_position(200, 34);
    ok_btn.set_color(tc.accent);
    bottom.add(&ok_btn);

    let cancel_btn = ui::Button::new(i18n::t("Cancel"));
    cancel_btn.set_size(80, 28);
    cancel_btn.set_position(288, 34);
    bottom.add(&cancel_btn);

    win.add(&bottom);

    // ── DataGrid listing apps (DOCK_FILL, added last) ──
    // Its size after docking: selecting a row scrolls to it right away.
    let grid = ui::DataGrid::new(380, 420 - 42 - 70);
    grid.set_dock(ui::DOCK_FILL);
    grid.set_columns(&[ui::ColumnDef::new(i18n::t("Application")).width(340)]);
    grid.set_row_height(28);
    grid.set_header_height(28);

    // Populate rows
    grid.set_row_count(apps.len() as u32);
    for (i, app_info) in apps.iter().enumerate() {
        grid.set_cell(i as u32, 0, &app_info.display_name);
    }

    // Set app icons
    for (i, app_info) in apps.iter().enumerate() {
        let icon_path = icons::app_icon_path(&app_info.bundle_path);
        let s2 = app();
        if let Some((pixels, w, h)) = s2.icon_cache.get_or_load(&icon_path, ICON_SIZE_SMALL) {
            grid.set_cell_icon(i as u32, 0, pixels, w, h);
        }
    }

    // The usual app, or else the first one that fits
    if apps[0].fits {
        grid.set_selected_row(0);
    }

    win.add(&grid);

    // ── Event handlers ──

    // Cancel
    cancel_btn.on_click(move |_| {
        win.destroy();
    });

    // OK: open with selected app, optionally set as default
    let apps_ok = apps.clone();
    let full_path_ok = full_path.clone();
    let ext_ok = ext.clone();
    ok_btn.on_click(move |_| {
        let sel = grid.selected_row();
        if sel != u32::MAX && (sel as usize) < apps_ok.len() {
            let app_path = apps_ok[sel as usize].bundle_path.as_str();

            // Set as default if checkbox is checked
            if chk_default.get_state() != 0 && !ext_ok.is_empty() {
                app().mimetypes.set_user_default(&ext_ok, app_path);
            }

            // Launch the app
            if let Some(args) = open_arguments(app_path, &full_path_ok) {
                process::launch_app(app_path, &args);
            }
        }
        win.destroy();
    });

    // Double-click on grid row: open immediately
    let apps_dbl = apps.clone();
    let full_path_dbl = full_path.clone();
    grid.on_submit(move |e| {
        if e.index != u32::MAX && (e.index as usize) < apps_dbl.len() {
            let app_path = apps_dbl[e.index as usize].bundle_path.as_str();
            if let Some(args) = open_arguments(app_path, &full_path_dbl) {
                process::launch_app(app_path, &args);
            }
        }
        win.destroy();
    });

    // Escape closes
    win.on_key_down(move |ke| {
        if ke.keycode == ui::KEY_ESCAPE {
            win.destroy();
        }
    });
}

fn show_properties(idx: usize) {
    let s = app();
    if idx >= s.entries.len() {
        return;
    }

    let entry = &s.entries[idx];
    let name = String::from(entry.name_str());
    let is_dir = entry.entry_type == TYPE_DIR;
    let is_app = entry.is_app_bundle();
    let full_path = build_full_path(&s.cwd, &name);
    let location = String::from(s.cwd.as_str());

    // Get icon
    let icon_path = resolve_icon_path(s, idx);

    // Stat the file for metadata
    let mut stat_buf = [0u32; 7];
    let has_stat = fs::stat(&full_path, &mut stat_buf) == 0;
    let file_size = if has_stat { stat_buf[1] } else { entry.size };
    let mtime = if has_stat { stat_buf[6] } else { 0 };
    let mode = if has_stat { stat_buf[5] } else { 0 };

    // Type description
    let type_str = if is_app {
        String::from(i18n::t("Application"))
    } else if is_dir {
        String::from(i18n::t("Folder"))
    } else {
        match get_extension(&name) {
            Some(ext) => {
                i18n::tf("{} File", &[&ext])
            }
            None => String::from(i18n::t("File")),
        }
    };

    // For directories, count contents
    let (dir_files, dir_bytes) = if is_dir {
        count_dir_contents(&full_path)
    } else {
        (0, 0)
    };

    // Display name (strip .app suffix for bundles)
    let display_name = String::from(entry.shown_name(&s.cwd));

    // ── Build the properties window ──
    let tc = ui::theme::colors();
    let win_title = i18n::tf("{} — Properties", &[&(display_name)]);
    let win = ui::Window::new_with_flags(
        &win_title,
        -1,
        -1,
        340,
        360,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    win.set_color(tc.window_bg);

    // ── Header: icon + name ──
    let header = ui::View::new();
    header.set_dock(ui::DOCK_TOP);
    header.set_size(0, 70);
    header.set_color(tc.window_bg);

    let icon_iv = ui::ImageView::new(48, 48);
    icon_iv.set_position(16, 11);
    if let Some((pixels, w, h)) = s.icon_cache.get_or_load(&icon_path, 48) {
        icon_iv.set_pixels(pixels, w, h);
    }
    header.add(&icon_iv);

    let name_lbl = ui::Label::new(&display_name);
    name_lbl.set_position(76, 14);
    name_lbl.set_size(240, 20);
    name_lbl.set_font_size(15);
    name_lbl.set_text_color(tc.text);
    header.add(&name_lbl);

    // Subtitle (full filename)
    if is_app || display_name.as_str() != name.as_str() {
        let sub_lbl = ui::Label::new(&name);
        sub_lbl.set_position(76, 38);
        sub_lbl.set_size(240, 16);
        sub_lbl.set_font_size(11);
        sub_lbl.set_text_color(tc.text_secondary);
        header.add(&sub_lbl);
    }

    win.add(&header);

    // ── Divider ──
    let div1 = ui::Divider::new();
    div1.set_dock(ui::DOCK_TOP);
    div1.set_size(0, 1);
    win.add(&div1);

    // ── Properties grid ──
    let props = ui::View::new();
    props.set_dock(ui::DOCK_FILL);
    props.set_color(tc.window_bg);

    let label_x: i32 = 16;
    let value_x: i32 = 110;
    let mut y: i32 = 12;
    let row_h: i32 = 24;
    let label_color: u32 = tc.text_secondary;
    let value_color: u32 = tc.text;

    // Helper: add a row with label + value
    macro_rules! prop_row {
        ($label:expr, $value:expr) => {{
            let lbl = ui::Label::new(i18n::t($label));
            lbl.set_position(label_x, y);
            lbl.set_size(90, 18);
            lbl.set_font_size(12);
            lbl.set_text_color(label_color);
            props.add(&lbl);

            let val = ui::Label::new($value);
            val.set_position(value_x, y);
            val.set_size(210, 18);
            val.set_font_size(12);
            val.set_text_color(value_color);
            props.add(&val);

            y += row_h;
        }};
    }

    prop_row!("Type:", &type_str);
    prop_row!("Location:", &location);

    if is_dir {
        let size_str = fmt_size64(dir_bytes);
        prop_row!("Size:", &size_str);

        let contains_str = if dir_files == 1 {
            String::from(i18n::t("1 file"))
        } else {
            i18n::tf("{} files", &[&(dir_files)])
        };
        prop_row!("Contains:", &contains_str);
    } else {
        let size_str = if file_size >= 1024 {
            i18n::tf("{} ({} bytes)", &[&(fmt_size(file_size)), &(file_size)])
        } else {
            i18n::tf("{} bytes", &[&(file_size)])
        };
        prop_row!("Size:", &size_str);
    }

    let date_str = fmt_date(mtime);
    prop_row!("Modified:", &date_str);

    if mode != 0 {
        let mode_str = fmt_mode(mode, is_dir);
        prop_row!("Mode:", &mode_str);
    }

    prop_row!("Path:", &full_path);

    // ── Bottom bar with OK button ──
    let bottom = ui::View::new();
    bottom.set_dock(ui::DOCK_BOTTOM);
    bottom.set_size(0, 50);
    bottom.set_color(tc.window_bg);

    let div2 = ui::Divider::new();
    div2.set_dock(ui::DOCK_TOP);
    div2.set_size(0, 1);
    bottom.add(&div2);

    let ok_btn = ui::Button::new("OK");
    ok_btn.set_size(80, 28);
    ok_btn.set_position(130, 12);
    ok_btn.on_click(move |_| {
        win.destroy();
    });
    bottom.add(&ok_btn);

    // DOCK_BOTTOM must be added before DOCK_FILL so layout reserves bottom space first
    win.add(&bottom);
    win.add(&props);

    // Escape key destroys the dialog; close button is handled by the event loop automatically
    win.on_key_down(move |ke| {
        if ke.keycode == ui::KEY_ESCAPE {
            win.destroy();
        }
    });
}

// ============================================================================
// View mode switching
// ============================================================================

// ============================================================================
// Type-ahead selection
// ============================================================================

const TYPEAHEAD_TIMEOUT_MS: u32 = 1000;
static mut TYPEAHEAD_BUF: String = String::new();
static mut TYPEAHEAD_LAST: u32 = 0;

fn typeahead_active() -> bool {
    unsafe {
        !TYPEAHEAD_BUF.is_empty()
            && anyos_std::sys::uptime_ms().wrapping_sub(TYPEAHEAD_LAST) < TYPEAHEAD_TIMEOUT_MS
    }
}

/// Append `ch` to the type-ahead buffer (reset after a pause) and select the
/// first entry whose name starts with the buffer (case-insensitive).
fn typeahead_key(ch: char) {
    let now = anyos_std::sys::uptime_ms();
    let buf = unsafe { &mut *core::ptr::addr_of_mut!(TYPEAHEAD_BUF) };
    if now.wrapping_sub(unsafe { TYPEAHEAD_LAST }) >= TYPEAHEAD_TIMEOUT_MS {
        buf.clear();
    }
    unsafe { TYPEAHEAD_LAST = now };
    for lc in ch.to_lowercase() {
        buf.push(lc);
    }

    let s = app();
    let found = s.entries.iter().position(|e| {
        let mut name = e.shown_name(&s.cwd).chars().flat_map(|c| c.to_lowercase());
        buf.chars().all(|b| name.next() == Some(b))
    });
    if let Some(idx) = found {
        if s.view_mode == VIEW_ICONS {
            select_icon_item_with_mods(idx, 0);
        } else {
            // set_selected_row scrolls the row into view by itself.
            s.grid.set_selected_row(idx as u32);
        }
        update_selection_status(idx);
    }
}

fn set_view_mode(mode: u32) {
    if mode as usize >= VIEW_GLYPHS.len() { return; }
    let previous = get_selected_indices();
    let s = app();
    let changed = s.view_mode != mode;
    s.view_mode = mode;
    let tc = ui::theme::colors();
    for (i, button) in s.view_buttons.iter().enumerate() {
        let tint = if i == mode as usize { tc.accent } else { tc.text };
        button.set_system_icon(VIEW_GLYPHS[i], ui::IconType::Outline, tint, 19);
    }
    s.grid.set_row_height(if mode == VIEW_COMPACT { 23 } else { 32 });
    s.grid.set_visible(mode != VIEW_ICONS);
    s.icon_scroll.set_visible(mode == VIEW_ICONS);
    if changed {
        refresh_view();
        if mode == VIEW_ICONS {
            for i in previous { icon_set_selected(i, true); app().icon_anchor = i; }
        } else {
            app().grid.set_selected_row(previous.first().map_or(u32::MAX, |&i| i as u32));
        }
        let _ = finder_schema().write_i64("config/view_mode", mode as i64);
    }
}

fn refresh_view() {
    let s = app();
    s.icon_empty.set_visible(s.view_mode == VIEW_ICONS && s.entries.is_empty());
    if s.view_mode != VIEW_ICONS {
        populate_grid();
    } else {
        populate_icon_view();
    }
}

// ============================================================================
// Refresh UI
// ============================================================================

fn refresh_sidebar_selection_visuals() {
    let s = app();
    let tc = ui::theme::colors();
    let highlight = |id, selected| {
        let ctrl = ui::Control::from_id(id);
        ctrl.set_color(if selected { tc.control_bg } else { 0 });
        ctrl.set_text_color(tc.text);
    };
    for (i, &id) in s.sidebar_item_ids.iter().enumerate() {
        highlight(id, i == s.sidebar_sel);
        if s.quick_access_drop_idx == Some(i) {
            let ctrl = ui::Control::from_id(id);
            ctrl.set_color(tc.selection);
            ctrl.set_text_color(0xFFFFFFFF);
        }
    }
    if s.root_id != 0 { highlight(s.root_id, s.cwd == "/" && s.sidebar_sel == s.locations.len()); }
    for (i, &id) in s.volume_item_ids.iter().enumerate() {
        let path = &s.volumes[i].mount_path;
        highlight(id, s.cwd == *path || s.cwd.strip_prefix(path).is_some_and(|p| p.starts_with('/')));
    }
}

fn set_quick_access_drop_preview(target_idx: Option<usize>, append: bool) {
    let s = app();
    s.quick_access_drop_idx = target_idx;
    s.quick_access_append = append;
    refresh_sidebar_selection_visuals();

    if append {
        s.sb_sel_label
            .set_text(i18n::t("Drop to add at end of Favorites"));
    } else if let Some(idx) = target_idx {
        if idx < s.locations.len() {
            let text = i18n::tf("Drop before \"{}\"", &[&i18n::t(&s.locations[idx].name)]);
            s.sb_sel_label.set_text(&text);
        } else {
            s.sb_sel_label.set_text(i18n::t("Drop into Favorites"));
        }
    } else {
        s.sb_sel_label.set_text("");
    }
}

fn clear_quick_access_drop_preview() {
    let s = app();
    s.quick_access_drop_idx = None;
    s.quick_access_append = false;
    refresh_sidebar_selection_visuals();
    s.sb_sel_label.set_text("");
}

fn edit_path() {
    let s = app();
    s.editing_path = true;
    s.crumbs.set_visible(false);
    s.path_field.set_text(&s.cwd);
    s.path_field.set_visible(true);
    s.path_field.focus();
    s.path_field.select_all();
}

fn end_edit() {
    let s = app();
    s.editing_path = false;
    s.path_field.set_visible(false);
    s.crumbs.set_visible(true);
}

extern "C" fn crumb_click(_: u32, _: u32, end: u64) {
    if end == 0 || end as usize == app().cwd.len() {
        edit_path();
    } else if let Some(path) = app().cwd.get(..end as usize) {
        navigate(&String::from(path));
    }
}

fn draw_path() {
    let s = app();
    let tc = ui::theme::colors();
    s.crumbs.clear();
    let width = s.path_box.get_size().0.max(120);
    let bg = ui::Label::new("");
    bg.set_size(width, 30);
    bg.set_color(tc.control_bg);
    bg.set_tooltip(&s.cwd);
    bg.on_click_raw(crumb_click, 0);
    s.crumbs.add(&bg);
    let glyph = if s.cwd == "/" { "server" } else { "folder" };
    if let Some(icon) = Icon::system(glyph, ui::IconType::Outline, tc.accent, 17) {
        let image = ui::ImageView::new(17, 17);
        image.set_position(11, 6);
        image.set_pixels(&icon.pixels, icon.width, icon.height);
        image.on_click_raw(crumb_click, 0);
        s.crumbs.add(&image);
    }

    // Always keep the current folder. Fit ancestors from right to left,
    // preserving UTF-8 boundaries and the original paths for navigation.
    let mut parts = Vec::new();
    let mut path = s.cwd.trim_end_matches('/');
    let mut left = width.saturating_sub(54);
    loop {
        let root = path.is_empty();
        let share = s.share_names.iter().find(|(mount, _, _)| mount == path);
        let name = if let Some((_, _, name)) = share { name.as_str() }
            else if root { "anyOS HD" }
            // The same name as in the sidebar
            else if let Some(place) = s.locations.iter().find(|l| l.path == path) { i18n::t(&place.name) }
            else {
                let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
                i18n::shown_name(dir, name, true)
            };
        let mut label = String::from(name);
        let mut w = ui::measure_text(&label, 0, 13).0 + 5;
        if w > left {
            if !parts.is_empty() {
                if left >= 18 { parts.push((String::from("…"), 18, 0)); }
                break;
            }
            while !label.is_empty() && ui::measure_text(&label, 0, 13).0 + 18 > left { label.pop(); }
            label.push('…');
            w = left;
        }
        parts.push((label, w, path.len().max(1)));
        if let Some((_, host, _)) = share {
            let width = ui::measure_text(host, 0, 13).0 + 5;
            if width + w + 18 <= left { parts.push((host.clone(), width, 0)); }
            break;
        }
        if root { break; }
        left = left.saturating_sub(w + 18);
        path = path.rsplit_once('/').map_or("", |v| v.0);
    }
    let mut x = 35;
    for (i, (text, w, end)) in parts.iter().enumerate().rev() {
        let label = ui::Label::new(text);
        label.set_size(*w, 30);
        label.set_position(x, 0);
        label.set_padding(0, 7, 0, 0);
        label.set_font_size(13);
        label.set_text_color(if i == 0 { tc.text } else { tc.text_secondary });
        label.set_tooltip(if *end == 0 { &s.cwd } else { &s.cwd[..*end] });
        label.on_click_raw(crumb_click, *end as u64);
        s.crumbs.add(&label);
        x += *w as i32;
        if i != 0 {
            if let Some(icon) = Icon::system("chevron-right", ui::IconType::Outline, tc.text_disabled, 13) {
                let arrow = ui::ImageView::new(13, 13);
                arrow.set_position(x, 9);
                arrow.set_pixels(&icon.pixels, icon.width, icon.height);
                arrow.on_click_raw(crumb_click, 0);
                s.crumbs.add(&arrow);
            }
            x += 18;
        }
    }
}

fn refresh_ui() {
    end_edit();
    draw_path();
    let s = app();

    s.path_field.set_text(&s.cwd);

    let unit = if s.entries.len() == 1 {
        i18n::t("item")
    } else {
        i18n::t("items")
    };
    let count_str = anyos_std::format!("{} {}", s.entries.len(), unit);
    s.sb_items_label.set_text(&count_str);
    s.sb_sel_label.set_text("");

    s.btn_back.set_enabled(s.history_pos > 0);
    s.btn_fwd.set_enabled(s.history_pos + 1 < s.history.len());

    refresh_sidebar_selection_visuals();

    refresh_view();
}

// ============================================================================
// List view (DataGrid)
// ============================================================================

fn populate_grid() {
    let s = app();
    let n = s.entries.len();

    if n == 0 {
        s.grid.set_row_count(0);
        s.grid.set_data(&[]);
        return;
    }

    let mut display_names: Vec<String> = Vec::new();
    let mut size_strings: Vec<String> = Vec::new();
    let mut kinds = Vec::new();

    for entry in &s.entries {
        let name = entry.name_str();
        display_names.push(String::from(entry.shown_name(&s.cwd)));
        kinds.push(if entry.is_app_bundle() {
            String::from(i18n::t("Application"))
        } else if entry.entry_type == TYPE_DIR {
            String::from(i18n::t("Folder"))
        } else {
            get_extension(name).filter(|ext| !ext.is_empty()).map(str::to_ascii_uppercase)
                .unwrap_or_else(|| String::from(i18n::t("File")))
        });

        if entry.entry_type == TYPE_FILE {
            size_strings.push(fmt_size(entry.size));
        } else {
            size_strings.push(String::new());
        }
    }

    let mut rows: Vec<Vec<&str>> = Vec::new();
    for i in 0..n {
        let mut row = Vec::new();
        row.push(display_names[i].as_str());
        row.push(kinds[i].as_str());
        row.push(size_strings[i].as_str());
        rows.push(row);
    }
    s.grid.set_data(&rows);

    // Set icons (ICON_SIZE_SMALL at the current scale)
    for i in 0..n {
        let icon_path = resolve_icon_path(s, i);
        if let Some((pixels, w, h)) = s.icon_cache.get_or_load(&icon_path, ICON_SIZE_SMALL) {
            s.grid.set_cell_icon(i as u32, 0, pixels, w, h);
        }
    }

    s.grid.set_scroll_offset(0);
}

// ============================================================================
// Icon/Grid view (FlowPanel)
// ============================================================================

fn populate_icon_view() {
    let s = app();

    // Remove previous icon items
    for &id in &s.icon_item_ids {
        ui::Control::from_id(id).remove();
    }
    s.icon_item_ids.clear();
    s.icon_selected.clear();

    let n = s.entries.len();

    for i in 0..n {
        // Resolve icon path first (returns owned String)
        let icon_path = resolve_icon_path(s, i);

        let entry = &s.entries[i];
        let display_name = entry.shown_name(&s.cwd);

        let mut label_text = String::new();
        for ch in display_name.chars() {
            label_text.push(ch);
            if ui::measure_text(&label_text, 0, 12).0 > GRID_CELL_W - 18 {
                label_text.pop();
                label_text.push('…');
                break;
            }
        }

        // Create a cell: View containing ImageView + Label
        let cell = ui::View::new();
        cell.set_size(GRID_CELL_W, GRID_CELL_H);
        cell.set_tooltip(display_name);
        cell.set_color(0x00000000); // transparent
        cell.set_style(ui::STYLE_RADIUS, 8);

        // Icon (centered at top of cell)
        let iv = ui::ImageView::new(ICON_SIZE_LARGE, ICON_SIZE_LARGE);
        iv.set_dock(ui::DOCK_TOP);
        iv.set_margin(
            ((GRID_CELL_W - ICON_SIZE_LARGE) / 2) as i32,
            4,
            ((GRID_CELL_W - ICON_SIZE_LARGE) / 2) as i32,
            0,
        );
        if let Some((pixels, w, h)) = s.icon_cache.get_or_load(&icon_path, ICON_SIZE_LARGE) {
            iv.set_pixels(pixels, w, h);
        }
        cell.add(&iv);

        // Label below icon
        let tc = ui::theme::colors();
        let lbl = ui::Label::new(&label_text);
        lbl.set_dock(ui::DOCK_TOP);
        lbl.set_size(GRID_CELL_W, 18);
        lbl.set_font_size(12);
        lbl.set_text_color(tc.text);
        lbl.set_text_align(ui::TEXT_ALIGN_CENTER);
        cell.add(&lbl);

        // Click → select, double-click → open, right-click → select + context menu
        cell.on_click_raw(icon_item_click_handler, i as u64);
        cell.on_double_click_raw(icon_item_dblclick_handler, i as u64);
        cell.on_event_raw(ui::EVENT_CONTEXT_MENU, icon_item_context_handler, i as u64);
        cell.set_context_menu(&s.ctx_menu);
        // The arrow keys move the selection, see the keys of the window.
        cell.set_tab_index(u32::MAX);
        cell.set_draggable(true);
        cell.on_drag_start_raw(icon_item_drag_start_handler, i as u64);

        s.icon_flow.add(&cell);
        s.icon_item_ids.push(cell.id());
        s.icon_selected.push(false);
    }
    s.icon_scroll.set_scroll_offsets(0, 0);
    fit_icon_rows();
}

// ScrollView measures its immediate child. A fill-docked flow otherwise
// reports exactly one viewport even when it wraps into many more rows.
fn fit_icon_rows() {
    let cols = icon_cols_per_row();
    let s = app();
    let (width, height) = s.icon_flow.get_size();
    let needed = 16 + s.icon_item_ids.len().div_ceil(cols) as u32 * GRID_CELL_H;
    if height != needed {
        s.icon_flow.set_size(width, needed);
    }
}

fn update_selection_status_multi() {
    let s = app();
    let sel_count = s.icon_selected.iter().filter(|&&b| b).count();
    if sel_count == 0 {
        s.sb_sel_label.set_text("");
    } else if sel_count == 1 {
        // Find the single selected entry
        if let Some(idx) = s.icon_selected.iter().position(|&b| b) {
            if idx < s.entries.len() {
                let name = s.entries[idx].name_str();
                let text = if s.entries[idx].entry_type == TYPE_DIR {
                    anyos_std::format!("\"{}\" {}", name, i18n::t("selected"))
                } else {
                    anyos_std::format!("\"{}\" — {}", name, fmt_size(s.entries[idx].size))
                };
                s.sb_sel_label.set_text(&text);
            }
        }
    } else {
        let text = anyos_std::format!("{} {}", sel_count, i18n::t("items selected"));
        s.sb_sel_label.set_text(&text);
    }
}

fn update_selection_status(idx: usize) {
    let s = app();
    if idx < s.entries.len() {
        let name = s.entries[idx].name_str();
        let text = if s.entries[idx].entry_type == TYPE_DIR {
            anyos_std::format!("\"{}\" {}", name, i18n::t("selected"))
        } else {
            anyos_std::format!("\"{}\" — {}", name, fmt_size(s.entries[idx].size))
        };
        s.sb_sel_label.set_text(&text);
    } else {
        s.sb_sel_label.set_text("");
    }
}

fn icon_clear_selection() {
    let s = app();
    for i in 0..s.icon_selected.len() {
        if s.icon_selected[i] {
            s.icon_selected[i] = false;
            if i < s.icon_item_ids.len() {
                ui::Control::from_id(s.icon_item_ids[i]).set_color(0x00000000);
            }
        }
    }
}

fn icon_set_selected(idx: usize, selected: bool) {
    let s = app();
    if idx >= s.icon_selected.len() {
        return;
    }
    s.icon_selected[idx] = selected;
    if idx < s.icon_item_ids.len() {
        let color = if selected {
            ui::theme::colors().selection
        } else {
            0x00000000
        };
        ui::Control::from_id(s.icon_item_ids[idx]).set_color(color);
    }
}

fn select_icon_item(idx: usize) {
    select_icon_item_with_mods(idx, ui::get_modifiers());
}

fn select_icon_item_with_mods(idx: usize, mods: u32) {
    let s = app();
    if idx >= s.entries.len() {
        return;
    }

    let ctrl = mods & ui::MOD_CTRL != 0;
    let shift = mods & ui::MOD_SHIFT != 0;

    if ctrl {
        // Ctrl+Click: toggle this item
        let was = s.icon_selected.get(idx).copied().unwrap_or(false);
        icon_set_selected(idx, !was);
        if !was {
            app().icon_anchor = idx;
        }
    } else if shift {
        // Shift+Click: range select from anchor
        let anchor = s.icon_anchor;
        let lo = anchor.min(idx);
        let hi = anchor.max(idx);
        icon_clear_selection();
        for r in lo..=hi {
            icon_set_selected(r, true);
        }
    } else {
        // Plain click: select only this item
        icon_clear_selection();
        icon_set_selected(idx, true);
        app().icon_anchor = idx;
    }

    // Sync DataGrid selection for context menu (use first selected)
    let s = app();
    s.grid.set_selected_row(idx as u32);
    update_selection_status_multi();
}

/// Get the currently focused icon index (anchor or first selected).
fn icon_focused_index() -> Option<usize> {
    let s = app();
    if s.icon_anchor < s.icon_selected.len() && s.icon_selected[s.icon_anchor] {
        return Some(s.icon_anchor);
    }
    s.icon_selected.iter().position(|&b| b)
}

/// Compute how many columns fit per row in the icon flow panel.
fn icon_cols_per_row() -> usize {
    let s = app();
    let (w, _) = s.icon_flow.get_size();
    if w == 0 {
        return 1;
    }
    (w.saturating_sub(16) as usize / GRID_CELL_W as usize).max(1)
}

fn set_drag_payload_for_entry(idx: usize) {
    let mut selected = get_selected_indices();
    if !selected.contains(&idx) {
        selected.clear();
        selected.push(idx);
    }
    let s = app();
    let paths: Vec<String> = selected.into_iter().filter_map(|index| {
        let entry = s.entries.get(index)?;
        Some(build_full_path(&s.cwd, entry.name_str()))
    }).collect();
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    if !refs.is_empty() {
        ui::drag_set_files(&refs, ui::DND_EFFECT_COPY);
        if let Some(icon) = Icon::load(&resolve_icon_path(s, idx), 40) {
            ui::drag_set_image(&icon.pixels, icon.width, icon.height, 8, 8);
        }
    }
}

fn receive_files() {
    let dir = app().cwd.clone();
    let sources: Vec<String> = ui::drag_get_files().into_iter()
        .filter(|src| !transfers::in_directory(src, &dir)).collect();
    if !sources.is_empty() && app().copy_op.is_none() {
        start_copy_operation(sources, dir, false);
    }
}

extern "C" fn icon_item_click_handler(_control_id: u32, _event_type: u32, userdata: u64) {
    select_icon_item(userdata as usize);
}

extern "C" fn icon_item_drag_start_handler(_control_id: u32, _event_type: u32, userdata: u64) {
    let idx = userdata as usize;
    if !get_selected_indices().contains(&idx) { select_icon_item(idx); }
    set_drag_payload_for_entry(idx);
}

extern "C" fn icon_item_dblclick_handler(_control_id: u32, _event_type: u32, userdata: u64) {
    let idx = userdata as usize;
    open_entry(idx);
}

extern "C" fn icon_item_context_handler(_control_id: u32, _event_type: u32, userdata: u64) {
    let idx = userdata as usize;
    let s = app();
    // Select this item on right-click (if not already selected, preserve multi-selection)
    if idx < s.icon_selected.len() && !s.icon_selected[idx] {
        icon_clear_selection();
        icon_set_selected(idx, true);
        app().icon_anchor = idx;
    }
    app().grid.set_selected_row(idx as u32);
    update_context_menu();
    update_selection_status_multi();
}

extern "C" fn grid_drag_start_handler(_control_id: u32, _event_type: u32, _userdata: u64) {
    let row = app().grid.selected_row();
    if row == u32::MAX {
        ui::drag_set_text("");
        return;
    }
    set_drag_payload_for_entry(row as usize);
}

// ============================================================================
// Main
// ============================================================================

fn main() {
    if !ui::init() {
        return;
    }
    i18n::init();

    let tc = ui::theme::colors();

    // Load sidebar locations from config
    let locations = load_locations();
    SHOW_HIDDEN.store(finder_schema().read_bool("config/show_hidden").unwrap_or(false), Ordering::Relaxed);

    // ── Window ───────────────────────────────────────────────────────────
    let win = ui::Window::new(i18n::t("Finder"), -1, -1, 884, 552);

    // ── Toolbar ──────────────────────────────────────────────────────────
    let toolbar = ui::Toolbar::new();
    toolbar.set_dock(ui::DOCK_TOP);
    toolbar.set_size(884, 46);
    toolbar.set_color(tc.toolbar_bg);
    toolbar.set_padding(9, 8, 9, 8);
    win.add(&toolbar);

    let tool = |glyph: &str, tip: &str| {
        let button = toolbar.add_icon_button("");
        button.set_size(32, 30);
        button.set_system_icon(glyph, ui::IconType::Outline, tc.text, 19);
        button.set_tooltip(i18n::t(tip));
        button
    };
    let btn_back = tool("chevron-left", "Back (Alt+Left)");
    let btn_fwd = tool("chevron-right", "Forward (Alt+Right)");
    let btn_up = tool("arrow-up", "Parent folder (Backspace)");
    let btn_refresh = tool("refresh", "Refresh (F5)");
    toolbar.add_separator();
    let path_field = ui::TextField::new();
    path_field.set_size(316, 29);
    path_field.set_placeholder(i18n::t("Enter path..."));
    path_field.set_text("/");
    let path_box = ui::View::new();
    path_box.set_size(352, 30);
    path_box.set_color(tc.toolbar_bg);
    let crumbs = ui::View::new();
    crumbs.set_dock(ui::DOCK_FILL);
    crumbs.set_color(tc.toolbar_bg);
    path_box.add(&crumbs);
    path_field.set_dock(ui::DOCK_FILL);
    path_field.set_visible(false);
    path_box.add(&path_field);
    toolbar.add(&path_box);

    let favorite = tool("star", "Add folder to Favorites");
    favorite.on_click(|_| pin_selection());
    toolbar.add_separator();
    let btn_grid = tool(VIEW_GLYPHS[1], "Icon view");
    let btn_list = tool(VIEW_GLYPHS[0], "List view");
    let btn_compact = tool(VIEW_GLYPHS[2], "Compact view");
    btn_compact.on_click(|_| set_view_mode(VIEW_COMPACT));
    toolbar.add_separator();
    tool("scissors", "Cut").on_click(|_| cut_selected());
    tool("copy", "Copy").on_click(|_| copy_selected());
    tool("clipboard", "Paste").on_click(|_| paste_entry());
    toolbar.add_separator();
    tool("folder-symlink", "Move to folder…").on_click(|_| transfer_to(true));
    tool("files", "Copy to folder…").on_click(|_| transfer_to(false));

    // ── Status bar (bottom) ────────────────────────────────────────────
    let status_bar = ui::View::new();
    status_bar.set_size(0, 28);
    status_bar.set_dock(ui::DOCK_BOTTOM);
    status_bar.set_color(tc.card_bg);
    win.add(&status_bar);

    let sb_items_label = ui::Label::new(i18n::t("0 items"));
    sb_items_label.set_position(16, 6);
    sb_items_label.set_font_size(12);
    sb_items_label.set_text_color(tc.text_secondary);
    status_bar.add(&sb_items_label);

    let sb_sel_label = ui::Label::new("");
    sb_sel_label.set_position(214, 6);
    sb_sel_label.set_font_size(12);
    sb_sel_label.set_text_color(tc.text_secondary);
    status_bar.add(&sb_sel_label);

    // ── Rename panel (DOCK_BOTTOM, hidden by default) ────────────────────
    let rename_panel = ui::View::new();
    rename_panel.set_dock(ui::DOCK_BOTTOM);
    rename_panel.set_size(800, 34);
    rename_panel.set_color(tc.card_bg);
    rename_panel.set_visible(false);

    let rename_lbl = ui::Label::new(i18n::t("Rename:"));
    rename_lbl.set_position(8, 8);
    rename_lbl.set_text_color(tc.text);
    rename_lbl.set_font_size(13);
    rename_panel.add(&rename_lbl);

    let rename_field = ui::TextField::new();
    rename_field.set_position(100, 4);
    rename_field.set_size(400, 26);
    rename_panel.add(&rename_field);

    let btn_rename_cancel = ui::Button::new(i18n::t("Cancel"));
    btn_rename_cancel.set_position(510, 4);
    btn_rename_cancel.set_size(90, 26);
    rename_panel.add(&btn_rename_cancel);

    let btn_rename_ok = ui::Button::new(i18n::t("Rename"));
    btn_rename_ok.set_position(608, 4);
    btn_rename_ok.set_size(116, 26);
    rename_panel.add(&btn_rename_ok);

    win.add(&rename_panel);

    // ── Main area: SplitView ─────────────────────────────────────────────
    let split = ui::SplitView::new();
    split.set_dock(ui::DOCK_FILL);
    split.set_orientation(ui::ORIENTATION_HORIZONTAL);
    split.set_split_ratio(23);
    split.set_first_size(SIDEBAR_WIDTH);
    split.set_min_split(10);
    split.set_max_split(40);
    win.add(&split);

    // ── Left: Sidebar ────────────────────────────────────────────────────
    let sidebar_panel = ui::View::new();
    sidebar_panel.set_dock(ui::DOCK_TOP);
    sidebar_panel.set_color(tc.window_bg);
    let sidebar_scroll = ui::ScrollView::new();
    sidebar_scroll.set_dock(ui::DOCK_FILL);
    sidebar_scroll.set_color(tc.window_bg);
    sidebar_scroll.add(&sidebar_panel);
    split.add(&sidebar_scroll);
    split.on_split_changed(|_| fit_volume_names());

    // ── Right: content area (holds both DataGrid and Canvas) ─────────────
    let content_panel = ui::View::new();
    content_panel.set_dock(ui::DOCK_FILL);
    content_panel.set_color(tc.window_bg);

    // DataGrid (list view — visible by default)
    let grid = ui::DataGrid::new(0, 0);
    grid.set_empty_text(i18n::t("This folder is empty"));
    grid.set_dock(ui::DOCK_FILL);
    grid.set_columns(&[
        ui::ColumnDef::new(i18n::t("Name")).width(380),
        ui::ColumnDef::new(i18n::t("Kind")).width(150),
        ui::ColumnDef::new(i18n::t("Size"))
            .width(118)
            .align(ui::ALIGN_RIGHT)
            .numeric(),
    ]);
    grid.set_row_height(26);
    grid.set_header_height(28);
    grid.set_selection_mode(ui::SELECTION_MULTI);
    grid.set_margin(0, 0, 0, 0);
    grid.set_draggable(true);
    grid.on_drag_start_raw(grid_drag_start_handler, 0);

    // Context menu — attached to grid AND added to parent panel (required!)
    let ctx_menu = ui::ContextMenu::new(i18n::t("Open|Copy Path"));
    ctx_menu.on_item_click(|e| {
        handle_context_action(e.index);
    });
    grid.set_context_menu(&ctx_menu);

    content_panel.add(&grid);
    content_panel.add(&ctx_menu);

    // The list shows this text itself, the icon view needs a line of its own.
    let icon_empty = ui::Label::new(i18n::t("This folder is empty"));
    icon_empty.set_dock(ui::DOCK_TOP);
    icon_empty.set_size(400, 24);
    icon_empty.set_margin(0, 150, 0, 0);
    icon_empty.set_font_size(13);
    icon_empty.set_text_color(tc.text_secondary);
    icon_empty.set_text_align(ui::TEXT_ALIGN_CENTER);
    icon_empty.set_visible(false);
    content_panel.add(&icon_empty);

    // FlowPanel in ScrollView (icon view — hidden by default)
    let icon_scroll = ui::ScrollView::new();
    icon_scroll.set_dock(ui::DOCK_FILL);
    icon_scroll.set_visible(false);
    icon_scroll.set_color(tc.window_bg);

    let icon_flow = ui::FlowPanel::new();
    icon_flow.set_dock(ui::DOCK_TOP);
    icon_flow.set_margin(0, 0, 14, 0); // Keep the vertical scrollbar clear of the last column.
    icon_flow.set_color(tc.window_bg);
    icon_flow.set_padding(8, 8, 8, 8);
    icon_scroll.add(&icon_flow);

    content_panel.add(&icon_scroll);
    content_panel.set_drop_target(true);
    content_panel.set_drop_formats(ui::dnd_format_mask(ui::DND_FORMAT_FILES));
    content_panel.on_drag_enter(|_| { ui::drag_accept(ui::DND_EFFECT_COPY); });
    content_panel.on_drop(|_| receive_files());

    split.add(&content_panel);

    // ── Create app state ─────────────────────────────────────────────────
    let mimetypes = icons::MimeDb::load();

    unsafe {
        APP = Some(AppState {
            cwd: String::from("/"),
            entries: Vec::new(),
            history: Vec::new(),
            history_pos: 0,
            sidebar_sel: 0,
            view_mode: VIEW_LIST,
            mimetypes,
            icon_cache: IconCache::new(),
            locations,
            grid,
            icon_scroll,
            icon_flow,
            icon_empty,
            icon_item_ids: Vec::new(),
            icon_selected: Vec::new(),
            icon_anchor: 0,
            path_field,
            path_box,
            crumbs,
            editing_path: false,
            view_buttons: [btn_list, btn_grid, btn_compact],
            btn_back,
            btn_fwd,
            sidebar_panel,
            sidebar_item_ids: Vec::new(),
            root_id: 0,
            quick_access_drop_idx: None,
            quick_access_append: false,
            volumes: Vec::new(),
            volume_item_ids: Vec::new(),
            volume_names: Vec::new(),
            sidebar_scroll,
            network_task: None,
            share_names: Vec::new(),
            sb_items_label,
            sb_sel_label,
            ctx_menu,
            ctx_menu_variant: 2,
            rename_panel,
            rename_field,
            rename_active: false,
            rename_idx: 0,
            clip_files: Vec::new(),
            clip_is_cut: false,
            copy_op: None,
        });
    }

    // Rows, breadcrumbs and view buttons pick their colours when built.
    win.on_theme_changed(|_| {
        rebuild_sidebar();
        draw_path();
        set_view_mode(app().view_mode);
        refresh_view();
    });

    // ── Initial load ─────────────────────────────────────────────────────
    rebuild_sidebar();
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw_args = process::args(&mut args_buf);
    let initial_path = if !raw_args.is_empty() && raw_args.starts_with('/') {
        raw_args
    } else {
        "/"
    };
    let saved_view = finder_schema().read_i64("config/view_mode").unwrap_or(0);
    set_view_mode(if (0..=2).contains(&saved_view) { saved_view as u32 } else { VIEW_LIST });
    navigate(initial_path);

    // ── Event handlers ───────────────────────────────────────────────────

    btn_back.on_click(|_| {
        navigate_back();
    });
    btn_fwd.on_click(|_| {
        navigate_forward();
    });
    btn_up.on_click(|_| {
        navigate_up();
    });
    btn_refresh.on_click(|_| {
        refresh_current();
    });
    app().view_buttons[0].on_click(|_| {
        set_view_mode(VIEW_LIST);
    });
    app().view_buttons[1].on_click(|_| {
        set_view_mode(VIEW_ICONS);
    });
    btn_rename_ok.on_click(|_| {
        apply_rename();
    });
    btn_rename_cancel.on_click(|_| {
        close_rename();
    });
    rename_field.on_submit(|_| {
        apply_rename();
    });

    extern "C" fn path_blur(_: u32, _: u32, _: u64) {
        if app().editing_path { end_edit(); }
    }
    path_field.on_blur_raw(path_blur, 0);
    path_field.on_submit(|_| {
        let s = app();
        let mut buf = [0u8; 512];
        let len = s.path_field.get_text(&mut buf);
        if len > 0 {
            if let Ok(typed) = core::str::from_utf8(&buf[..len as usize]) {
                let typed = typed.trim();
                if unc::network_path(typed) {
                    if len as usize >= buf.len() - 1 {
                        ui::MessageBox::show(ui::MessageBoxType::Alert, i18n::t("Network path too long."), None);
                        return;
                    }
                    network::open(typed);
                    return;
                }
                if !typed.is_empty() {
                    let mut path = if typed.starts_with('/') { String::from("/") } else { s.cwd.clone() };
                    for part in typed.split('/') {
                        match part {
                            "" | "." => continue,
                            ".." => path.truncate(parent_path(&path).len()),
                            name => path = build_full_path(&path, name),
                        }
                    }
                    navigate(&path);
                }
            }
        }
    });

    // DataGrid: double-click / Enter opens entry
    grid.on_submit(|e| {
        if e.index != u32::MAX {
            open_entry(e.index as usize);
        }
    });

    // DataGrid: selection changed → update context menu + status bar
    grid.on_selection_changed(|_| {
        update_context_menu();
        // Count how many rows are selected
        let s = app();
        let n = s.entries.len();
        let mut sel_count = 0usize;
        let mut last_sel = usize::MAX;
        for i in 0..n {
            if s.grid.is_row_selected(i as u32) {
                sel_count += 1;
                last_sel = i;
            }
        }
        if sel_count == 0 {
            s.sb_sel_label.set_text("");
        } else if sel_count == 1 {
            update_selection_status(last_sel);
        } else {
            let text = anyos_std::format!("{} {}", sel_count, i18n::t("items selected"));
            s.sb_sel_label.set_text(&text);
        }
    });

    // Keyboard shortcuts
    win.on_key_down(|ke| {
        if app().editing_path {
            if ke.keycode == ui::KEY_ESCAPE { end_edit(); app().grid.focus(); }
            return;
        }
        // Escape: close rename panel or quit
        if ke.keycode == ui::KEY_ESCAPE {
            if app().rename_active {
                close_rename();
            } else {
                ui::quit();
            }
            return;
        }

        if ke.ctrl() && ke.char_code == 'l' as u32 {
            edit_path();
            return;
        }
        // Ctrl+C: copy selected entries
        if ke.ctrl() && ke.char_code == 'c' as u32 {
            copy_selected();
            return;
        }

        // Ctrl+X: cut selected entries
        if ke.ctrl() && ke.char_code == 'x' as u32 {
            cut_selected();
            return;
        }

        // Ctrl+V: paste
        if ke.ctrl() && ke.char_code == 'v' as u32 {
            paste_entry();
            return;
        }

        // Delete: move selected entries to trash
        if ke.keycode == ui::KEY_DELETE {
            confirm_delete();
            return;
        }

        // F2: rename selected entry
        if ke.keycode == ui::KEY_F2 {
            let sel = app().grid.selected_row();
            if sel != u32::MAX && (sel as usize) < app().entries.len() {
                start_rename(sel as usize);
            }
            return;
        }

        if ke.keycode == ui::KEY_BACKSPACE {
            navigate_up();
            return;
        }

        if ke.alt() && ke.keycode == ui::KEY_LEFT {
            navigate_back();
            return;
        }

        if ke.alt() && ke.keycode == ui::KEY_RIGHT {
            navigate_forward();
            return;
        }

        if ke.keycode == ui::KEY_F5 {
            refresh_current();
            return;
        }

        // Type-ahead: typing a name prefix jumps to the matching entry
        if !ke.ctrl() && !ke.alt() && !app().rename_active {
            if let Some(ch) = char::from_u32(ke.char_code) {
                if !ch.is_control() && ch != ' ' || (ch == ' ' && typeahead_active()) {
                    typeahead_key(ch);
                    return;
                }
            }
        }

        // Arrow key navigation in icon view
        let s = app();
        if s.view_mode == VIEW_ICONS && !s.entries.is_empty() {
            let n = s.entries.len();
            let cols = icon_cols_per_row();
            let cur = icon_focused_index().unwrap_or(0);
            let new_idx = match ke.keycode {
                ui::KEY_LEFT => {
                    if cur > 0 {
                        Some(cur - 1)
                    } else {
                        None
                    }
                }
                ui::KEY_RIGHT => {
                    if cur + 1 < n {
                        Some(cur + 1)
                    } else {
                        None
                    }
                }
                ui::KEY_UP => {
                    if cur >= cols {
                        Some(cur - cols)
                    } else {
                        None
                    }
                }
                ui::KEY_DOWN => {
                    if cur + cols < n {
                        Some(cur + cols)
                    } else {
                        None
                    }
                }
                ui::KEY_HOME => Some(0),
                ui::KEY_END => Some(n - 1),
                ui::KEY_ENTER => {
                    open_entry(cur);
                    None
                }
                _ => None,
            };
            if let Some(idx) = new_idx {
                select_icon_item_with_mods(idx, ke.modifiers);
                let top = 8 + (idx / cols) as i32 * GRID_CELL_H as i32;
                let bottom = top + GRID_CELL_H as i32;
                let (_, y) = s.icon_scroll.scroll_offsets();
                let h = s.icon_scroll.get_size().1 as i32;
                if top < y || bottom > y + h {
                    s.icon_scroll.set_scroll_offsets(0, if top < y { top } else { bottom - h });
                }
            }
        }
    });

    win.set_min_size(680, 360);
    win.on_resize(|e| {
        let width = ui::Control::from_id(e.id).get_size().0;
        app().path_box.set_size(width.saturating_sub(532).max(130), 30);
        draw_path();
    });
    win.on_close(|_| {
        ui::quit();
    });

    // ── Menu bar ─────────────────────────────────────────────────────────
    let mut mb = ui::MenuBarBuilder::new()
        .menu(i18n::t("File"))
        .item(2, i18n::t("Quit"), 0)
        .end_menu()
        .menu(i18n::t("Edit"))
        .item(10, i18n::t("Cut"), 0)
        .item(11, i18n::t("Copy"), 0)
        .item(12, i18n::t("Paste"), 0)
        .item(15, i18n::t("Copy to folder…"), 0)
        .item(16, i18n::t("Move to folder…"), 0)
        .item(17, i18n::t("Add folder to Favorites"), 0)
        .separator()
        .item(13, i18n::t("Rename"), 0)
        .item(14, i18n::t("Delete"), 0)
        .end_menu()
        .menu(i18n::t("Go"))
        .item(20, i18n::t("Back"), 0)
        .item(21, i18n::t("Forward"), 0)
        .item(22, i18n::t("Up"), 0)
        .separator()
        .item(24, i18n::t("Trash"), 0)
        .separator()
        .item(23, i18n::t("Refresh"), 0)
        .end_menu()
        .menu(i18n::t("View"))
        .item(30, i18n::t("List"), 0)
        .item(31, i18n::t("Icons"), 0)
        .item(32, i18n::t("Compact view"), 0)
        .separator()
        .item(MENU_HIDDEN, i18n::t("Show Hidden Files"), hidden_flags())
        .end_menu();
    let menu_data = mb.build();
    let menu: &'static ui::MenuBar = anyos_std::Box::leak(anyos_std::Box::new(ui::MenuBar::set(win.id(), menu_data)));
    menu.on_item(move |e| match e.item_id {
        2 => ui::quit(),
        10 => cut_selected(),
        11 => copy_selected(),
        12 => paste_entry(),
        13 => {
            let sel = app().grid.selected_row();
            if sel != u32::MAX && (sel as usize) < app().entries.len() {
                start_rename(sel as usize);
            }
        }
        14 => confirm_delete(),
        20 => navigate_back(),
        21 => navigate_forward(),
        22 => navigate_up(),
        23 => refresh_current(),
        24 => navigate(&get_trash_dir()),
        30 => set_view_mode(VIEW_LIST),
        31 => set_view_mode(VIEW_ICONS),
        32 => set_view_mode(VIEW_COMPACT),
        MENU_HIDDEN => toggle_hidden(menu),
        15 => transfer_to(false),
        16 => transfer_to(true),
        17 => pin_selection(),
        _ => {}
    });

    // ── Run ──────────────────────────────────────────────────────────────
    let subscription = anyos_std::ipc::evt_sys_subscribe(0);
    let mut ticks = 0;
    ui::set_timer(500, move || {
        network::poll();
        if app().view_mode == VIEW_ICONS { fit_icon_rows(); }
        ticks += 1;
        if volumes::mounts_changed(subscription) || ticks >= 6 {
            ticks = 0;
            update_volumes();
        }
    });
    ui::run();
}

// ============================================================================
// Sidebar click handler
// ============================================================================

extern "C" fn sidebar_click_handler(_control_id: u32, _event_type: u32, userdata: u64) {
    let idx = userdata as usize;
    let s = app();
    if idx < s.locations.len() {
        let path = s.locations[idx].path.clone();
        navigate(&path);
    }
}

extern "C" fn volume_click_handler(_control_id: u32, _event_type: u32, userdata: u64) {
    let idx = userdata as usize;
    let s = app();
    if idx < s.volumes.len() {
        let path = s.volumes[idx].mount_path.clone();
        navigate(&path);
    }
}

extern "C" fn eject_click_handler(_control_id: u32, _event_type: u32, userdata: u64) {
    eject_volume(userdata as usize);
}
