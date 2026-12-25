//! Certificate authorities that the user adds, for example that of a company.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{process, i18n::{self, t, tf}, timezone};
use libanyui_client as ui;
use libkeyring::Keyring;
use ui::Widget;

use super::{note, nothing, once};
use crate::layout;

struct Authority {
    name: String,
    from: i64,
    to: i64,
    der: Vec<u8>,
}

fn parse(file: &[u8]) -> Option<Authority> {
    let found = libtls::authority(file)?;
    Some(Authority {
        name: found.name,
        from: found.from as i64,
        to: found.to as i64,
        der: found.der,
    })
}

#[derive(Clone, Copy)]
struct View {
    list: ui::View,
    add: ui::Button,
    status: ui::Label,
}

/// Whether Settings was started to open this file.
pub fn is_certificate(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| ["crt", "cer", "pem", "der"].iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

/// `file` was opened in Finder. The dialog still asks the user.
pub fn build(panel: &ui::View, file: Option<&str>) {
    layout::section_title(panel, t("Your own authorities"));
    let list = part(panel);

    let actions = ui::View::new();
    actions.set_dock(ui::DOCK_TOP);
    actions.set_size(500, 32);
    actions.set_margin(24, 4, 24, 4);
    let add = ui::Button::new(t("Add from file…"));
    add.set_dock(ui::DOCK_RIGHT);
    add.set_size(180, 32);
    actions.add(&add);
    panel.add(&actions);
    let status = note(panel, t("For example the authority of your company or your home network."));

    let view = View { list, add, status };
    fill(view);
    if let Some(file) = file {
        open(view, file);
    }
    add.on_click(move |_| {
        if let Some(path) = ui::FileDialog::open_file() {
            open(view, &path);
        }
    });
}

fn part(panel: &ui::View) -> ui::View {
    let part = ui::View::new();
    part.set_dock(ui::DOCK_TOP);
    part.set_auto_size(true);
    panel.add(&part);
    part
}

/// Only the dialog of the system can add an authority. It reads the file and
/// asks the user.
fn open(view: View, path: &str) {
    let tid = process::spawn("/System/certdialog", &format!("authority\x1F{path}"));
    if tid == 0 || tid == u32::MAX {
        view.status.set_text(t("Could not save your preference."));
        return;
    }
    view.add.set_enabled(false);
    wait(view, tid);
}

fn wait(view: View, tid: u32) {
    once(150, move || {
        let code = process::try_waitpid(tid);
        if code == process::STILL_RUNNING {
            return wait(view, tid);
        }
        view.add.set_enabled(true);
        view.status.set_text(t(match code {
            0 => "The authority is trusted now.",
            1 => "Nothing was changed.",
            _ => "This file does not contain the certificate of an authority.",
        }));
        if code == 0 {
            fill(view);
        }
    });
}

fn validity(authority: &Authority) -> String {
    let day = |at: i64| i18n::date(&timezone::local(at));
    tf("{} to {}", &[&day(authority.from), &day(authority.to)])
}

fn fill(view: View) {
    view.list.clear();
    let known = Keyring::connect().and_then(|mut keyring| keyring.authorities());
    let Ok(known) = known else {
        nothing(&view.list, t("The keyring is not available."));
        return;
    };
    let entries: Vec<Authority> = known.iter().filter_map(|der| parse(der)).collect();
    if entries.is_empty() {
        nothing(&view.list, t("You have not added any."));
        return;
    }
    let card = layout::build_auto_card(&view.list);
    for (index, entry) in entries.into_iter().enumerate() {
        if index > 0 {
            layout::build_separator(&card);
        }
        let detail = validity(&entry);
        let der = entry.der;
        super::removable_row(&card, &entry.name, &detail, move || {
            let done = Keyring::connect().and_then(|mut keyring| keyring.remove_authority(&der)).is_ok();
            if done {
                once(1, move || {
                    view.status.set_text(t("The authority is no longer trusted."));
                    fill(view);
                });
            }
            done
        });
    }
}
