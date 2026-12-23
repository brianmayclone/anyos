//! New, rename and delete for files and folders of the explorer.
use alloc::string::String;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

use super::input_dialog::{self, Text};
use crate::{app, logic::commands, util::path};

pub fn new_file() {
    create(t("New File"), |target| {
        let made = anyos_std::fs::write_bytes(target, b"").is_ok();
        if made {
            commands::open_file(target);
            commands::update_status();
        }
        made
    });
}

pub fn new_folder() {
    create(t("New Folder"), |target| anyos_std::fs::mkdir(target) == 0);
}

fn create(title: &'static str, make: impl Fn(&str) -> bool + 'static) {
    let Some(dir) = app().sidebar.selected_dir() else {
        return;
    };
    input_dialog::show(
        Text {
            title,
            label: t("Name"),
            value: "",
            accept: t("Create"),
        },
        move |name| {
            if let Some(target) = free_path(&dir, name) {
                if !make(&target) {
                    failed(&target);
                }
                commands::refresh_explorer();
            }
        },
    );
}

pub fn rename() {
    let Some(old) = app().sidebar.selected_path() else {
        return;
    };
    super::rename_dialog::show(path::basename(&old.clone()), move |name| {
        let Some(new) = free_path(path::parent(&old), name) else {
            return;
        };
        if anyos_std::fs::rename(&old, &new) == 0 {
            commands::path_renamed(&old, &new);
        } else {
            failed(&old);
        }
        commands::refresh_explorer();
    });
}

pub fn delete() {
    if let Some(target) = app().sidebar.selected_path() {
        ask_to_delete(target);
    }
}

pub fn ask_to_delete(target: String) {
    super::confirm_dialog::show(
        t("Delete"),
        &tf("Delete {}?", &[&path::basename(&target)]),
        t(if is_folder(&target) {
            "The folder and everything in it will be lost."
        } else {
            "The file will be lost."
        }),
        t("Delete"),
        move || {
            if remove(&target) {
                commands::path_deleted(&target);
            } else {
                failed(&target);
            }
            commands::refresh_explorer();
            crate::trigger_git_refresh();
        },
    );
}

/// The path of a new entry, if the name can be used.
fn free_path(dir: &str, name: &str) -> Option<String> {
    let status = &app().status;
    if name.is_empty() {
        return None;
    }
    if name.contains('/') || name == "." || name == ".." {
        status.set_analysis_status(t("This name cannot be used"));
        return None;
    }
    let target = path::join(dir, name);
    if path::exists(&target) {
        status.set_analysis_status(&tf("{} already exists", &[&name]));
        return None;
    }
    Some(target)
}

fn failed(target: &str) {
    app()
        .status
        .set_analysis_status(&tf("{} could not be changed", &[&path::basename(target)]));
}

/// A link to a folder counts as a file, so deleting never leaves the folder.
fn is_folder(target: &str) -> bool {
    let mut stat = [0u32; 7];
    anyos_std::fs::lstat(target, &mut stat) != u32::MAX && stat[0] == 1
}

fn remove(target: &str) -> bool {
    if is_folder(target) {
        let Ok(entries) = anyos_std::fs::read_dir(target) else {
            return false;
        };
        for entry in entries {
            if entry.name != "." && entry.name != ".." && !remove(&path::join(target, &entry.name)) {
                return false;
            }
        }
    }
    anyos_std::fs::unlink(target) != u32::MAX
}
