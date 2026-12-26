//! Keeps text that nobody has saved yet, in case anyOS Studio or the computer
//! stops. It comes back with the project, still unsaved.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, i18n::tf, json::Value};
use libanyui_client::Widget;

use super::{assist, commands, file_manager, lsp::object};
use crate::app;
use crate::util::path;

/// Larger texts would take too long to write again and again.
const LARGE: usize = 8 << 20;

#[derive(Default)]
pub struct Rescue {
    /// Files and versions as they were kept last.
    kept: Vec<(String, u32)>,
}

fn folder() -> Option<String> {
    let mut buf = [0u8; 256];
    let n = anyos_std::env::get("HOME", &mut buf) as usize;
    // That of the administrator is "/".
    let home = core::str::from_utf8(buf.get(..n)?).ok().filter(|h| h.starts_with('/'))?.trim_end_matches('/');
    Some(format!("{home}/.config/anycode/unsaved"))
}

/// Every project has its own file, and texts without a project share one.
fn file() -> Option<String> {
    let root = app().current_project.as_ref().map_or("", |p| p.root.as_str());
    let name = root.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    Some(format!("{}/{name:016x}.json", folder()?))
}

/// Called again and again. Writes only after a change.
pub fn follow() {
    let s = app();
    let open = s.file_mgr.files.iter().enumerate();
    let unsaved: Vec<(usize, String, u32)> =
        open.filter(|(i, f)| f.modified && s.editor_view.is_text_editor(*i)).map(|(i, f)| (i, f.path.clone(), f.version)).collect();
    if unsaved.iter().map(|u| (&u.1, u.2)).eq(s.rescue.kept.iter().map(|k| (&k.0, k.1))) {
        return;
    }
    if unsaved.is_empty() {
        return clear();
    }
    let mut files = Vec::new();
    for (index, name, _) in &unsaved {
        let Some(text) = assist::editor_text(*index).filter(|t| t.len() < LARGE) else { continue };
        let known = &s.file_mgr.files[*index];
        let (size, time) = known.stamp.unwrap_or_default();
        files.push(object(&[
            ("path", name.as_str().into()),
            ("untitled", Value::Bool(known.is_untitled)),
            ("size", size.into()),
            ("time", time.into()),
            ("text", text.as_str().into()),
        ]));
    }
    let all = object(&[("owner", anyos_std::process::getpid().into()), ("files", Value::Array(files))]);
    // Nothing is lost if writing it fails, only not kept.
    if write(&all.to_json_string()) {
        app().rescue.kept = unsaved.into_iter().map(|u| (u.1, u.2)).collect();
    }
}

fn write(text: &str) -> bool {
    let (Some(folder), Some(file)) = (folder(), file()) else { return false };
    let mut place = String::new();
    for part in folder.split('/').filter(|p| !p.is_empty()) {
        place = format!("{place}/{part}");
        if !path::exists(&place) {
            fs::mkdir(&place);
        }
    }
    // The old one stays until the new one is complete.
    let new = format!("{file}.new");
    if !file_manager::write_file(&new, text.as_bytes()) {
        return false;
    }
    fs::chmod_unix(&new, 0o600);
    fs::unlink(&file);
    fs::rename(&new, &file) == 0
}

/// Everything is saved, or the user does not want it.
pub fn clear() {
    app().rescue.kept.clear();
    if let Some(file) = file() {
        for name in [format!("{file}.new"), file] {
            if path::exists(&name) {
                fs::unlink(&name);
            }
        }
    }
}

/// Another window of anyOS Studio still has these texts.
fn in_use(owner: u32) -> bool {
    owner != anyos_std::process::getpid() && anyos_std::sys::threads().is_some_and(|all| {
        // Number and name, see `ps`.
        all.chunks_exact(anyos_std::sys::THREAD_RECORD).any(|t| t[..4] == owner.to_le_bytes() && t[8..32].windows(6).any(|w| w == b"Studio"))
    })
}

/// Opens what was kept of this project.
pub fn restore() {
    let Some(file) = file() else { return };
    let read = |name: &str| Value::parse(&String::from_utf8(file_manager::read_file(name)?).ok()?).ok();
    let Some(all) = read(&file).or_else(|| read(&format!("{file}.new"))) else { return };
    if all["owner"].as_i64().is_some_and(|owner| in_use(owner as u32)) {
        return;
    }
    let mut back = 0usize;
    let mut other = None;
    for one in all["files"].as_array().into_iter().flatten() {
        let (Some(name), Some(text)) = (one["path"].as_str(), one["text"].as_str()) else { continue };
        let there = one["untitled"].as_bool() != Some(true) && path::exists(name);
        if there {
            commands::open_file(name);
        } else {
            commands::new_text_file();
        }
        let s = app();
        let index = s.file_mgr.active;
        if there && s.file_mgr.find_open(name) != Some(index) {
            continue;
        }
        let Some(editor) = s.editor_view.editor_widget(index) else { continue };
        let old = editor.text_bytes().unwrap_or_default();
        let last = old.rsplit(|b| *b == b'\n').next().map_or(0, <[u8]>::len) as u32;
        // Undo leads back to what is on the disk.
        editor.replace_range((0, 0), (editor.line_count().saturating_sub(1), last), text);
        editor.set_cursor(0, 0);
        crate::ui::events::text_edited(editor.id());
        back += 1;
        let stamp = (one["size"].as_i64().unwrap_or(0) as u32, one["time"].as_i64().unwrap_or(0) as u32);
        if there && file_manager::stamp(name) != Some(stamp) {
            other = Some(String::from(path::basename(name)));
        }
    }
    // From now on it is this window that keeps them.
    follow();
    if back > 0 {
        let text = match other {
            Some(name) => tf("Your unsaved changes are back. {} was also changed on the disk meanwhile, compare before you save.", &[&name]),
            None => tf("Your unsaved changes in {} files are back.", &[&back]),
        };
        crate::ui::notice::show("", crate::ui::notice::Level::Info, anyos_std::i18n::t("Unsaved Changes"), &text, &[], |_| {});
    }
}
