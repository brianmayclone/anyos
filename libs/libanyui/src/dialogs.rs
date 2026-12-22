//! macOS-style file/folder dialogs — OpenFolder, OpenFile, SaveFile, CreateFolder.
//!
//! Each dialog is a standalone compositor window that is set modal to the
//! calling window. Uses the same blocking mini event loop as MessageBox.

pub(crate) mod layout;

use crate::control::{Control, ControlId, ControlKind, DockStyle, EVENT_DOUBLE_CLICK};
use crate::controls;
use crate::{event_loop, state, syscall};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use libconf_schema::{default_string, manifest, RegistryScope, ServiceSchema};

// ── Dialog state (module-level statics) ──────────────────────────────

static mut DIALOG_DISMISSED: bool = false;

/// Only dismiss the active native file picker, never its owner.
pub(crate) fn cancel_file_dialog(win_id: u32) -> bool {
    unsafe {
        if win_id == 0 || DIALOG_CARD_ID != win_id {
            return false;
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

/// Sorted folders form a prefix of the list, including the parent shortcut.
/// Use its length rather than allocating a second copy of every entry type.
static mut DIALOG_FIRST_FILE: usize = 0;
static mut DIALOG_READ_FAILED: bool = false;

#[inline(always)]
unsafe fn dialog_result_ptr() -> *const u8 {
    core::ptr::addr_of!(DIALOG_RESULT).cast::<u8>()
}

/// IDs of controls used by the dialog (so callbacks can find them).
static mut DIALOG_TREE_ID: ControlId = 0;
static mut DIALOG_CARD_ID: ControlId = 0;
static mut DIALOG_UP_BTN_ID: ControlId = 0;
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
const STATIC_PLACE_COUNT: usize = 6;
const RECENT_PLACE_COUNT: usize = 4;
const PLACE_COUNT: usize = STATIC_PLACE_COUNT + RECENT_PLACE_COUNT;

const PLACE_LABELS: [&str; STATIC_PLACE_COUNT] = [
    "Working folder",
    "Computer",
    "Home",
    "Desktop",
    "Documents",
    "Applications",
];

// These paths belong to the authenticated user. Never assume a /Users/name
// layout or derive a save directory from the application bundle.
static mut USER_DIRS: [[u8; 257]; 3] = [[0; 257]; 3];
static mut USER_DIR_LENS: [usize; 3] = [0; 3];

const FILE_DIALOG_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] =
    &[default_string("config/recent_places", "")];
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
pub(crate) fn tr(key: &'static str) -> &'static [u8] {
    static LOADED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !LOADED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        anyos_std::i18n::init();
    }
    anyos_std::i18n::t(key).as_bytes()
}

// ── Path helpers ─────────────────────────────────────────────────────

fn status_error(message: &[u8]) {
    set_control_text(
        unsafe { DIALOG_STATUS_LABEL_ID },
        message,
        Some(crate::theme::colors().destructive),
    );
}

fn child_path(name: &[u8], out: &mut [u8; 257]) -> Option<usize> {
    let dir = unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] };
    let len = layout::join_path(dir, name, out);
    if len.is_none() {
        status_error(tr("Invalid or too long path"));
    }
    len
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

fn copy_path_to_dialog(path: &[u8]) {
    let len = path.len().min(256);
    unsafe {
        DIALOG_CURRENT_DIR[..len].copy_from_slice(&path[..len]);
        DIALOG_CURRENT_DIR[len] = 0;
        DIALOG_CURRENT_DIR_LEN = len;
    }
}

fn init_dialog_dir() {
    use anyos_std::{fs, process};
    let mut buf = [0u8; 256];
    let len = process::gethomedir(process::getuid(), &mut buf) as usize;
    let home = buf
        .get(..len)
        .and_then(|bytes| core::str::from_utf8(bytes).ok())
        .filter(|s| s.starts_with('/'))
        .unwrap_or("/");
    let base = home.trim_end_matches('/');
    let paths = [
        String::from(home),
        format!("{}/Desktop", base),
        format!("{}/Documents", base),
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

fn place_path(index: usize) -> &'static [u8] {
    if index < STATIC_PLACE_COUNT {
        if index == PLACE_CURRENT {
            unsafe { &DIALOG_INITIAL_DIR[..DIALOG_INITIAL_DIR_LEN] }
        } else {
            match index {
                1 => b"/",
                2..=4 => unsafe { &USER_DIRS[index - 2][..USER_DIR_LENS[index - 2]] },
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

fn current_selection_name() -> Option<Vec<u8>> {
    let raw = get_selected_node_text()?;
    if raw == b".." {
        return None;
    }
    Some(raw)
}

fn sync_dialog_labels() {
    let tc = crate::theme::colors();
    let path_label_id = unsafe { DIALOG_PATH_LABEL_ID };
    let status_label_id = unsafe { DIALOG_STATUS_LABEL_ID };
    let current_dir = unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] };
    set_control_text(path_label_id, current_dir, Some(tc.text));
    set_control_disabled(unsafe { DIALOG_UP_BTN_ID }, current_dir == b"/");

    if unsafe { DIALOG_MODE } == 3 {
        set_control_text(status_label_id, b"", None);
        return;
    }
    if unsafe { DIALOG_READ_FAILED } {
        status_error(tr("Cannot read folder"));
        sync_place_buttons();
        return;
    }
    let dirs = unsafe { DIALOG_DIR_COUNT };
    let files = unsafe { DIALOG_FILE_COUNT };
    let count = |n: usize, one: &'static str, many: &'static str| {
        let template = core::str::from_utf8(tr(if n == 1 { one } else { many })).unwrap_or("{}");
        template.replace("{}", &format!("{}", n))
    };
    let mut status = count(dirs, "{} folder", "{} folders");
    if unsafe { DIALOG_SHOW_FILES } {
        status.push_str(", ");
        status.push_str(&count(files, "{} file", "{} files"));
    }
    set_control_text(status_label_id, status.as_bytes(), Some(tc.text_secondary));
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
    if let Some(sel_idx) = get_selected_index() {
        let is_dir = unsafe { sel_idx < DIALOG_FIRST_FILE };
        if is_dir {
            return;
        }
    }
    if let Some(name) = current_selection_name() {
        let st = state();
        if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == name_field_id) {
            ctrl.set_text(&name);
        }
    }
}

fn sync_confirm_button() {
    let confirm_btn_id = unsafe { DIALOG_CONFIRM_BTN_ID };
    if confirm_btn_id == 0 {
        return;
    }

    let disabled = match unsafe { DIALOG_MODE } {
        1 => get_selected_index().is_none(),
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
            (show_files || entry.is_dir()) && !matches!(entry.name.as_str(), "" | "." | "..")
        })
        .collect();
    entries.sort_unstable_by(|a, b| {
        b.is_dir()
            .cmp(&a.is_dir())
            .then_with(|| a.name.cmp(&b.name))
    });
    Some(entries)
}

// ── Populate tree with directory contents ────────────────────────────

fn populate_file_list(show_files: bool) {
    let st = state();
    let tree_id = unsafe { DIALOG_TREE_ID };

    let Some(tv) = st
        .controls
        .iter_mut()
        .find(|c| c.id() == tree_id)
        .and_then(as_tree_view_mut)
    else {
        return;
    };
    tv.clear();
    let dir_path = unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] };
    let tc = crate::theme::colors();
    let size = crate::theme::scale(18) as u16;
    let folder: Rc<[u32]> = symbol("folder", tc.accent, 18).into();
    let file: Rc<[u32]> = symbol("file-text", tc.text_secondary, 18).into();
    if dir_path != b"/" {
        let idx = tv.add_node(None, b"..");
        tv.set_node_icon(idx, &symbol("arrow-up", tc.text_secondary, 18), size, size);
    }

    let mut num_dirs = 0;
    let mut num_files = 0;
    let entries = list_directory(dir_path, show_files);
    unsafe {
        DIALOG_READ_FAILED = entries.is_none();
    }
    for entry in entries.unwrap_or_default() {
        let idx = tv.add_node(None, entry.name.as_bytes());
        if entry.is_dir() {
            tv.set_shared_icon(idx, folder.clone(), size, size);
            tv.set_node_style(idx, 1);
            num_dirs += 1;
        } else {
            tv.set_shared_icon(idx, file.clone(), size, size);
            num_files += 1;
        }
    }
    unsafe {
        DIALOG_FIRST_FILE = num_dirs + usize::from(dir_path != b"/");
        DIALOG_DIR_COUNT = num_dirs;
        DIALOG_FILE_COUNT = num_files;
    }
}

fn as_tree_view_mut(
    ctrl: &mut alloc::boxed::Box<dyn Control>,
) -> Option<&mut controls::tree_view::TreeView> {
    crate::control::cast_mut(ctrl, ControlKind::TreeView)
}

fn as_tree_view_ref(
    ctrl: &alloc::boxed::Box<dyn Control>,
) -> Option<&controls::tree_view::TreeView> {
    crate::control::cast_ref(ctrl, ControlKind::TreeView)
}

// ── Get selected node's name from tree ───────────────────────────────

fn get_selected_node_text() -> Option<Vec<u8>> {
    let st = state();
    let tree_id = unsafe { DIALOG_TREE_ID };
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == tree_id) {
        if let Some(tv) = as_tree_view_ref(ctrl) {
            if let Some(sel) = tv.selected() {
                let text = tv.node_text(sel);
                if !text.is_empty() {
                    return Some(text.to_vec());
                }
            }
        }
    }
    None
}

fn get_selected_index() -> Option<usize> {
    let st = state();
    let tree_id = unsafe { DIALOG_TREE_ID };
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == tree_id) {
        if let Some(tv) = as_tree_view_ref(ctrl) {
            return tv.selected();
        }
    }
    None
}

// ── Navigate into a directory ────────────────────────────────────────

fn navigate_to(name: &[u8]) {
    if name == b".." {
        // Go to parent
        let mut parent = [0u8; 257];
        let parent_len =
            unsafe { path_parent(&DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN], &mut parent) };
        unsafe {
            DIALOG_CURRENT_DIR[..parent_len].copy_from_slice(&parent[..parent_len]);
            DIALOG_CURRENT_DIR_LEN = parent_len;
        }
    } else {
        // Go into subdirectory
        let mut joined = [0u8; 257];
        let Some(len) = child_path(name, &mut joined) else {
            return;
        };
        copy_path_to_dialog(&joined[..len]);
    }
    let show_files = unsafe { DIALOG_SHOW_FILES };
    populate_file_list(show_files);
    refresh_dialog_state(false);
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

extern "C" fn dialog_confirm_clicked(id: u32, _event_type: u32, mode: u64) {
    let mut full = [0u8; 257];
    if mode == 0 || mode == 1 || (mode == 2 && id == unsafe { DIALOG_TREE_ID }) {
        let Some(name) = get_selected_node_text() else {
            if mode == 0 {
                finish_dialog(
                    unsafe { &DIALOG_CURRENT_DIR[..DIALOG_CURRENT_DIR_LEN] },
                    true,
                );
            }
            return;
        };
        let directory = get_selected_index().is_some_and(|i| unsafe { i < DIALOG_FIRST_FILE });
        if name == b".." || (mode != 0 && directory) {
            navigate_to(&name);
            return;
        }
        if let Some(len) = child_path(&name, &mut full) {
            finish_dialog(&full[..len], directory);
        }
        return;
    }

    let field = unsafe { DIALOG_NAME_FIELD_ID };
    let Some(ctrl) = state().controls.iter().find(|c| c.id() == field) else {
        return;
    };
    let name = ctrl.text();
    if name.is_empty() {
        return;
    }
    let Some(len) = child_path(name, &mut full) else {
        return;
    };
    let create = mode == 3;
    if create && (syscall::mkdir(&full[..=len]) as i32) < 0 {
        status_error(tr("Could not create folder"));
        return;
    }
    finish_dialog(&full[..len], create);
}

extern "C" fn dialog_up_clicked(_id: u32, _event_type: u32, _userdata: u64) {
    navigate_to(b"..");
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
    copy_path_to_dialog(path);
    populate_file_list(unsafe { DIALOG_SHOW_FILES });
    refresh_dialog_state(false);
}

extern "C" fn dialog_tree_double_click(_id: u32, _event_type: u32, _userdata: u64) {
    if let Some(sel_idx) = get_selected_index() {
        let is_dir = unsafe { sel_idx < DIALOG_FIRST_FILE };
        if let Some(raw_name) = get_selected_node_text() {
            if raw_name == b".." {
                navigate_to(b"..");
                return;
            }
            let name = &raw_name;
            if is_dir {
                navigate_to(name);
            } else {
                // Double-click on file in open_file mode → select it
                if unsafe { DIALOG_SHOW_FILES } {
                    dialog_confirm_clicked(_id, _event_type, 1);
                }
            }
        }
    }
}

extern "C" fn dialog_tree_changed(_id: u32, _event_type: u32, _userdata: u64) {
    refresh_dialog_state(true);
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
    let size = crate::theme::scale(logical_size);
    let mut pixels = vec![0; (size * size) as usize];
    if libimage_client::iconpack_render_cached(name, false, size, color, &mut pixels).is_err() {
        pixels.clear();
    }
    pixels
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
        "apps",
    ];
    let mut ids = [0; PLACE_COUNT];
    let mut recent_heading = false;
    for (index, id) in ids.iter_mut().enumerate() {
        let path = place_path(index);
        let recent = index >= STATIC_PLACE_COUNT;
        if path.is_empty() || (0..index).any(|i| place_path(i) == path) {
            continue;
        }
        if index == 0 || (recent && !recent_heading) {
            let title: &[u8] = if recent { tr("Recent") } else { tr("Locations") };
            let heading = child(list, ControlKind::Label, DockStyle::Top, 24, title);
            anyui_set_margin(heading, 18, 14, 8, 0);
            crate::anyui_set_text_color(heading, tc.text_secondary);
            crate::anyui_set_font(heading, 1);
            crate::anyui_set_font_size(heading, 12);
            recent_heading = recent;
        }
        let label = if recent {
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
                    icons.get(index).copied().unwrap_or("history"),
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

fn run_file_dialog(dialog_type: DialogType, default_name: &[u8], custom_title: &[u8]) -> usize {
    use crate::{anyui_set_color, anyui_set_margin, anyui_set_padding};
    // A timer can request another picker while a nested UI loop is active.
    // Keep the first picker's result and controls intact.
    if unsafe { DIALOG_CARD_ID } != 0 {
        return 0;
    }
    let previous_focus = state().focused;
    let owner = state().windows.last().copied();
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
    load_recent_places();
    unsafe {
        DIALOG_RESULT_LEN = 0;
        DIALOG_DISMISSED = false;
        DIALOG_MODE = mode;
        DIALOG_SHOW_FILES = show_files;
        DIALOG_DIR_COUNT = 0;
        DIALOG_FILE_COUNT = 0;
        DIALOG_PLACE_BUTTON_IDS = [0; PLACE_COUNT];
        DIALOG_CARD_ID = win;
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
    anyui_set_padding(header, 16, inset, 16, inset);
    let up = if !create {
        let id = child(header, ControlKind::Button, DockStyle::Left, 56, tr("Up"));
        anyui_set_margin(id, 0, 0, 14, 0);
        crate::anyui_on_click(id, dialog_up_clicked, 0);
        id
    } else {
        let id = child(header, ControlKind::Label, DockStyle::Left, 82, tr("Location"));
        anyui_set_padding(id, 0, 8, 0, 0);
        crate::anyui_set_text_color(id, tc.text_secondary);
        0
    };
    let path = child(header, ControlKind::Label, DockStyle::Fill, 0, &[]);
    anyui_set_padding(path, 0, 8, 0, 0);
    crate::anyui_set_font(path, 1);
    crate::anyui_set_font_size(path, 13);

    let (pad, row_h, gap, action_h) = if compact {
        (2, 28, 4, 28)
    } else {
        (12, 34, 12, 32)
    };
    let footer_h = 2 * pad + 2 + action_h + if create || save { row_h + gap } else { 0 };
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
    let confirm = child(footer, ControlKind::Button, DockStyle::Right, 94, action);
    anyui_set_color(confirm, tc.accent);
    crate::anyui_on_click(confirm, dialog_confirm_clicked, mode);
    let cancel = child(footer, ControlKind::Button, DockStyle::Right, 86, tr("Cancel"));
    anyui_set_margin(cancel, 0, 0, 10, 0);
    crate::anyui_on_click(cancel, dialog_cancel_clicked, 0);
    let status = child(footer, ControlKind::Label, DockStyle::Fill, 0, &[]);
    anyui_set_padding(status, 0, 9, 8, 0);
    crate::anyui_set_font_size(status, 12);

    let tree = if !create {
        if w >= 460 {
            build_places(win, if w >= 620 { 192 } else { 164 });
        }
        let id = child(win, ControlKind::TreeView, DockStyle::Fill, 0, &[]);
        if let Some(tv) = state()
            .controls
            .iter_mut()
            .find(|c| c.id() == id)
            .and_then(as_tree_view_mut)
        {
            tv.row_height = if compact { 26 } else { 30 };
            tv.indent_width = 0;
            tv.icon_size = 18;
            tv.base.style.radius = 6;
            tv.base.style.active_bg = controls::chrome::blend(tc.card_bg, tc.accent, 52);
            tv.base.style.active_text = tc.text;
        }
        crate::anyui_on_event(id, EVENT_DOUBLE_CLICK, dialog_tree_double_click, 0);
        crate::anyui_on_change(id, dialog_tree_changed, 0);
        crate::anyui_on_submit(id, dialog_confirm_clicked, mode);
        id
    } else {
        0
    };

    unsafe {
        DIALOG_TREE_ID = tree;
        DIALOG_PATH_LABEL_ID = path;
        DIALOG_UP_BTN_ID = up;
        DIALOG_STATUS_LABEL_ID = status;
        DIALOG_NAME_FIELD_ID = name;
        DIALOG_CONFIRM_BTN_ID = confirm;
    }
    crate::anyui_on_event(win, crate::control::EVENT_CLOSE, dialog_cancel_clicked, 0);
    if tree != 0 {
        populate_file_list(show_files);
    }
    if name != 0 {
        if !default_name.is_empty() {
            crate::anyui_textfield_select_all(name);
        }
        crate::anyui_set_focus(name);
    } else {
        crate::anyui_set_focus(tree);
    }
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
    }

    unsafe { DIALOG_RESULT_LEN }
}

// ── Public API ───────────────────────────────────────────────────────

pub fn open_folder(result_buf: *mut u8, buf_len: u32) -> u32 {
    let len = run_file_dialog(DialogType::OpenFolder, &[], &[]);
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
        Some(name) => run_file_dialog(DialogType::SaveFile, name, title),
        None => run_file_dialog(DialogType::OpenFile, &[], title),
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

pub fn create_folder(result_buf: *mut u8, buf_len: u32) -> u32 {
    let len = run_file_dialog(DialogType::CreateFolder, &[], &[]);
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
