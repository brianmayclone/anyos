//! Unpacking a ZIP file into a new folder beside it. `unzip` does the work as
//! its own process: a damaged or huge archive can end that one, never Finder.
use super::{app, archive_name, i18n, refresh_current, refresh_with, refuse_read_only, ui};
pub use archive_name::is_archive;
use archive_name::{candidates, folder_name};
use anyos_std::{args::quoted, format, fs, process, String};

/// Opening the folder does not start a second run for the same archive.
pub struct Operation {
    child: u32,
    timer: u32,
    parent: String,
    name: String,
}

/// `parent` is the folder of the archive.
pub fn start(parent: &str, archive: &str) {
    let s = app();
    if s.unpacking.is_some() || refuse_read_only(parent) {
        return;
    }
    let Some(wanted) = folder_name(archive) else { return };
    let parent = parent.trim_end_matches('/');
    // mkdir refuses a name that is taken, so nothing that is there is changed.
    let free = candidates(wanted).find(|name| fs::lstat(&format!("{parent}/{name}"), &mut [0; 7]) != 0);
    let Some(name) = free.filter(|name| fs::mkdir(&format!("{parent}/{name}")) == 0) else {
        ui::MessageBox::show(ui::MessageBoxType::Warning, i18n::t("Could not create folder."), None);
        return;
    };
    let folder = format!("{parent}/{name}");
    let line = format!("unzip -d {} {}", quoted(&folder), quoted(&format!("{parent}/{archive}")));
    let child = process::spawn("/System/bin/unzip", &line);
    if child == u32::MAX {
        failed(&folder, archive);
        return;
    }
    s.sb_sel_label.set_text(&i18n::tf("Unpacking: {}", &[&archive]));
    s.unpacking = Some(Operation { child, timer: ui::set_timer(100, tick), parent: parent.into(), name });
}

/// Finder closes. What was begun is finished.
pub fn leave() {
    if let Some(operation) = &app().unpacking {
        process::detach(operation.child);
    }
}

fn tick() {
    let Some(operation) = &app().unpacking else { return };
    let code = process::try_waitpid(operation.child);
    if code == process::STILL_RUNNING || code == process::STOPPED {
        return;
    }
    ui::kill_timer(operation.timer);
    let Some(Operation { parent, name, .. }) = app().unpacking.take() else { return };
    if code != 0 {
        failed(&format!("{parent}/{name}"), &name);
        return;
    }
    let s = app();
    if s.cwd.trim_end_matches('/') == parent {
        refresh_with(&[name.clone()]);
    }
    s.sb_sel_label.set_text(&i18n::tf("Unpacked: {}", &[&name]));
}

/// What could be read stays. An empty folder would only be in the way.
fn failed(folder: &str, name: &str) {
    let empty = fs::read_dir(folder).is_ok_and(|mut entries| entries.all(|entry| matches!(entry.name.as_str(), "." | "..")));
    if empty {
        fs::unlink(folder);
    }
    refresh_current();
    app().sb_sel_label.set_text("");
    let text = if empty { "“{}” could not be unpacked. The file may be damaged or protected with a password." } else { "Some files in “{}” could not be unpacked." };
    ui::MessageBox::show(ui::MessageBoxType::Warning, &i18n::tf(text, &[&name]), None);
}
