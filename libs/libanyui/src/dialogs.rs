//! macOS-style file/folder dialogs — OpenFolder, OpenFile, SaveFile, CreateFolder.
//!
//! Each dialog is a standalone compositor window that is set modal to the
//! calling window. Uses the same blocking mini event loop as MessageBox.

mod browser;
mod panel;
mod typed;
mod types;
use libfiles::volumes;
pub(crate) mod layout;

use crate::control::{ControlId, ControlKind, DockStyle};
use crate::controls;
use crate::{event_loop, state, syscall};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use libconf_schema::{default_int, default_string, manifest, RegistryScope, ServiceSchema};

// ── Dialog state (module-level statics) ──────────────────────────────

static mut DIALOG_DISMISSED: bool = false;

/// Only dismiss the active native file picker, never its owner.
pub(crate) fn cancel_file_dialog(win_id: u32) -> bool {
    unsafe {
        if win_id == 0 || DIALOG_CARD_ID != win_id {
            return false;
        }
        if NEW_FOLDER.open {
            show_new_folder(false);
            return true;
        }
        DIALOG_RESULT_LEN = 0;
        DIALOG_DISMISSED = true;
        true
    }
}
static mut DIALOG_RESULT: [u8; 257] = [0; 257];
static mut DIALOG_RESULT_LEN: usize = 0;
static mut DIALOG_CURRENT_DIR: [u8; 257] = [0; 257];
static mut DIALOG_CURRENT_DIR_LEN: usize = 0;

static mut BROWSER: Option<browser::Browser> = None;
fn browser() -> Option<&'static mut browser::Browser> {
    unsafe { (*core::ptr::addr_of_mut!(BROWSER)).as_mut() }
}

/// Wishes of a program that opened the dialog with `file_panel`.
static mut PANEL: Option<panel::Panel> = None;
fn panel() -> Option<&'static mut panel::Panel> {
    unsafe { (*core::ptr::addr_of_mut!(PANEL)).as_mut() }
}

/// Row below the toolbar that asks for the name of a new folder.
struct NewFolder {
    row: ControlId,
    field: ControlId,
    create: ControlId,
    open: bool,
}
static mut NEW_FOLDER: NewFolder = NewFolder { row: 0, field: 0, create: 0, open: false };

/// Toolbar: back, forward, up, icons, list, new folder.
static mut TOOLS: [ControlId; 6] = [0; 6];
const TOOL_ICONS: [&str; 6] =
    ["chevron-left", "chevron-right", "arrow-up", "layout-grid", "list-details", "folder-plus"];
const TOOL_TIPS: [&str; 6] =
    ["Back", "Forward", "Parent folder", "Icon view", "List view", "New Folder"];
static mut DIALOG_READ_FAILED: bool = false;

#[inline(always)]
unsafe fn dialog_result_ptr() -> *const u8 {
    core::ptr::addr_of!(DIALOG_RESULT).cast::<u8>()
}

/// IDs of controls used by the dialog (so callbacks can find them).
static mut DIALOG_CARD_ID: ControlId = 0;
static mut DIALOG_PATH_LABEL_ID: ControlId = 0;
static mut DIALOG_STATUS_LABEL_ID: ControlId = 0;
static mut DIALOG_NAME_FIELD_ID: ControlId = 0;
static mut DIALOG_CONFIRM_BTN_ID: ControlId = 0;
static mut DIALOG_SHOW_FILES: bool = true;
static mut DIALOG_MODE: u64 = 0;
static mut DIALOG_INITIAL_DIR: [u8; 257] = [0; 257];
static mut DIALOG_INITIAL_DIR_LEN: usize = 0;
static mut DIALOG_DIR_COUNT: usize = 0;
static mut DIALOG_FILE_COUNT: usize = 0;
static mut DIALOG_PLACE_BUTTON_IDS: [ControlId; PLACE_COUNT] = [0; PLACE_COUNT];
static mut DIALOG_RECENT_PLACE_PATHS: [[u8; 257]; RECENT_PLACE_COUNT] =
    [[0; 257]; RECENT_PLACE_COUNT];
static mut DIALOG_RECENT_PLACE_LENS: [usize; RECENT_PLACE_COUNT] = [0; RECENT_PLACE_COUNT];
static mut DIALOG_RECENT_PLACE_COUNT: usize = 0;

const PLACE_CURRENT: usize = 0;
const STATIC_PLACE_COUNT: usize = 7;
const RECENT_PLACE_COUNT: usize = 4;
const DRIVE_COUNT: usize = 8;
const FIRST_DRIVE: usize = STATIC_PLACE_COUNT + RECENT_PLACE_COUNT;
const PLACE_COUNT: usize = FIRST_DRIVE + DRIVE_COUNT;

const PLACE_LABELS: [&str; STATIC_PLACE_COUNT] = [
    "Working folder",
    "Computer",
    "Home",
    "Desktop",
    "Documents",
    "Downloads",
    "Applications",
];

// These paths belong to the authenticated user. Never assume a /Users/name
// layout or derive a save directory from the application bundle.
static mut USER_DIRS: [[u8; 257]; 4] = [[0; 257]; 4];
static mut USER_DIR_LENS: [usize; 4] = [0; 4];

const FILE_DIALOG_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] =
    &[default_string("config/recent_places", ""), default_int("config/view_mode", 0)];
const FILE_DIALOG_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[];
const FILE_DIALOG_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "system/filedialog",
    RegistryScope::User,
    1,
    &["config"],
    FILE_DIALOG_DEFAULTS,
    FILE_DIALOG_MIGRATIONS,
);

fn dialog_schema() -> ServiceSchema<'static> {
    ServiceSchema::new("libanyui.filedialog", &FILE_DIALOG_MANIFEST)
}

// ── Texts ────────────────────────────────────────────────────────────

/// Text in the language of the user.
///
/// The library has its own translation table. It is only loaded once the
/// first dialog opens, so that other programs do not pay for it.
fn ensure_translations() {
    static LOADED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !LOADED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        anyos_std::i18n::init();
    }
}

pub(crate) fn tr(key: &'static str) -> &'static [u8] {
    ensure_translations();
    anyos_std::i18n::t(key).as_bytes()
}

// ── Path helpers ─────────────────────────────────────────────────────

fn status_error(message: &[u8]) {
    set_status(message, crate::controls::mark::ERROR, crate::theme::colors().text);
}

/// Line at the bottom. The mark says what a failure is, not the colour.
fn set_status(message: &[u8], mark: u32, color: u32) {
    let id = unsafe { DIALOG_STATUS_LABEL_ID };
    set_control_text(id, message, Some(color));
    if let Some(ctrl) = state().controls.iter_mut().find(|c| c.id() == id) {
        ctrl.base_mut().style.mark = mark;
        ctrl.base_mut().mark_dirty();
    }
}

fn child_path(name: &[u8], out: &mut [u8; 257]) -> Option<usize> {
    let dir = unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] };
    let len = layout::join_path(dir, name, out);
    if len.is_none() {
        status_error(tr("Invalid or too long path"));
    }
    len
}

/// The path for the text in the name field.
fn typed_path(text: &str, drive: &str, out: &mut [u8; 257]) -> Option<usize> {
    let folder = unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] };
    let path = typed::path(core::str::from_utf8(folder).ok()?, text, drive)?;
    if path.len() >= out.len() {
        return None;
    }
    out[..path.len()].copy_from_slice(path.as_bytes());
    out[path.len()] = 0;
    Some(path.len())
}

fn is_folder(path: &[u8]) -> bool {
    let mut stat = [0; 7];
    core::str::from_utf8(path).is_ok_and(|path| anyos_std::fs::stat(path, &mut stat) == 0) && stat[0] == 1
}

fn path_parent(path: &[u8], out: &mut [u8; 257]) -> usize {
    let len = path.len();
    if len <= 1 {
        // Already at root
        out[0] = b'/';
        out[1] = 0;
        return 1;
    }
    // Find last '/' (skip trailing slash)
    let search_end = if path[len - 1] == b'/' { len - 1 } else { len };
    let mut last_slash = 0;
    for i in (0..search_end).rev() {
        if path[i] == b'/' {
            last_slash = i;
            break;
        }
    }
    if last_slash == 0 {
        out[0] = b'/';
        out[1] = 0;
        return 1;
    }
    out[..last_slash].copy_from_slice(&path[..last_slash]);
    out[last_slash] = 0;
    last_slash
}

/// The name the list of places uses for this folder.
fn place_title(path: &str) -> Option<&str> {
    let home = (1..4).find(|&n| unsafe {
        USER_DIR_LENS[n] > 0 && &USER_DIRS[n][..USER_DIR_LENS[n]] == path.as_bytes()
    });
    if let Some(n) = home {
        return core::str::from_utf8(tr(["Desktop", "Documents", "Downloads"][n - 1])).ok();
    }
    let (dir, name) = path.rsplit_once('/')?;
    anyos_std::names::key(dir, name).map(anyos_std::i18n::t)
}

fn copy_path_to_dialog(path: &[u8]) {
    let place = core::str::from_utf8(path).ok()
        .and_then(|path| panel()?.place(path, anyos_std::user_dirs::account().as_ref()));
    let path = place.as_ref().map_or(path, |place| place.as_bytes());
    let len = path.len().min(256);
    unsafe {
        DIALOG_CURRENT_DIR[..len].copy_from_slice(&path[..len]);
        DIALOG_CURRENT_DIR[len] = 0;
        DIALOG_CURRENT_DIR_LEN = len;
    }
}

fn init_dialog_dir() {
    use anyos_std::{fs, user_dirs};
    user_dirs::ensure();
    let home = user_dirs::home().unwrap_or_default();
    let base = home.as_str();
    let paths = [
        String::from(if base.is_empty() { "/" } else { base }),
        format!("{}/Desktop", base),
        format!("{}/Documents", base),
        format!("{}/Downloads", base),
    ];
    for (i, path) in paths.iter().enumerate() {
        let mut stat = [0; 7];
        let len = if path.len() <= 256 && fs::stat(path, &mut stat) == 0 && stat[0] == 1 {
            path.len()
        } else {
            0
        };
        unsafe {
            USER_DIR_LENS[i] = len;
            USER_DIRS[i][..len].copy_from_slice(&path.as_bytes()[..len]);
        }
    }

    let mut cwd_buf = [0u8; 257];
    let n = syscall::getcwd(&mut cwd_buf) as usize;
    let cwd = cwd_buf.get(..n).unwrap_or_default();
    let in_bundle = cwd
        .split(|&b| b == b'/')
        .any(|part| part.len() >= 4 && part[part.len() - 4..].eq_ignore_ascii_case(b".app"));
    // Keep an explicit working directory supplied by a terminal or project.
    let initial = if cwd.len() > 1 && cwd.len() <= 256 && cwd.starts_with(b"/") && !in_bundle {
        cwd
    } else {
        [3, 4, 2, 1]
            .into_iter()
            .map(place_path)
            .find(|p| !p.is_empty())
            .unwrap_or(b"/")
    };
    unsafe {
        DIALOG_INITIAL_DIR[..initial.len()].copy_from_slice(initial);
        DIALOG_INITIAL_DIR_LEN = initial.len();
    }
    copy_path_to_dialog(initial);
}

fn set_control_text(id: ControlId, text: &[u8], text_color: Option<u32>) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.set_text(text);
        if let Some(color) = text_color {
            if let Some(tb) = ctrl.text_base_mut() {
                tb.text_style.text_color = color;
            }
        }
    }
}

fn set_control_disabled(id: ControlId, disabled: bool) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if ctrl.base().disabled != disabled {
            ctrl.base_mut().disabled = disabled;
            ctrl.base_mut().mark_dirty();
        }
    }
}

fn load_recent_places() {
    unsafe {
        DIALOG_RECENT_PLACE_PATHS = [[0; 257]; RECENT_PLACE_COUNT];
        DIALOG_RECENT_PLACE_LENS = [0; RECENT_PLACE_COUNT];
        DIALOG_RECENT_PLACE_COUNT = 0;
    }
    let schema = dialog_schema();
    let _ = schema.register();
    let Some(serialized) = schema.read_string("config/recent_places") else {
        return;
    };

    for part in serialized.split('|') {
        if part.is_empty() || !part.starts_with('/') {
            continue;
        }
        unsafe {
            if DIALOG_RECENT_PLACE_COUNT >= RECENT_PLACE_COUNT {
                break;
            }
            let idx = DIALOG_RECENT_PLACE_COUNT;
            let bytes = part.as_bytes();
            let len = bytes.len().min(256);
            DIALOG_RECENT_PLACE_PATHS[idx][..len].copy_from_slice(&bytes[..len]);
            DIALOG_RECENT_PLACE_PATHS[idx][len] = 0;
            DIALOG_RECENT_PLACE_LENS[idx] = len;
            DIALOG_RECENT_PLACE_COUNT += 1;
        }
    }
}

fn recent_place_index(path: &[u8]) -> Option<usize> {
    unsafe {
        for i in 0..DIALOG_RECENT_PLACE_COUNT {
            if DIALOG_RECENT_PLACE_LENS[i] == path.len()
                && &DIALOG_RECENT_PLACE_PATHS[i][..DIALOG_RECENT_PLACE_LENS[i]] == path
            {
                return Some(i);
            }
        }
    }
    None
}

fn store_recent_places() {
    let mut serialized = String::new();
    unsafe {
        for i in 0..DIALOG_RECENT_PLACE_COUNT {
            if DIALOG_RECENT_PLACE_LENS[i] == 0 {
                continue;
            }
            if !serialized.is_empty() {
                serialized.push('|');
            }
            if let Ok(path) =
                core::str::from_utf8(&DIALOG_RECENT_PLACE_PATHS[i][..DIALOG_RECENT_PLACE_LENS[i]])
            {
                serialized.push_str(path);
            }
        }
    }
    let schema = dialog_schema();
    let _ = schema.register();
    let _ = schema.write_string("config/recent_places", &serialized);
}

fn push_recent_place(path: &[u8]) {
    if path.is_empty() || path[0] != b'/' {
        return;
    }
    if path == b"/" || (1..STATIC_PLACE_COUNT).any(|i| place_path(i) == path) {
        return;
    }

    unsafe {
        if let Some(existing) = recent_place_index(path) {
            for i in (1..=existing).rev() {
                DIALOG_RECENT_PLACE_PATHS[i] = DIALOG_RECENT_PLACE_PATHS[i - 1];
                DIALOG_RECENT_PLACE_LENS[i] = DIALOG_RECENT_PLACE_LENS[i - 1];
            }
        } else if DIALOG_RECENT_PLACE_COUNT < RECENT_PLACE_COUNT {
            for i in (1..=DIALOG_RECENT_PLACE_COUNT).rev() {
                DIALOG_RECENT_PLACE_PATHS[i] = DIALOG_RECENT_PLACE_PATHS[i - 1];
                DIALOG_RECENT_PLACE_LENS[i] = DIALOG_RECENT_PLACE_LENS[i - 1];
            }
            DIALOG_RECENT_PLACE_COUNT += 1;
        } else {
            for i in (1..RECENT_PLACE_COUNT).rev() {
                DIALOG_RECENT_PLACE_PATHS[i] = DIALOG_RECENT_PLACE_PATHS[i - 1];
                DIALOG_RECENT_PLACE_LENS[i] = DIALOG_RECENT_PLACE_LENS[i - 1];
            }
        }

        let len = path.len().min(256);
        DIALOG_RECENT_PLACE_PATHS[0][..len].copy_from_slice(&path[..len]);
        DIALOG_RECENT_PLACE_PATHS[0][len] = 0;
        DIALOG_RECENT_PLACE_LENS[0] = len;
    }
    store_recent_places();
}

fn push_current_dir_recent() {
    let path = unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] };
    push_recent_place(path);
}

/// Drives, discs and network folders, as they were when the dialog opened.
fn drives() -> &'static mut Vec<volumes::Volume> {
    static mut DRIVES: Vec<volumes::Volume> = Vec::new();
    unsafe { &mut *core::ptr::addr_of_mut!(DRIVES) }
}

fn load_drives() {
    let mut list = volumes::discover_volumes();
    // A longer path does not fit into the dialog.
    list.retain(|drive| drive.mount_path.len() <= 256);
    list.truncate(DRIVE_COUNT);
    *drives() = list;
}

fn place_path(index: usize) -> &'static [u8] {
    if index >= FIRST_DRIVE {
        drives().get(index - FIRST_DRIVE).map_or(&[], |drive| drive.mount_path.as_bytes())
    } else if index < STATIC_PLACE_COUNT {
        if index == PLACE_CURRENT {
            unsafe { &DIALOG_INITIAL_DIR[..DIALOG_INITIAL_DIR_LEN] }
        } else {
            match index {
                1 => b"/",
                2..=5 => unsafe { &USER_DIRS[index - 2][..USER_DIR_LENS[index - 2]] },
                _ => b"/Applications",
            }
        }
    } else {
        let recent_idx = index - STATIC_PLACE_COUNT;
        unsafe {
            if recent_idx < DIALOG_RECENT_PLACE_COUNT {
                &DIALOG_RECENT_PLACE_PATHS[recent_idx][..DIALOG_RECENT_PLACE_LENS[recent_idx]]
            } else {
                &[]
            }
        }
    }
}

fn sync_place_buttons() {
    let tc = crate::theme::colors();
    let st = state();
    let button_ids = unsafe { DIALOG_PLACE_BUTTON_IDS };
    let selected = layout::active_place(
        unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] },
        button_ids
            .iter()
            .enumerate()
            .filter(|(_, id)| **id != 0)
            .map(|(i, _)| (i, place_path(i))),
    );
    for (index, &btn_id) in button_ids.iter().enumerate() {
        if btn_id == 0 {
            continue;
        }
        let active = selected == Some(index);
        if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == btn_id) {
            ctrl.set_color(if active {
                crate::theme::with_alpha(tc.accent, 44)
            } else {
                0
            });
            if let Some(tb) = ctrl.text_base_mut() {
                tb.text_style.text_color = tc.text;
                tb.text_style.font_id = if active { 1 } else { 0 };
            }
        }
    }
}

fn selected_entry() -> Option<&'static anyos_std::fs::DirEntry> {
    let b = browser()?;
    b.entries.get(b.selected()?)
}

fn sync_dialog_labels() {
    let tc = crate::theme::colors();
    let path_label_id = unsafe { DIALOG_PATH_LABEL_ID };
    let current_dir = unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] };
    if unsafe { DIALOG_MODE } == 3 {
        set_control_text(path_label_id, current_dir, Some(tc.text));
        set_status(b"", 0, tc.text_secondary);
        return;
    }
    if unsafe { DIALOG_READ_FAILED } {
        status_error(tr("Cannot read folder"));
        sync_place_buttons();
        return;
    }
    ensure_translations();
    let dirs = unsafe { DIALOG_DIR_COUNT };
    let mut status = anyos_std::i18n::count(dirs as u64, "{} folder", "{} folders [few]", "{} folders");
    if unsafe { DIALOG_SHOW_FILES } {
        let files = unsafe { DIALOG_FILE_COUNT };
        status.push_str(", ");
        status.push_str(&anyos_std::i18n::count(files as u64, "{} file", "{} files [few]", "{} files"));
    }
    set_status(status.as_bytes(), 0, tc.text_secondary);
    sync_place_buttons();
}

fn sync_name_field_from_selection() {
    if unsafe { DIALOG_MODE } != 2 {
        return;
    }
    let name_field_id = unsafe { DIALOG_NAME_FIELD_ID };
    if name_field_id == 0 {
        return;
    }
    if let Some(entry) = selected_entry().filter(|e| !e.is_dir()) {
        set_control_text(name_field_id, entry.name.as_bytes(), None);
    }
}

fn sync_confirm_button() {
    let confirm_btn_id = unsafe { DIALOG_CONFIRM_BTN_ID };
    if confirm_btn_id == 0 {
        return;
    }

    let disabled = match unsafe { DIALOG_MODE } {
        1 => match panel() {
            Some(p) => !p.folders() && selected_entry().is_none(),
            None => selected_entry().is_none(),
        },
        2 | 3 => {
            let st = state();
            let name_field_id = unsafe { DIALOG_NAME_FIELD_ID };
            if let Some(ctrl) = st.controls.iter().find(|c| c.id() == name_field_id) {
                ctrl.text().is_empty()
            } else {
                true
            }
        }
        _ => false,
    };
    set_control_disabled(confirm_btn_id, disabled);
}

fn refresh_dialog_state(update_name_from_selection: bool) {
    forget_replace();
    if update_name_from_selection {
        sync_name_field_from_selection();
    }
    sync_dialog_labels();
    sync_confirm_button();
}

// ── Directory listing ────────────────────────────────────────────────

/// Use the same variable-sized directory listing as other native apps.
/// The short, fixed record format loses names longer than 56 bytes.
fn list_directory(dir_path: &[u8], show_files: bool) -> Option<Vec<anyos_std::fs::DirEntry>> {
    let path = core::str::from_utf8(dir_path).ok()?;
    let mut entries: Vec<_> = anyos_std::fs::read_dir(path)
        .ok()?
        .filter(|entry| {
            (show_files || entry.is_dir())
                && !matches!(entry.name.as_str(), "" | "." | "..")
                && panel().map_or(true, |p| p.shows(&entry.name, entry.is_dir()))
        })
        .collect();
    // Folders first, then in the order of the names that are shown
    entries.sort_by_cached_key(|e| {
        let shown = anyos_std::i18n::shown_name(path, &e.name, e.is_dir());
        (!e.is_dir(), anyos_std::names::sort_key(shown), e.name.clone())
    });
    Some(entries)
}

/// Read the current folder and show it, together with the path bar and the
/// state of the toolbar.
fn show_folder() {
    let Some(b) = browser() else { return };
    let dir = unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] };
    let entries = list_directory(dir, unsafe { DIALOG_SHOW_FILES });
    let failed = entries.is_none();
    b.entries = entries.unwrap_or_default();
    let folders = b.entries.iter().filter(|e| e.is_dir()).count();
    unsafe {
        DIALOG_READ_FAILED = failed;
        DIALOG_DIR_COUNT = folders;
        DIALOG_FILE_COUNT = b.entries.len() - folders;
    }
    let path = core::str::from_utf8(dir).unwrap_or("/");
    b.visit(path);
    let hidden = || {
        anyos_std::fs::read_dir(path)
            .is_ok_and(|mut all| all.any(|e| !matches!(e.name.as_str(), "" | "." | "..")))
    };
    b.explain(if failed || !b.entries.is_empty() {
        &[]
    } else if hidden() {
        let folders = unsafe { !DIALOG_SHOW_FILES } || panel().is_some_and(|p| p.folders());
        tr(if folders { "No folders here" } else { "No matching files" })
    } else {
        tr("This folder is empty")
    });
    b.fill(path);
    draw_path();
    sync_tools();
    refresh_dialog_state(false);
}

fn draw_path() {
    let dir = unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] };
    let (mut window, mut h) = (0, 0);
    crate::anyui_get_size(unsafe { DIALOG_CARD_ID }, &mut window, &mut h);
    // Three buttons on each side, their gaps and the margins of the header.
    let width = window.saturating_sub(TOOLBAR_EXTENT);
    if let (Some(b), Ok(path)) = (browser(), core::str::from_utf8(dir)) {
        b.draw_path(path, width);
    }
}

const TOOL_W: u32 = 32;
const TOOLBAR_EXTENT: u32 = 6 * TOOL_W + 2 * 12 + 3 * 8;

fn sync_tools() {
    let Some(b) = browser() else { return };
    let tools = unsafe { TOOLS };
    set_control_disabled(tools[0], !b.can_go(false));
    set_control_disabled(tools[1], !b.can_go(true));
    set_control_disabled(tools[2], unsafe { DIALOG_CURRENT_DIR_LEN } <= 1);
    set_control_disabled(tools[5], unsafe { DIALOG_READ_FAILED });
    let tc = crate::theme::colors();
    for (tool, active) in [(3, b.as_icons), (4, !b.as_icons)] {
        let (image, side) = as_bytes_symbol(TOOL_ICONS[tool], if active { tc.accent } else { tc.text }, 19);
        crate::anyui_iconbutton_set_pixels(tools[tool], image.as_ptr(), side, side);
    }
}

fn open_path(path: &[u8]) {
    show_new_folder(false);
    copy_path_to_dialog(path);
    show_folder();
}

fn open_parent() {
    let mut parent = [0u8; 257];
    let len = unsafe { path_parent(&DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN], &mut parent) };
    if len != unsafe { DIALOG_CURRENT_DIR_LEN } {
        open_path(&parent[..len]);
    }
}

/// Enter or double-click: open a folder, choose a file.
fn activate() {
    if let Some(p) = panel().filter(|_| browser().is_some_and(|b| b.chosen().len() > 1)) {
        return choose(p);
    }
    let Some(entry) = selected_entry() else { return };
    let mut full = [0u8; 257];
    let Some(len) = child_path(entry.name.as_bytes(), &mut full) else {
        return;
    };
    if entry.is_dir() && !panel().is_some_and(|p| p.is_package(&entry.name)) {
        open_path(&full[..len]);
    } else if unsafe { DIALOG_MODE } == 2 {
        dialog_confirm_clicked(0, 0, 2);
    } else {
        finish_dialog(&full[..len], false);
    }
}

/// Answer of a panel: all entries that are selected, or the folder itself.
fn choose(p: &mut panel::Panel) {
    let Some(b) = browser() else { return };
    let chosen: Vec<_> = b.chosen().into_iter().filter_map(|i| b.entries.get(i)).collect();
    if let [entry] = chosen[..] {
        if !p.takes(entry) {
            return activate();
        }
    }
    let mut full = [0u8; 257];
    let mut first = None;
    let mut found = Vec::new();
    for entry in chosen.iter().filter(|e| p.takes(e)) {
        let Some(len) = child_path(entry.name.as_bytes(), &mut full) else { return };
        found.push(String::from_utf8_lossy(&full[..len]).into_owned());
        first.get_or_insert((full, len, entry.is_dir()));
    }
    p.found = found;
    match first {
        Some((path, len, folder)) => finish_dialog(&path[..len], folder),
        None if p.folders() && chosen.is_empty() => {
            finish_dialog(unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] }, true)
        }
        None => {}
    }
}

/// The first press on "Save" says that the file exists, the second replaces it.
fn may_replace(p: &mut panel::Panel, path: &[u8]) -> bool {
    let Ok(path) = core::str::from_utf8(path) else { return false };
    let mut stat = [0; 7];
    if p.replace == path || anyos_std::fs::stat(path, &mut stat) != 0 {
        return true;
    }
    if stat[0] == 1 {
        status_error(tr("A folder has this name"));
        return false;
    }
    p.replace = path.into();
    status_error(tr("This file already exists"));
    set_control_text(unsafe { DIALOG_CONFIRM_BTN_ID }, tr("Replace"), None);
    crate::anyui_set_color(unsafe { DIALOG_CONFIRM_BTN_ID }, crate::theme::colors().destructive);
    false
}

/// Another name or folder: "Save" is a harmless button again.
fn forget_replace() {
    let Some(p) = panel().filter(|p| !p.replace.is_empty()) else { return };
    p.replace.clear();
    let label = if p.action.is_empty() { tr("Save") } else { p.action.as_bytes() };
    set_control_text(unsafe { DIALOG_CONFIRM_BTN_ID }, label, None);
    crate::anyui_set_color(unsafe { DIALOG_CONFIRM_BTN_ID }, crate::theme::colors().accent);
}

fn show_new_folder(open: bool) {
    let (row, field, create) = unsafe { (NEW_FOLDER.row, NEW_FOLDER.field, NEW_FOLDER.create) };
    if row == 0 || unsafe { NEW_FOLDER.open } == open {
        return;
    }
    unsafe { NEW_FOLDER.open = open };
    crate::anyui_set_visible(row, open as u32);
    if open {
        let wanted = core::str::from_utf8(tr("New Folder")).unwrap_or("New Folder");
        let name = browser().map(|b| browser::free_name(&b.entries, wanted)).unwrap_or_default();
        set_control_text(field, name.as_bytes(), None);
        set_control_disabled(create, false);
        crate::anyui_set_focus(field);
        crate::anyui_textfield_select_all(field);
    } else {
        focus_view();
    }
}

/// Give the keyboard back to the file name or the list.
fn focus_view() {
    let name = unsafe { DIALOG_NAME_FIELD_ID };
    if name != 0 {
        crate::anyui_set_focus(name);
    } else if let Some(b) = browser() {
        // The icon view gets its keys through the window.
        if !b.as_icons {
            crate::anyui_set_focus(b.list);
        } else if let Some(old) = state().focused.take() {
            if let Some(ctrl) = state().controls.iter_mut().find(|c| c.id() == old) {
                ctrl.handle_blur();
            }
        }
    }
}

// ── Callbacks ────────────────────────────────────────────────────────

extern "C" fn dialog_cancel_clicked(_id: u32, _event_type: u32, _userdata: u64) {
    unsafe {
        DIALOG_RESULT_LEN = 0;
        DIALOG_DISMISSED = true;
    }
}

fn finish_dialog(path: &[u8], folder: bool) {
    unsafe {
        DIALOG_RESULT[..path.len()].copy_from_slice(path);
        DIALOG_RESULT_LEN = path.len();
        DIALOG_DISMISSED = true;
    }
    if folder {
        push_recent_place(path);
    } else {
        push_current_dir_recent();
    }
}

extern "C" fn dialog_confirm_clicked(_id: u32, _event_type: u32, mode: u64) {
    let mut full = [0u8; 257];
    if mode < 2 {
        if let Some(p) = panel() {
            return choose(p);
        }
        match selected_entry() {
            Some(entry) if mode == 0 => {
                if let Some(len) = child_path(entry.name.as_bytes(), &mut full) {
                    finish_dialog(&full[..len], true);
                }
            }
            Some(_) => activate(),
            None if mode == 0 => {
                finish_dialog(unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] }, true)
            }
            None => {}
        }
        return;
    }

    let field = unsafe { DIALOG_NAME_FIELD_ID };
    let Some(ctrl) = state().controls.iter().find(|c| c.id() == field) else {
        return;
    };
    let mut name = ctrl.text().to_vec();
    if name.is_empty() {
        return;
    }
    let text = String::from_utf8_lossy(&name).into_owned();
    let drive = panel().map(|p| p.drive.clone()).unwrap_or_default();
    if mode == 2 && typed::names_place(&text, &drive) {
        // A folder is a place to look at, not an answer.
        let place = typed_path(&text, &drive, &mut full);
        if place.is_some_and(|len| is_folder(&full[..len])) {
            open_path(&full[..place.unwrap_or(0)]);
            let name = panel().map(|p| p.name.clone()).unwrap_or_default();
            set_control_text(field, name.as_bytes(), None);
            sync_confirm_button();
            return;
        }
    }
    if let Some(p) = panel() {
        name = p.complete(&text).into_bytes();
    }
    let Some(len) = typed_path(&String::from_utf8_lossy(&name), &drive, &mut full) else {
        status_error(tr("Invalid or too long path"));
        return;
    };
    let mut parent = [0u8; 257];
    let above = path_parent(&full[..len], &mut parent);
    if !is_folder(&parent[..above]) {
        status_error(tr("This folder does not exist"));
        return;
    }
    if let Some(p) = panel() {
        if !may_replace(p, &full[..len]) {
            return;
        }
    }
    let create = mode == 3;
    if create && !browser::make_folder(&full[..=len]) {
        status_error(tr("Could not create folder"));
        return;
    }
    finish_dialog(&full[..len], create);
}

extern "C" fn dialog_tool_clicked(_id: u32, _event_type: u32, tool: u64) {
    match tool {
        0 | 1 => {
            if let Some(path) = browser().and_then(|b| b.go(tool == 1)) {
                open_path(path.as_bytes());
            }
        }
        2 => open_parent(),
        3 | 4 => {
            let icons = tool == 3;
            let dir = unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] };
            if let (Some(b), Ok(path)) = (browser(), core::str::from_utf8(dir)) {
                b.show_as(icons, path);
                let _ = dialog_schema().write_i64("config/view_mode", icons as i64);
            }
            sync_tools();
            sync_confirm_button();
            focus_view();
        }
        _ => show_new_folder(!unsafe { NEW_FOLDER.open }),
    }
}

extern "C" fn new_folder_changed(field: u32, _event_type: u32, _userdata: u64) {
    let empty = state().controls.iter().find(|c| c.id() == field).map_or(true, |c| c.text().is_empty());
    set_control_disabled(unsafe { NEW_FOLDER.create }, empty);
}

extern "C" fn new_folder_cancelled(_id: u32, _event_type: u32, _userdata: u64) {
    show_new_folder(false);
}

extern "C" fn new_folder_confirmed(_id: u32, _event_type: u32, _userdata: u64) {
    let field = unsafe { NEW_FOLDER.field };
    let Some(name) = state().controls.iter().find(|c| c.id() == field).map(|c| c.text().to_vec()) else {
        return;
    };
    if name.is_empty() {
        return;
    }
    // A slash would create the folder somewhere else.
    if name.contains(&b'/') || name == b"." || name == b".." {
        status_error(tr("Invalid or too long path"));
        return;
    }
    let mut full = [0u8; 257];
    let Some(len) = child_path(&name, &mut full) else {
        return;
    };
    if browser::make_folder(&full[..=len]) {
        open_path(&full[..len]);
    } else {
        status_error(tr("Could not create folder"));
    }
}

pub(super) extern "C" fn cell_clicked(_id: u32, _event_type: u32, index: u64) {
    if let Some(b) = browser() {
        let ctrl = state().last_modifiers & crate::control::MOD_CTRL != 0;
        if ctrl && panel().is_some_and(|p| p.many()) {
            b.toggle(index as usize);
        } else {
            b.select(Some(index as usize));
        }
    }
    refresh_dialog_state(true);
}

pub(super) extern "C" fn cell_opened(_id: u32, _event_type: u32, index: u64) {
    if let Some(b) = browser() {
        b.select(Some(index as usize));
    }
    activate();
}

pub(super) extern "C" fn crumb_clicked(_id: u32, _event_type: u32, end: u64) {
    let mut path = [0u8; 257];
    let end = (end as usize).min(unsafe { DIALOG_CURRENT_DIR_LEN });
    path[..end].copy_from_slice(unsafe { &DIALOG_CURRENT_DIR[..end] });
    open_path(&path[..end]);
}

/// Keys that no control used.
extern "C" fn dialog_key(_id: u32, _event_type: u32, _userdata: u64) {
    use crate::control::{KEY_BACKSPACE, KEY_ENTER};
    let st = state();
    let kind = st.focused.and_then(|id| st.controls.iter().find(|c| c.id() == id)).map(|c| c.kind());
    if kind == Some(ControlKind::TextField) {
        return;
    }
    let icons = browser().is_some_and(|b| b.as_icons);
    match st.last_keycode {
        KEY_BACKSPACE => open_parent(),
        // Without a selection, "Choose" means this folder.
        KEY_ENTER if selected_entry().is_none() => {
            let mode = unsafe { DIALOG_MODE };
            if mode == 0 || panel().is_some_and(|p| p.folders()) {
                dialog_confirm_clicked(0, 0, mode);
            }
        }
        KEY_ENTER if icons => activate(),
        key => {
            if browser().is_some_and(|b| b.step(key)) {
                refresh_dialog_state(true);
            }
        }
    }
}

extern "C" fn dialog_resized(_id: u32, _event_type: u32, _userdata: u64) {
    if let Some(b) = browser() {
        b.fit();
    }
    draw_path();
}

extern "C" fn dialog_place_clicked(_id: u32, _event_type: u32, userdata: u64) {
    let index = userdata as usize;
    if index >= PLACE_COUNT {
        return;
    }
    let path = place_path(index);
    if path.is_empty() {
        return;
    }
    open_path(path);
}

extern "C" fn dialog_list_activated(_id: u32, _event_type: u32, _userdata: u64) {
    activate();
}

extern "C" fn dialog_list_changed(_id: u32, _event_type: u32, _userdata: u64) {
    refresh_dialog_state(true);
}

/// Another file type: the list shows its files, a name gets its extension.
extern "C" fn dialog_type_changed(list: u32, _event_type: u32, _userdata: u64) {
    let Some(p) = panel() else { return };
    let chosen = crate::anyui_get_state(list) as usize;
    if chosen == p.types.chosen || chosen >= p.types.list.len() {
        return;
    }
    p.types.chosen = chosen;
    let field = unsafe { DIALOG_NAME_FIELD_ID };
    if let Some(ctrl) = state().controls.iter().find(|c| field != 0 && c.id() == field) {
        let name = String::from_utf8_lossy(ctrl.text()).into_owned();
        if let Some(name) = p.types.renamed(&name) {
            set_control_text(field, name.as_bytes(), None);
        }
    }
    show_folder();
    refresh_dialog_state(false);
}

extern "C" fn dialog_name_changed(_id: u32, _event_type: u32, _userdata: u64) {
    refresh_dialog_state(false);
}

/// Restore the previous keyboard target if it still exists. A nested event
/// loop can also remove the owner or focus a different window.
pub(crate) fn close(win: ControlId, previous_focus: Option<ControlId>) {
    crate::anyui_destroy_window(win);
    if let Some(id) = previous_focus {
        let st = state();
        if st.focused.is_none()
            && st.controls.iter().any(|c| {
                c.id() == id && c.base().visible && !c.base().disabled && c.accepts_focus()
            })
        {
            crate::anyui_set_focus(id);
        }
    }
}

pub(crate) fn work_area() -> layout::WorkArea {
    let (mut w, mut h) = (0, 0);
    crate::anyui_screen_size(&mut w, &mut h);
    // Older compositors use the standard bottom dock and menu bar.
    anyos_std::display::primary_work_area(w, h).unwrap_or((0, 25, w, h.saturating_sub(99)))
}

/// The dock layout controls the other dimension. All extents are logical.
pub(crate) fn child(
    parent: ControlId,
    kind: ControlKind,
    dock: DockStyle,
    extent: u32,
    text: &[u8],
) -> ControlId {
    let id = crate::anyui_create_control(kind as u32, text.as_ptr(), text.len() as u32);
    crate::anyui_set_dock(id, dock as u32);
    if extent > 0 {
        crate::anyui_set_size(id, extent, extent);
    }
    crate::anyui_add_child(parent, id);
    id
}

pub(crate) fn symbol(name: &str, color: u32, logical_size: u32) -> Vec<u32> {
    symbol_at(name, color, crate::theme::scale(logical_size))
}

/// Symbol with a side in device pixels, empty if there is none of this name.
pub(crate) fn symbol_at(name: &str, color: u32, size: u32) -> Vec<u32> {
    let mut pixels = vec![0; (size * size) as usize];
    if libimage_client::iconpack_render_cached(name, false, size, color, &mut pixels).is_err() {
        pixels.clear();
    }
    pixels
}

/// Symbol together with its side in device pixels.
fn as_bytes_symbol(name: &str, color: u32, logical_size: u32) -> (Vec<u32>, u32) {
    (symbol(name, color, logical_size), crate::theme::scale(logical_size))
}

fn tool(header: ControlId, dock: DockStyle, index: usize, gap: (i32, i32)) {
    let id = child(header, ControlKind::IconButton, dock, TOOL_W, &[]);
    crate::anyui_set_margin(id, gap.0, 0, gap.1, 0);
    crate::anyui_iconbutton_set_flat(id, 1);
    let (image, side) = as_bytes_symbol(TOOL_ICONS[index], crate::theme::colors().text, 19);
    crate::anyui_iconbutton_set_pixels(id, image.as_ptr(), side, side);
    let tip = tr(TOOL_TIPS[index]);
    crate::anyui_set_tooltip(id, tip.as_ptr(), tip.len() as u32);
    crate::anyui_on_click(id, dialog_tool_clicked, index as u64);
    unsafe { TOOLS[index] = id };
}

/// Hidden until somebody asks for a new folder.
fn build_new_folder(window: ControlId) {
    use crate::{anyui_on_click, anyui_set_margin};
    let tc = crate::theme::colors();
    let row = child(window, ControlKind::View, DockStyle::Top, 46, &[]);
    crate::anyui_set_color(row, tc.toolbar_bg);
    crate::anyui_set_padding(row, 16, 4, 16, 10);
    // As wide as the text needs, translations differ in length.
    let caption = tr("New Folder");
    let width = browser::measure(core::str::from_utf8(caption).unwrap_or(""), 13) + 14;
    let label = child(row, ControlKind::Label, DockStyle::Left, width.max(90), caption);
    crate::anyui_set_padding(label, 0, 8, 0, 0);
    crate::anyui_set_text_color(label, tc.text_secondary);
    let create = child(row, ControlKind::Button, DockStyle::Right, 94, tr("Create"));
    crate::anyui_set_color(create, tc.accent);
    anyui_set_margin(create, 10, 0, 0, 0);
    anyui_on_click(create, new_folder_confirmed, 0);
    let cancel = child(row, ControlKind::Button, DockStyle::Right, 94, tr("Cancel"));
    anyui_set_margin(cancel, 10, 0, 0, 0);
    anyui_on_click(cancel, new_folder_cancelled, 0);
    let field = child(row, ControlKind::TextField, DockStyle::Fill, 0, &[]);
    crate::anyui_on_change(field, new_folder_changed, 0);
    crate::anyui_on_submit(field, new_folder_confirmed, 0);
    crate::anyui_set_visible(row, 0);
    unsafe { NEW_FOLDER = NewFolder { row, field, create, open: false } };
}

fn build_places(window: ControlId, width: u32) {
    use crate::{anyui_set_color, anyui_set_margin, anyui_set_padding};
    let tc = crate::theme::colors();
    let panel = child(window, ControlKind::View, DockStyle::Left, width, &[]);
    anyui_set_color(panel, tc.sidebar_bg);
    let list = child(panel, ControlKind::ScrollView, DockStyle::Fill, 0, &[]);
    // A docked child spanning the entire scroll view would force a
    // horizontal scrollbar as soon as the vertical one appears.
    anyui_set_padding(list, 0, 0, 6, 0);
    let icons = [
        "folder",
        "device-desktop",
        "home",
        "device-desktop",
        "files",
        "download",
        "apps",
    ];
    let mut ids = [0; PLACE_COUNT];
    let mut recent_heading = false;
    let order = (0..STATIC_PLACE_COUNT).chain(FIRST_DRIVE..PLACE_COUNT).chain(STATIC_PLACE_COUNT..FIRST_DRIVE);
    for index in order {
        let path = place_path(index);
        let drive = index.checked_sub(FIRST_DRIVE).and_then(|i| drives().get(i));
        let recent = index >= STATIC_PLACE_COUNT && drive.is_none();
        if path.is_empty() || (0..PLACE_COUNT).any(|i| ids[i] != 0 && place_path(i) == path) {
            continue;
        }
        let id = &mut ids[index];
        if index == 0 || (recent && !recent_heading) {
            let title: &[u8] = if recent { tr("Recent") } else { tr("Locations") };
            let heading = child(list, ControlKind::Label, DockStyle::Top, 24, title);
            anyui_set_margin(heading, 18, 14, 8, 0);
            crate::anyui_set_text_color(heading, tc.text_secondary);
            crate::anyui_set_font(heading, 1);
            crate::anyui_set_font_size(heading, 12);
            recent_heading = recent;
        }
        let label = if let Some(drive) = drive {
            drive.name.as_bytes()
        } else if recent {
            path.rsplit(|&c| c == b'/')
                .find(|s| !s.is_empty())
                .unwrap_or(path)
        } else {
            let canonical = (1..STATIC_PLACE_COUNT)
                .find(|&i| place_path(i) == path)
                .unwrap_or(index);
            tr(PLACE_LABELS[canonical])
        };
        *id = child(list, ControlKind::LinkLabel, DockStyle::Top, 31, label);
        anyui_set_margin(*id, 8, 0, 8, 2);
        anyui_set_padding(*id, 10, 0, 8, 0);
        crate::anyui_set_font_size(*id, 13);
        crate::anyui_on_click(*id, dialog_place_clicked, index as u64);
        crate::anyui_set_tooltip(*id, path.as_ptr(), path.len() as u32);
        if let Some(ctrl) = state().controls.iter_mut().find(|c| c.id() == *id) {
            ctrl.base_mut().style.hover_bg = tc.control_hover;
            ctrl.base_mut().style.radius = 7;
            if let Some(link) = crate::control::cast_mut::<controls::link_label::LinkLabel>(
                ctrl,
                ControlKind::LinkLabel,
            ) {
                link.icon = symbol(
                    match drive {
                        // The same symbols as in the sidebar of Finder.
                        Some(drive) if drive.network => "network",
                        Some(drive) if drive.transport == 4 => "device-sd-card",
                        Some(drive) if drive.transport == 3 => "device-usb",
                        Some(drive) if drive.fs_type.eq_ignore_ascii_case("iso9660") => "disc",
                        Some(_) => "server",
                        None => icons.get(index).copied().unwrap_or("history"),
                    },
                    tc.accent,
                    18,
                );
            }
        }
    }
    unsafe {
        DIALOG_PLACE_BUTTON_IDS = ids;
    }
}

enum DialogType {
    OpenFolder,
    OpenFile,
    SaveFile,
    CreateFolder,
}

/// A default name with a path starts in its folder. Returns the name alone.
fn begin_in_folder(name: &[u8]) -> &[u8] {
    let Some(at) = name.iter().rposition(|&b| b == b'/') else { return name };
    let folder = &name[..at.max(1)];
    let mut stat = [0; 7];
    let is_folder = core::str::from_utf8(folder).is_ok_and(|f| anyos_std::fs::stat(f, &mut stat) == 0 && stat[0] == 1);
    if name[0] == b'/' && folder.len() <= 256 && is_folder {
        copy_path_to_dialog(folder);
    }
    &name[at + 1..]
}

fn run_file_dialog(
    dialog_type: DialogType,
    default_name: &[u8],
    custom_title: &[u8],
    owner: Option<ControlId>,
) -> usize {
    use crate::{anyui_set_color, anyui_set_margin, anyui_set_padding};
    // A timer can request another picker while a nested UI loop is active.
    // Keep the first picker's result and controls intact.
    if unsafe { DIALOG_CARD_ID } != 0 {
        return 0;
    }
    let previous_focus = state().focused;
    let owner = owner.or_else(|| state().windows.last().copied());
    let create = matches!(dialog_type, DialogType::CreateFolder);
    let save = matches!(dialog_type, DialogType::SaveFile);
    let show_files = save || matches!(dialog_type, DialogType::OpenFile);
    let tc = crate::theme::colors();
    let (title, action, mode): (&[u8], &[u8], u64) = match dialog_type {
        DialogType::OpenFolder => (tr("Open Folder"), tr("Choose"), 0),
        DialogType::OpenFile => (tr("Open File"), tr("Open"), 1),
        DialogType::SaveFile => (tr("Save File"), tr("Save"), 2),
        DialogType::CreateFolder => (tr("New Folder"), tr("Create"), 3),
    };
    let title = if custom_title.is_empty() { title } else { custom_title };
    let action = match panel() {
        Some(p) if !p.action.is_empty() => p.action.as_bytes(),
        _ => action,
    };
    let area = work_area();
    let (max_w, max_h) = layout::available(area);
    let w = max_w.min(if create { 440 } else { 784 });
    let h = max_h.min(if create {
        154
    } else if save {
        534
    } else {
        494
    });
    let (x, y) = match owner {
        Some(id) => crate::center_on_owner(id, w, h),
        None => layout::position(
            area,
            ((area.0 + area.2 / 2) as i32, (area.1 + area.3 / 2) as i32),
            (w, h),
        ),
    };
    // Only the two-pane pickers can be resized.
    let flags = if create {
        0x02 | 0x10 | 0x20
    } else {
        0x10 | 0x20
    };
    let win = crate::anyui_create_window(title.as_ptr(), title.len() as u32, x, y, w, h, flags);
    if win == 0 {
        return 0;
    }
    if let Some(id) = owner {
        crate::anyui_set_modal(win, id);
    }
    crate::anyui_set_min_size(win, w.min(460), h.min(280));
    init_dialog_dir();
    let default_name = begin_in_folder(default_name);
    load_recent_places();
    load_drives();
    unsafe {
        DIALOG_RESULT_LEN = 0;
        DIALOG_DISMISSED = false;
        DIALOG_MODE = mode;
        DIALOG_SHOW_FILES = show_files;
        DIALOG_DIR_COUNT = 0;
        DIALOG_FILE_COUNT = 0;
        DIALOG_PLACE_BUTTON_IDS = [0; PLACE_COUNT];
        DIALOG_CARD_ID = win;
        BROWSER = None;
        NEW_FOLDER = NewFolder { row: 0, field: 0, create: 0, open: false };
    }

    // The title bar already tells the user which action they are performing.
    // The toolbar is for navigation, and the footer always anchors actions.
    let compact = max_h < 194;
    let inset = if compact { 1 } else { 9 };
    let header = child(
        win,
        ControlKind::View,
        DockStyle::Top,
        32 + 2 * inset as u32,
        &[],
    );
    anyui_set_color(header, tc.toolbar_bg);
    anyui_set_padding(header, 12, inset, 12, inset);
    if create {
        let id = child(header, ControlKind::Label, DockStyle::Left, 86, tr("Location"));
        anyui_set_padding(id, 4, 8, 0, 0);
        crate::anyui_set_text_color(id, tc.text_secondary);
    } else {
        for index in 0..3 {
            tool(header, DockStyle::Left, index, (0, 0));
        }
        // The first control of the right side is the outermost one.
        tool(header, DockStyle::Right, 5, (8, 0));
        tool(header, DockStyle::Right, 4, (0, 0));
        tool(header, DockStyle::Right, 3, (8, 0));
    }
    let kind = if create { ControlKind::Label } else { ControlKind::View };
    let path = child(header, kind, DockStyle::Fill, 0, &[]);
    if create {
        anyui_set_padding(path, 0, 8, 0, 0);
        crate::anyui_set_font(path, 1);
        crate::anyui_set_font_size(path, 13);
    } else {
        anyui_set_margin(path, 8, 0, 0, 0);
        anyui_set_color(path, tc.control_bg);
        if let Some(ctrl) = state().controls.iter_mut().find(|c| c.id() == path) {
            ctrl.base_mut().style.radius = 7;
        }
        build_new_folder(win);
    }

    let (pad, row_h, gap, action_h) = if compact {
        (2, 28, 4, 28)
    } else {
        (12, 34, 12, 32)
    };
    // One type needs no choice.
    let types = panel().filter(|p| p.types.list.len() > 1).map(|p| (p.types.labels(), p.types.chosen));
    let rows = u32::from(create || save) + u32::from(types.is_some());
    let footer_h = 2 * pad + 2 + action_h + rows * (row_h + gap);
    let footer = child(win, ControlKind::View, DockStyle::Bottom, footer_h, &[]);
    anyui_set_color(footer, tc.toolbar_bg);
    anyui_set_padding(footer, 16, pad as i32, 16, pad as i32 + 2);
    let name = if create || save {
        let row = child(footer, ControlKind::View, DockStyle::Top, row_h, &[]);
        anyui_set_margin(row, 0, 0, 0, gap as i32);
        let caption: &[u8] = if create { tr("Name") } else { tr("File name") };
        let label = child(row, ControlKind::Label, DockStyle::Left, 82, caption);
        crate::anyui_set_text_color(label, tc.text_secondary);
        anyui_set_padding(label, 0, (row_h as i32 - 16) / 2, 0, 0);
        let field = child(
            row,
            ControlKind::TextField,
            DockStyle::Fill,
            0,
            default_name,
        );
        let hint: &[u8] = if create {
            tr("Folder name")
        } else {
            tr("Choose a file name")
        };
        crate::anyui_textfield_set_placeholder(field, hint.as_ptr(), hint.len() as u32);
        crate::anyui_on_change(field, dialog_name_changed, 0);
        crate::anyui_on_submit(field, dialog_confirm_clicked, mode);
        field
    } else {
        0
    };
    if let Some((labels, chosen)) = types {
        let row = child(footer, ControlKind::View, DockStyle::Top, row_h, &[]);
        anyui_set_margin(row, 0, 0, 0, gap as i32);
        let label = child(row, ControlKind::Label, DockStyle::Left, 82, tr("File type"));
        crate::anyui_set_text_color(label, tc.text_secondary);
        anyui_set_padding(label, 0, (row_h as i32 - 16) / 2, 0, 0);
        let list = child(row, ControlKind::DropDown, DockStyle::Fill, 0, labels.as_bytes());
        crate::anyui_set_state(list, chosen as u32);
        crate::anyui_on_change(list, dialog_type_changed, 0);
    }
    let wide = core::str::from_utf8(action).map_or(0, |a| browser::measure(a, 14) + 32);
    let confirm = child(footer, ControlKind::Button, DockStyle::Right, wide.clamp(94, 200), action);
    anyui_set_color(confirm, tc.accent);
    crate::anyui_on_click(confirm, dialog_confirm_clicked, mode);
    let cancel = child(footer, ControlKind::Button, DockStyle::Right, 86, tr("Cancel"));
    anyui_set_margin(cancel, 0, 0, 10, 0);
    crate::anyui_on_click(cancel, dialog_cancel_clicked, 0);
    let status = child(footer, ControlKind::Label, DockStyle::Fill, 0, &[]);
    anyui_set_padding(status, 0, 9, 8, 0);
    crate::anyui_set_font_size(status, 12);

    unsafe {
        DIALOG_PATH_LABEL_ID = path;
        DIALOG_STATUS_LABEL_ID = status;
        DIALOG_NAME_FIELD_ID = name;
        DIALOG_CONFIRM_BTN_ID = confirm;
    }
    crate::anyui_on_event(win, crate::control::EVENT_CLOSE, dialog_cancel_clicked, 0);
    if !create {
        if w >= 460 {
            build_places(win, if w >= 620 { 192 } else { 164 });
        }
        let icons = dialog_schema().read_i64("config/view_mode") == Some(1);
        let view = browser::Browser::new(win, path, icons, compact);
        if panel().is_some_and(|p| p.many()) {
            crate::anyui_datagrid_set_selection_mode(view.list, 1);
        }
        crate::anyui_on_change(view.list, dialog_list_changed, 0);
        // Enter and double-click
        crate::anyui_on_submit(view.list, dialog_list_activated, 0);
        unsafe { BROWSER = Some(view) };
        crate::anyui_on_event(win, crate::control::EVENT_KEY, dialog_key, 0);
        crate::anyui_on_event(win, crate::control::EVENT_RESIZE, dialog_resized, 0);
        show_folder();
    }
    if name != 0 && !default_name.is_empty() {
        crate::anyui_textfield_select_all(name);
    }
    focus_view();
    refresh_dialog_state(false);

    // ── Mini event loop ──────────────────────────────────────────────
    while !unsafe { DIALOG_DISMISSED } {
        let t0 = syscall::uptime_ms();
        if event_loop::run_once() == 0 {
            break;
        }
        let elapsed = syscall::uptime_ms().wrapping_sub(t0);
        if elapsed < 16 {
            syscall::sleep(16 - elapsed);
        }
    }

    // Destroy dialog window — auto-clears modal + removes all child controls
    close(win, previous_focus);
    unsafe {
        DIALOG_CARD_ID = 0;
        BROWSER = None;
    }

    unsafe { DIALOG_RESULT_LEN }
}

// ── Public API ───────────────────────────────────────────────────────

pub fn open_folder(result_buf: *mut u8, buf_len: u32) -> u32 {
    let len = run_file_dialog(DialogType::OpenFolder, &[], &[], None);
    if len == 0 {
        return 0;
    }
    let copy_len = len.min(buf_len as usize);
    if !result_buf.is_null() && copy_len > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(dialog_result_ptr(), result_buf, copy_len);
        }
    }
    copy_len as u32
}

pub fn open_file(result_buf: *mut u8, buf_len: u32) -> u32 {
    file_with_title(result_buf, buf_len, None, &[])
}

pub fn save_file(result_buf: *mut u8, buf_len: u32, default_name: &[u8]) -> u32 {
    file_with_title(result_buf, buf_len, Some(default_name), &[])
}

pub fn file_with_title(
    result_buf: *mut u8,
    buf_len: u32,
    default_name: Option<&[u8]>,
    title: &[u8],
) -> u32 {
    let len = match default_name {
        Some(name) => run_file_dialog(DialogType::SaveFile, name, title, None),
        None => run_file_dialog(DialogType::OpenFile, &[], title, None),
    };
    if len == 0 {
        return 0;
    }
    let copy_len = len.min(buf_len as usize);
    if !result_buf.is_null() && copy_len > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(dialog_result_ptr(), result_buf, copy_len);
        }
    }
    copy_len as u32
}

/// The paths the user has chosen, separated by 0x1E. Empty after "Cancel".
/// If the program offered file types, 0x1F and the number of the chosen one
/// follow.
pub fn file_panel(owner: ControlId, wishes: &str) -> String {
    let Some(p) = panel::Panel::parse(wishes).filter(|_| unsafe { DIALOG_CARD_ID } == 0) else {
        return String::new();
    };
    let kind = match (p.saves(), p.files()) {
        (true, _) => DialogType::SaveFile,
        (_, true) => DialogType::OpenFile,
        _ => DialogType::OpenFolder,
    };
    let begin = if p.folder.is_empty() { p.name.clone() } else { format!("{}/{}", p.folder.trim_end_matches('/'), p.name) };
    let title = p.title.clone();
    unsafe { PANEL = Some(p) };
    let len = run_file_dialog(kind, begin.as_bytes(), title.as_bytes(), Some(owner).filter(|id| *id != 0));
    let answered = unsafe { (*core::ptr::addr_of_mut!(PANEL)).take() }.unwrap_or_default();
    let found = answered.found;
    let mut answer = match len {
        0 => return String::new(),
        _ if !found.is_empty() => found.join("\x1E"),
        _ => String::from_utf8_lossy(unsafe { &DIALOG_RESULT[..len] }).into_owned(),
    };
    if !answered.types.list.is_empty() {
        answer.push_str(&format!("\x1F{}", answered.types.chosen + 1));
    }
    answer
}

/// Close the open file dialog without an answer.
pub fn cancel() {
    unsafe {
        if DIALOG_CARD_ID != 0 {
            DIALOG_RESULT_LEN = 0;
            DIALOG_DISMISSED = true;
        }
    }
}

pub fn create_folder(result_buf: *mut u8, buf_len: u32) -> u32 {
    let len = run_file_dialog(DialogType::CreateFolder, &[], &[], None);
    if len == 0 {
        return 0;
    }
    let copy_len = len.min(buf_len as usize);
    if !result_buf.is_null() && copy_len > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(dialog_result_ptr(), result_buf, copy_len);
        }
    }
    copy_len as u32
}
