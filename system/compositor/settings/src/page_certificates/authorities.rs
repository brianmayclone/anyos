//! Certificate authorities that the user adds, for example that of a company.
use alloc::{string::String, vec::Vec};
use anyos_std::{fs, i18n::{self, t, tf}, timezone};
use libanyui_client as ui;
use libkeyring::Keyring;
use ui::Widget;

use super::{note, once};
use crate::layout;

struct Authority {
    name: String,
    sha256: String,
    from: i64,
    to: i64,
    der: Vec<u8>,
}

fn parse(file: &[u8]) -> Option<Authority> {
    let found = libtls::authority(file)?;
    Some(Authority {
        name: found.name,
        sha256: found.sha256,
        from: found.from as i64,
        to: found.to as i64,
        der: found.der,
    })
}

/// A certificate has a few kilobytes. Larger files are something else.
const MAX_FILE: u32 = 64 * 1024;

#[derive(Clone, Copy)]
struct View {
    /// The certificate that waits for a decision.
    offer: ui::View,
    list: ui::View,
    actions: ui::View,
    status: ui::Label,
}

/// Whether Settings was started to open this file.
pub fn is_certificate(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| ["crt", "cer", "pem", "der"].iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

/// `file` was opened in Finder. The user still has to agree.
pub fn build(panel: &ui::View, file: Option<&str>) {
    layout::section_title(panel, t("Your own authorities"));
    let offer = part(panel);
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

    offer.set_visible(false);
    let view = View { offer, list, actions, status };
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

fn read(path: &str) -> Option<Authority> {
    let mut stat = [0u32; 7];
    if fs::stat(path, &mut stat) != 0 || stat[1] > MAX_FILE {
        return None;
    }
    parse(&fs::read_to_vec(path).ok()?)
}

/// Show who the authority is before anything changes.
fn open(view: View, path: &str) {
    view.offer.clear();
    show_rest(view, true);
    let Some(authority) = read(path) else {
        view.status.set_text(t("This file does not contain the certificate of an authority."));
        return;
    };
    // Only the question counts now, so everything else steps back.
    show_rest(view, false);
    let question = note(&view.offer, &tf("Trust “{}”?", &[&authority.name]));
    question.set_font(1);
    question.set_font_size(14);
    question.set_size(500, 24);
    question.set_margin(26, 2, 24, 0);
    question.set_text_color(layout::text());
    note(&view.offer, t("Whoever owns this authority can confirm any server to you. Add it only if you know where the file comes from."));
    let card = layout::build_auto_card(&view.offer);
    layout::build_info_row(&card, t("Valid"), &validity(&authority), true);
    let print = authority.sha256.to_ascii_uppercase();
    let (first, second) = print.split_at(print.len() / 2);
    layout::build_separator(&card);
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(552, 62);
    row.set_margin(20, 0, 20, 0);
    for (text, x, y, color) in [
        (t("Fingerprint (SHA-256)"), 0, 12, layout::text()),
        (first, 196, 12, layout::text_dim()),
        (second, 196, 32, layout::text_dim()),
    ] {
        let label = ui::Label::new(text);
        label.set_position(x, y);
        label.set_size(if x == 0 { 192 } else { 400 }, 20);
        label.set_font_size(13);
        label.set_text_color(color);
        row.add(&label);
    }
    card.add(&row);

    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(500, 32);
    row.set_margin(24, 4, 24, 12);
    let cancel = ui::Button::new(t("Cancel"));
    let trust = ui::Button::new(t("Trust this authority"));
    for (button, width) in [(&cancel, 110), (&trust, 240)] {
        button.set_dock(ui::DOCK_RIGHT);
        button.set_size(width, 32);
        button.set_margin(8, 0, 0, 0);
        row.add(button);
    }
    ui::form::primary(&cancel);
    view.offer.add(&row);

    // The buttons go away with the offer, so not within their click.
    cancel.on_click(move |_| once(1, move || close(view, "Nothing was changed.")));
    let der = authority.der;
    trust.on_click(move |_| {
        let done = Keyring::connect().and_then(|mut keyring| keyring.add_authority(&der)).is_ok();
        once(1, move || {
            close(view, if done { "The authority is trusted now." } else { "Could not save your preference." });
            fill(view);
        });
    });
}

fn show_rest(view: View, on: bool) {
    // An empty part would keep the height it had.
    view.offer.set_visible(!on);
    view.list.set_visible(on);
    view.actions.set_visible(on);
    view.status.set_visible(on);
}

fn close(view: View, text: &'static str) {
    view.offer.clear();
    show_rest(view, true);
    view.status.set_text(t(text));
}

fn validity(authority: &Authority) -> String {
    let day = |at: i64| i18n::date(&timezone::local(at));
    tf("{} to {}", &[&day(authority.from), &day(authority.to)])
}

fn fill(view: View) {
    view.list.clear();
    let known = Keyring::connect().and_then(|mut keyring| keyring.authorities());
    let Ok(known) = known else {
        note(&view.list, t("The keyring is not available."));
        return;
    };
    let entries: Vec<Authority> = known.iter().filter_map(|der| parse(der)).collect();
    if entries.is_empty() {
        note(&view.list, t("You have not added any."));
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
