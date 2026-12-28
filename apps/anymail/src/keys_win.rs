// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! "Keys and certificates": own S/MIME identities and OpenPGP keys, contact
//! certificates and trusted certificate authorities.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::format;
use core::cell::RefCell;

use libanyui_client as anyui;
use libanyui_client::Widget;

use crate::secure::{self, Kind};
use crate::ui::style::{Kind as PillKind, Pill};

fn t(s: &str) -> &str {
    anyos_std::i18n::t(s)
}

fn alert(text: &str) {
    anyui::MessageBox::show(anyui::MessageBoxType::Warning, text, Some("OK"));
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::SmimeIdentity => t("My S/MIME identity"),
        Kind::PgpIdentity => t("My OpenPGP key"),
        Kind::SmimeContact => t("S/MIME certificate"),
        Kind::PgpContact => t("OpenPGP public key"),
        Kind::TrustedCa => t("Trusted authority"),
    }
}

fn fill(grid: &anyui::DataGrid, ids: &Rc<RefCell<Vec<String>>>) {
    let list = secure::entries();
    grid.set_row_count(list.len() as u32);
    let mut v = Vec::new();
    for (r, e) in list.iter().enumerate() {
        grid.set_cell(r as u32, 0, kind_name(e.kind));
        grid.set_cell(r as u32, 1, &e.label.replace(['\n', '\r'], " "));
        grid.set_cell(r as u32, 2, &e.emails.join(", "));
        v.push(e.id.clone());
    }
    *ids.borrow_mut() = v;
}

/// Small modal dialog asking for a password / passphrase.
fn ask_password(title: &str, prompt: &str, mut done: impl FnMut(String) + 'static) {
    let colors = crate::tc();
    let win = anyui::Window::new(title, -1, -1, 420, 170);
    win.set_color(colors.window_bg);
    win.set_modal(&crate::app().win);
    let v = anyui::View::new();
    v.set_dock(anyui::DOCK_FILL);
    v.set_color(colors.window_bg);
    win.add(&v);
    let l = anyui::Label::new(prompt);
    l.set_position(16, 14);
    l.set_size(388, 40);
    l.set_text_color(colors.text);
    v.add(&l);
    let field = anyui::TextField::new();
    field.set_position(16, 58);
    field.set_size(388, 28);
    field.set_password_mode(true);
    v.add(&field);
    let ok = Pill::new(&v, 190, 102, 104, 32, "OK", PillKind::Primary);
    let cancel = Pill::new(&v, 302, 102, 102, 32, t("Cancel"), PillKind::Secondary);
    ok.on_click(move |_| {
        let pw = crate::get_field_text(&field);
        win.destroy();
        done(pw);
    });
    cancel.on_click(move |_| win.destroy());
    win.on_close(|_| {});
}

fn import_file(path: &str, as_ca: bool, refresh: impl Fn() + Clone + 'static) {
    let data = match anyos_std::fs::read_to_vec(path) {
        Ok(d) => d,
        Err(_) => return alert(&format!("{}: {}", t("Cannot read file"), path)),
    };
    let text = core::str::from_utf8(&data).unwrap_or("");
    let finish = move |r: Result<String, String>| match r {
        Ok(_) => {
            secure::clear_cache();
            refresh();
        }
        Err(e) => alert(&e),
    };
    if text.contains("-----BEGIN PGP PRIVATE KEY BLOCK-----") || (!text.contains("-----BEGIN") && is_pgp_secret(&data)) {
        ask_password(t("OpenPGP key"), t("Passphrase of the secret key (empty if none):"), move |pw| {
            finish(secure::import_pgp_identity(&data, &pw));
        });
    } else if text.contains("-----BEGIN PGP PUBLIC KEY BLOCK-----") || (!text.contains("-----BEGIN") && is_pgp_public(&data)) {
        finish(secure::import_pgp_contact(&data).map(|n| format!("{}", n)));
    } else if text.contains("PRIVATE KEY-----") || !text.contains("-----BEGIN") && !looks_like_cert(&data) {
        ask_password(t("S/MIME identity"), t("Password of the file (empty if none):"), move |pw| {
            finish(secure::import_smime_identity(&data, &pw));
        });
    } else {
        finish(secure::import_smime_contact(&data, as_ca).map(|n| format!("{}", n)));
    }
}

fn is_pgp_secret(d: &[u8]) -> bool {
    matches!(d.first(), Some(0x95) | Some(0x94) | Some(0xc5))
}

fn is_pgp_public(d: &[u8]) -> bool {
    matches!(d.first(), Some(0x99) | Some(0xc6) | Some(0x98))
}

/// DER certificates start with SEQUENCE; PKCS#12 does too, but its second
/// element is an INTEGER (version 3) instead of a SEQUENCE.
fn looks_like_cert(d: &[u8]) -> bool {
    libmailcrypt::x509::Cert::parse(d).is_some()
}

pub(crate) fn open() {
    let colors = crate::tc();
    let win = anyui::Window::new(t("Keys and certificates"), -1, -1, 760, 460);
    win.set_color(colors.window_bg);
    let v = anyui::View::new();
    v.set_dock(anyui::DOCK_FILL);
    v.set_color(colors.window_bg);
    win.add(&v);
    let grid = anyui::DataGrid::new(728, 310);
    grid.set_position(16, 16);
    grid.set_columns(&[
        anyui::ColumnDef::new(t("Type")).width(170),
        anyui::ColumnDef::new(t("Name")).width(310),
        anyui::ColumnDef::new(t("Address")).width(240),
    ]);
    grid.set_row_height(26);
    grid.set_header_height(24);
    grid.set_color(colors.card_bg);
    grid.set_text_color(colors.text);
    v.add(&grid);
    let ids: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    fill(&grid, &ids);

    let b_import = Pill::new(&v, 16, 340, 200, 32, t("Import key or certificate..."), PillKind::Primary);
    let b_ca = Pill::new(&v, 224, 340, 170, 32, t("Import trusted authority..."), PillKind::Secondary);
    let b_rem = Pill::new(&v, 402, 340, 110, 32, t("Remove"), PillKind::Secondary);
    let b_close = Pill::new(&v, 644, 340, 100, 32, t("Close"), PillKind::Secondary);
    let note = anyui::Label::new(t("Private keys are kept in the keyring service, never in the mail folder. Imported identities and keys are used for Security in the composer."));
    note.set_position(16, 384);
    note.set_size(728, 40);
    note.set_text_color(colors.text_secondary);
    v.add(&note);

    let refresh = {
        let ids = ids.clone();
        move || fill(&grid, &ids)
    };
    for (btn, ca) in [(b_import, false), (b_ca, true)] {
        let refresh = refresh.clone();
        btn.on_click(move |_| {
            if let Some(path) = anyui::FileDialog::open_file() {
                import_file(&path, ca, refresh.clone());
            }
        });
    }
    {
        let refresh = refresh.clone();
        let ids = ids.clone();
        b_rem.on_click(move |_| {
            let row = grid.selected_row() as usize;
            let id = ids.borrow().get(row).cloned();
            if let Some(id) = id {
                if !secure::remove(&id) {
                    anyui::show_notification("anyMail", t("The private key could not be removed from the keyring. Try again."), None, 6000);
                }
                refresh();
            }
        });
    }
    b_close.on_click(move |_| win.destroy());
    win.on_close(|_| {});
}
