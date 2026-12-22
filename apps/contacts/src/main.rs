// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Contacts — the front end of the central address book (`contactsd`).
#![no_std]
#![no_main]

anyos_std::entry!(main);

mod art;
mod graph;
mod internet;
mod ui;

use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::t;
use libanyui_client as anyui;
use libcontacts::{Account, Contact, Contacts, Filter, Format, Group, ImportPolicy, SyncMode};

#[derive(Clone, PartialEq)]
pub enum Nav {
    All,
    Favorites,
    Group(String),
    Accounts,
    Tools,
}

/// Values entered in the edit form.
pub struct Editor {
    pub contact: Contact,
    pub is_new: bool,
    /// Text of every single-line field (kept across re-renders).
    pub vals: Vec<String>,
    pub notes_val: String,
    /// Live widgets of the current render.
    pub widgets: Vec<anyui::Control>,
    pub notes: Option<anyui::Control>,
    pub email_labels: Vec<String>,
    pub phone_labels: Vec<String>,
    pub groups: Vec<String>,
}

pub fn avatar_color(name: &str) -> u32 {
    const PALETTE: [u32; 8] = [0xFF0A84FF, 0xFF30D158, 0xFFFF9F0A, 0xFFBF5AF2, 0xFFFF375F, 0xFF64D2FF, 0xFFFFD60A, 0xFFAC8E68];
    let h = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    PALETTE[(h % PALETTE.len() as u32) as usize]
}

pub struct AppState {
    pub client: Option<Contacts>,
    /// Why the last attempt to talk to contactsd failed (None = no failure).
    pub conn_error: Option<libcontacts::Error>,
    pub win: anyui::Window,
    pub bar: anyui::View,
    pub search_field: anyui::SearchField,
    pub content: anyui::View,
    pub status: anyui::Label,
    pub all: Vec<Contact>,
    pub cloud: Vec<Contact>,
    pub cloud_accounts: Vec<libaccounts::Account>,
    pub cloud_failed: bool,
    pub cloud_worker: Option<anyos_std::process::Thread>,
    pub groups: Vec<Group>,
    pub accounts: Vec<Account>,
    pub nav: Nav,
    pub search: String,
    pub selected: Option<String>,
    pub detail: Option<Contact>,
    pub editor: Option<Editor>,
    pub confirm_delete: bool,
    pub limit: usize,
    pub version: u32,
    pub dupes: Vec<(String, String)>,
    pub dupes_done: bool,
    /// Account form values (kept across renders).
    pub form: [String; 4],
    pub form_two_way: bool,
    pub notice: String,
    pub tick: u32,
    pub acc_sig: String,
    /// Show the first-start question (create sample contacts?).
    pub welcome: bool,
}

anyos_std::global_app_state!(AppState);

impl AppState {
    pub fn connect(&mut self) {
        if self.client.is_none() {
            match Contacts::connect() {
                Ok(c) => self.client = Some(c),
                Err(e) => self.conn_error = Some(e),
            }
        }
    }

    /// Reload everything from the daemon.
    pub fn reload(&mut self) {
        self.connect();
        let Some(c) = self.client.as_mut() else {
            self.all.clear();
            return;
        };
        match c.list(None, Filter::All) {
            Ok(list) => {
                self.all = list;
                graph::merge(&mut self.all, &self.cloud);
                self.conn_error = None;
            }
            Err(e) => {
                self.conn_error = Some(e);
                self.client = None;
                self.all.clear();
                return;
            }
        }
        self.groups = c.groups().unwrap_or_default();
        self.accounts = c.accounts().unwrap_or_default();
        self.version = c.version().unwrap_or(self.version);
        if let Some(id) = self.selected.clone() {
            self.detail = self.lookup(&id);
            if self.detail.is_none() {
                self.selected = None;
            }
        }
    }

    fn lookup(&mut self, id:&str) -> Option<Contact> {
        if let Some(person) = self.all.iter().find(|c| c.id == id && graph::remote(c)) {
            return Some(person.clone());
        }
        self.client.as_mut().and_then(|c| c.get(id).ok())
    }

    /// Contacts shown in the list for the current navigation and search.
    pub fn visible(&self) -> Vec<&Contact> {
        let q = libvcard::model::lower(self.search.trim());
        self.all
            .iter()
            .filter(|c| match &self.nav {
                Nav::Favorites => c.favorite,
                Nav::Group(g) => c.in_group(g),
                Nav::All => true,
                _ => true,
            })
            .filter(|c| c.matches(&q))
            .collect()
    }

    pub fn group_color(&self, name: &str) -> u32 {
        self.groups.iter().find(|g| g.name.eq_ignore_ascii_case(name)).map(|g| g.color).unwrap_or(0xFF8E8E93)
    }

    pub fn render(&mut self) {
        ui::render(self);
    }
}

pub fn select(id: &str) {
    let s = app();
    s.confirm_delete = false;
    s.editor = None;
    s.selected = Some(id.into());
    s.detail = s.lookup(id);
    s.render();
}

pub fn go(nav: Nav) {
    let s = app();
    s.nav = nav;
    s.editor = None;
    s.confirm_delete = false;
    s.limit = ui::PAGE;
    s.notice.clear();
    s.dupes_done = false;
    if matches!(s.nav, Nav::All | Nav::Favorites | Nav::Group(_)) {
        let first = s.visible().first().map(|c| c.id.clone());
        if s.selected.as_ref().map_or(true, |id| !s.visible().iter().any(|c| &c.id == id)) {
            s.selected = first;
            s.detail = s.selected.clone().and_then(|id| s.lookup(&id));
        }
    }
    s.render();
}

pub fn new_contact() {
    let s = app();
    if matches!(s.nav, Nav::Accounts | Nav::Tools) {
        s.nav = Nav::All;
    }
    let mut c = Contact::default();
    if let Nav::Group(g) = &s.nav {
        c.groups.push(g.clone());
    }
    s.editor = Some(ui::make_editor(c, true));
    s.render();
}

pub fn edit() {
    let s = app();
    if s.detail.as_ref().is_some_and(graph::remote) { return; }
    if let Some(c) = s.detail.clone() {
        s.editor = Some(ui::make_editor(c, false));
        s.render();
    }
}

pub fn cancel_edit() {
    let s = app();
    s.editor = None;
    s.render();
}

pub fn save_edit() {
    let s = app();
    let Some(ed) = s.editor.take() else { return };
    let c = ui::collect(&ed);
    if c.display().is_empty() {
        s.notice = String::from(t("Enter at least a name, e-mail address or phone number."));
        s.editor = Some(ed);
        s.render();
        return;
    }
    match s.client.as_mut().map(|cl| cl.save(&c)) {
        Some(Ok(id)) => {
            s.selected = Some(id);
            s.notice.clear();
            s.reload();
        }
        _ => {
            s.notice = String::from(t("Could not save the contact."));
            s.editor = Some(ed);
        }
    }
    s.render();
}

pub fn toggle_favorite() {
    let s = app();
    if s.detail.as_ref().is_some_and(graph::remote) { return; }
    if let Some(mut c) = s.detail.clone() {
        c.favorite = !c.favorite;
        if let Some(cl) = s.client.as_mut() {
            let _ = cl.save(&c);
        }
        s.reload();
        s.render();
    }
}

/// Approve an auto-learned contact: drop the "Auto" marker so it becomes a regular contact.
pub fn approve_selected() {
    let s = app();
    if s.detail.as_ref().is_some_and(graph::remote) { return; }
    if let Some(mut c) = s.detail.clone() {
        c.groups.retain(|g| !g.eq_ignore_ascii_case("Auto"));
        if let Some(cl) = s.client.as_mut() {
            let _ = cl.save(&c);
        }
        s.detail = Some(c);
        s.reload();
        s.render();
    }
}

/// Approve every auto-learned contact at once.
pub fn approve_all() {
    let s = app();
    let ids: Vec<String> = s.all.iter().filter(|c| c.in_group("Auto")).map(|c| c.id.clone()).collect();
    for id in ids {
        let Some(cl) = s.client.as_mut() else { break };
        if let Ok(mut c) = cl.get(&id) {
            c.groups.retain(|g| !g.eq_ignore_ascii_case("Auto"));
            let _ = cl.save(&c);
        }
    }
    s.reload();
    s.detail = s.selected.clone().and_then(|id| s.lookup(&id));
    s.render();
}

pub fn delete_selected() {
    let s = app();
    if s.detail.as_ref().is_some_and(graph::remote) { return; }
    if !s.confirm_delete {
        s.confirm_delete = true;
        s.render();
        return;
    }
    if let (Some(id), Some(cl)) = (s.selected.take(), s.client.as_mut()) {
        let _ = cl.delete(&id);
    }
    s.detail = None;
    s.confirm_delete = false;
    s.reload();
    s.selected = s.visible().first().map(|c| c.id.clone());
    s.detail = s.selected.clone().and_then(|id| s.lookup(&id));
    s.render();
}

pub fn new_group() {
    let s = app();
    let mut n = 1;
    let name = loop {
        let name = if n == 1 { String::from(t("New group")) } else { format!("{} {}", t("New group"), n) };
        if !s.groups.iter().any(|g| g.name == name) {
            break name;
        }
        n += 1;
    };
    if let Some(cl) = s.client.as_mut() {
        let _ = cl.set_group(&name, 0xFF0A84FF, "users");
    }
    s.reload();
    s.nav = Nav::Group(name);
    s.render();
}

pub fn rename_group(from: &str, to: &str) {
    let s = app();
    let to = to.trim();
    if to.is_empty() || to == from {
        return;
    }
    if let Some(cl) = s.client.as_mut() {
        let _ = cl.rename_group(from, to);
    }
    if s.nav == Nav::Group(from.into()) {
        s.nav = Nav::Group(to.into());
    }
    s.reload();
    s.render();
}

pub fn delete_group(name: &str) {
    let s = app();
    if let Some(cl) = s.client.as_mut() {
        let _ = cl.delete_group(name);
    }
    s.nav = Nav::All;
    s.reload();
    s.render();
}

pub fn set_group_color(name: &str, color: u32, icon: &str) {
    let s = app();
    if let Some(cl) = s.client.as_mut() {
        let _ = cl.set_group(name, color, icon);
    }
    s.reload();
    s.render();
}

/// Answer the first-start question.
pub fn finish_welcome(create_samples: bool) {
    let s = app();
    s.welcome = false;
    if let Some(c) = s.client.as_mut() {
        if create_samples {
            for card in samples() {
                let _ = c.save(&card);
            }
        }
        let _ = c.finish_first_run();
    }
    s.reload();
    s.selected = s.visible().first().map(|c| c.id.clone());
    s.detail = s.selected.clone().and_then(|id| s.lookup(&id));
    s.render();
}

/// Fictional people (reserved example domains and 555 numbers) that show what the address book can hold.
fn samples() -> Vec<Contact> {
    use libcontacts::{Address, Labeled};
    let mk = |given: &str, family: &str, org: &str, title: &str, mail: &str, phone: &str, groups: &[&str]| {
        let mut c = Contact::new(given, family);
        c.org = org.into();
        c.title = title.into();
        if !mail.is_empty() {
            c.emails.push(Labeled { label: if org.is_empty() { "home".into() } else { "work".into() }, value: mail.into(), pref: true });
        }
        if !phone.is_empty() {
            c.phones.push(Labeled::new("cell", phone));
        }
        // Older address books were created with the German names.
        c.groups = groups.iter().map(|g| {
            let old = t(g);
            String::from(if app().groups.iter().any(|x| x.name == old) { old } else { g })
        }).collect();
        c
    };
    let mut list = Vec::new();
    let mut anna = mk("Anna", "Keller", "", "", "anna.keller@example.org", "+41 79 555 01 01", &["Family"]);
    anna.favorite = true;
    anna.birthday = "1988-04-12".into();
    anna.addresses.push(Address { label: "home".into(), street: "Seestrasse 12".into(), postal: "8500".into(), city: "Frauenfeld".into(), region: String::new(), country: "Schweiz".into() });
    anna.notes = "Sample contact.\nBirthday cake: lemon.".into();
    list.push(anna);
    let mut paul = mk("Paul", "Keller", "", "", "paul@example.org", "+41 79 555 01 02", &["Family"]);
    paul.phones.push(Labeled::new("home", "+41 52 555 01 03"));
    list.push(paul);
    list.push(mk("Lena", "Meier", "", "", "lena.meier@example.com", "+41 78 555 02 01", &["Friends"]));
    let mut tom = mk("Tom", "Brunner", "", "", "tom.brunner@example.com", "+41 78 555 02 02", &["Friends"]);
    tom.favorite = true;
    tom.urls.push(Labeled::new("", "https://example.com/tom"));
    list.push(tom);
    list.push(mk("Sofia", "Rossi", "", "", "sofia.rossi@example.net", "+39 06 555 0199", &["Friends"]));
    let mut mia = mk("Mia", "Frei", "Nordwind AG", "Head of Design", "mia.frei@nordwind.example", "+41 44 555 03 01", &["Work"]);
    mia.phones.push(Labeled::new("work", "+41 44 555 03 00"));
    mia.addresses.push(Address { label: "work".into(), street: "Bahnhofplatz 3".into(), postal: "8001".into(), city: "Zürich".into(), region: String::new(), country: "Schweiz".into() });
    list.push(mia);
    list.push(mk("Jonas", "Weber", "Nordwind AG", "Developer", "jonas.weber@nordwind.example", "", &["Work"]));
    list.push(mk("Elif", "Yilmaz", "Hafenwerk GmbH", "Project Manager", "e.yilmaz@hafenwerk.example", "+49 40 555 0123", &["Work", "Friends"]));
    let mut org = Contact::default();
    org.kind = libcontacts::Kind::Organization;
    org.org = "Café Lindenhof".into();
    org.phones.push(Labeled::new("work", "+41 52 555 04 04"));
    org.urls.push(Labeled::new("", "https://example.com/lindenhof"));
    org.notes = "Table for six on Fridays.".into();
    list.push(org);
    list.push(mk("Dr. Maria", "Schneider", "Praxis am See", "Dentist", "praxis@seeblick.example", "+41 71 555 05 05", &[]));
    list
}

pub fn copy(text: &str) {
    anyui::clipboard_set(text);
    let s = app();
    s.status.set_text(&format!("{}  ·  {}", t("Copied"), text));
}

// ───────────── accounts ─────────────

pub fn add_account() {
    let s = app();
    let [name, url, user, pass] = s.form.clone();
    if name.trim().is_empty() || url.trim().is_empty() || user.trim().is_empty() {
        s.notice = String::from(t("Name, server address and user are required."));
        s.render();
        return;
    }
    let mut url = String::from(url.trim());
    if !url.contains("://") {
        url = format!("https://{}", url);
    }
    let mode = if s.form_two_way { SyncMode::TwoWay } else { SyncMode::ImportOnly };
    s.notice = match s.client.as_mut().map(|c| c.add_account(name.trim(), &url, user.trim(), &pass, mode)) {
        Some(Ok(_)) => {
            s.form = Default::default();
            String::from(t("Account added. Synchronising…"))
        }
        Some(Err(libcontacts::Error::Keyring)) => String::from(t("The password could not be stored securely (keyring unavailable).")),
        Some(Err(libcontacts::Error::Invalid)) => String::from(t("Only https:// servers are supported.")),
        Some(Err(libcontacts::Error::Denied)) => String::from(t("This app is not allowed to manage accounts.")),
        _ => String::from(t("Could not add the account.")),
    };
    s.reload();
    s.render();
}

pub fn sync_account(id: &str) {
    let s = app();
    if let Some(c) = s.client.as_mut() {
        let _ = c.sync_now(Some(id));
    }
    s.notice = String::from(t("Synchronising…"));
    s.render();
}

pub fn remove_account(id: &str) {
    let s = app();
    if let Some(c) = s.client.as_mut() {
        let _ = c.remove_account(id, false);
    }
    s.reload();
    s.render();
}

pub fn toggle_mode(id: &str) {
    let s = app();
    let mode = match s.accounts.iter().find(|a| a.id == id).map(|a| a.mode) {
        Some(SyncMode::TwoWay) => SyncMode::ImportOnly,
        _ => SyncMode::TwoWay,
    };
    if let Some(c) = s.client.as_mut() {
        let _ = c.set_account_mode(id, mode);
    }
    s.reload();
    s.render();
}

// ───────────── import / export / duplicates ─────────────

pub fn import(fmt: Format) {
    let s = app();
    let Some(path) = anyui::FileDialog::open_file() else { return };
    let Ok(bytes) = anyos_std::fs::read_to_vec(&path) else {
        s.notice = String::from(t("The file could not be read."));
        s.render();
        return;
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    s.notice = match s.client.as_mut().map(|c| c.import(fmt, ImportPolicy::Merge, &text)) {
        Some(Ok(r)) => format!("{}: {} {}, {} {}, {} {}", t("Import finished"), r.added, t("new"), r.merged, t("merged"), r.skipped, t("skipped")),
        Some(Err(libcontacts::Error::Invalid)) => String::from(t("No contacts found in this file.")),
        Some(Err(libcontacts::Error::Denied)) => String::from(t("This app is not allowed to change contacts.")),
        _ => String::from(t("Import failed.")),
    };
    s.reload();
    s.render();
}

/// Import the JSON file written by anyMail's address book (`{"contacts":[{name,email,notes,group}]}`).
pub fn import_anymail() {
    let s = app();
    let Some(path) = anyui::FileDialog::open_file() else { return };
    let Ok(bytes) = anyos_std::fs::read_to_vec(&path) else {
        s.notice = String::from(t("The file could not be read."));
        s.render();
        return;
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let mut cards: Vec<Contact> = Vec::new();
    if let Ok(root) = anyos_std::json::Value::parse(&text) {
        if let Some(arr) = root["contacts"].as_array() {
            for item in arr {
                let name = item["name"].as_str().unwrap_or("").trim();
                let email = item["email"].as_str().unwrap_or("").trim();
                let mut c = Contact::default();
                match name.rsplit_once(' ') {
                    Some((g, f)) => {
                        c.given = g.into();
                        c.family = f.into();
                    }
                    None => c.given = name.into(),
                }
                if !email.is_empty() {
                    c.emails.push(libcontacts::Labeled::new("", email));
                }
                c.notes = item["notes"].as_str().unwrap_or("").into();
                let g = item["group"].as_str().unwrap_or("").trim();
                if !g.is_empty() {
                    c.groups.push(g.into());
                }
                if !c.display().is_empty() {
                    cards.push(c);
                }
            }
        }
    }
    if cards.is_empty() {
        s.notice = String::from(t("No contacts found in this file."));
    } else {
        let vcf = libvcard::vcard::write_all(&cards, libvcard::vcard::Version::V3);
        s.notice = match s.client.as_mut().map(|c| c.import(Format::Vcf, ImportPolicy::Merge, &vcf)) {
            Some(Ok(r)) => format!("{}: {} {}, {} {}, {} {}", t("Import finished"), r.added, t("new"), r.merged, t("merged"), r.skipped, t("skipped")),
            _ => String::from(t("Import failed.")),
        };
    }
    s.reload();
    s.render();
}

pub fn export(fmt: Format) {
    let s = app();
    let group = match &s.nav {
        Nav::Group(g) => Some(g.clone()),
        _ => None,
    };
    let default = if fmt == Format::Vcf { "contacts.vcf" } else { "contacts.csv" };
    let Some(path) = anyui::FileDialog::save_file(default) else { return };
    s.notice = match s.client.as_mut().map(|c| c.export(fmt, group.as_deref())) {
        Some(Ok(data)) if anyos_std::fs::write_bytes(&path, data.as_bytes()).is_ok() => {
            format!("{} {}", t("Exported to"), path)
        }
        _ => String::from(t("Export failed.")),
    };
    s.render();
}

pub fn find_duplicates() {
    let s = app();
    s.dupes = s.client.as_mut().and_then(|c| c.duplicates().ok()).unwrap_or_default();
    s.dupes_done = true;
    s.render();
}

pub fn merge_pair(keep: &str, drop: &str) {
    let s = app();
    if let Some(c) = s.client.as_mut() {
        let _ = c.merge(keep, drop);
    }
    s.dupes = s.client.as_mut().and_then(|c| c.duplicates().ok()).unwrap_or_default();
    s.reload();
    s.render();
}

// ───────────── timer ─────────────

fn poll() {
    let s = app();
    s.tick = s.tick.wrapping_add(1);
    internet::poll(s);
    if s.editor.is_some() {
        return; // never rebuild the form while the user types
    }
    match s.client.as_mut() {
        None => {
            if s.tick % 4 == 0 {
                s.reload();
                if s.client.is_some() {
                    s.render();
                }
            }
        }
        Some(c) => {
            let v = c.version().ok();
            let changed = v.is_some_and(|v| v != s.version);
            let on_accounts = s.nav == Nav::Accounts && s.tick % 2 == 0;
            if v.is_none() {
                s.client = None;
                s.render();
            } else if changed {
                s.reload();
                s.render();
            } else if on_accounts {
                s.accounts = s.client.as_mut().and_then(|c| c.accounts().ok()).unwrap_or_default();
                let sig: String = s.accounts.iter().map(|a| format!("{}{}{}{}|", a.id, a.state, a.message, a.last_sync)).collect();
                if sig != s.acc_sig {
                    s.acc_sig = sig;
                    s.render();
                }
            }
        }
    }
}

fn main() {
    if !anyui::init() {
        return;
    }
    anyos_std::i18n::init();
    let tc = anyui::theme::colors();
    let win = anyui::Window::new(t("Contacts"), -1, -1, 1000, 660);
    win.set_min_size(760, 500);
    let bar = anyui::View::new();
    bar.set_color(tc.sidebar_bg);
    win.add(&bar);
    let content = anyui::View::new();
    content.set_color(tc.window_bg);
    win.add(&content);
    let search_field = anyui::SearchField::new();
    search_field.set_placeholder(t("Search"));
    win.add(&search_field);
    let status = anyui::Label::new("");
    status.set_text_color(tc.text_secondary);
    status.set_font_size(12);
    win.add(&status);
    unsafe {
        APP = Some(AppState {
            client: None,
            conn_error: None,
            win,
            bar,
            search_field,
            content,
            status,
            all: Vec::new(),
            cloud: Vec::new(),
            cloud_accounts: Vec::new(),
            cloud_failed: false,
            cloud_worker: None,
            groups: Vec::new(),
            accounts: Vec::new(),
            nav: Nav::All,
            search: String::new(),
            selected: None,
            detail: None,
            editor: None,
            confirm_delete: false,
            limit: ui::PAGE,
            version: 0,
            dupes: Vec::new(),
            dupes_done: false,
            form: Default::default(),
            form_two_way: false,
            notice: String::new(),
            tick: 0,
            acc_sig: String::new(),
            welcome: false,
        });
    }
    app().reload();
    app().welcome = app().client.as_mut().and_then(|c| c.first_run().ok()).unwrap_or(false);
    app().selected = app().visible().first().map(|c| c.id.clone());
    app().detail = app().selected.clone().and_then(|id| app().client.as_mut().and_then(|c| c.get(&id).ok()));
    app().search_field.on_text_changed(|e| {
        let mut buf = [0u8; 256];
        let n = anyui::Control::from_id(e.id).get_text(&mut buf);
        let q = core::str::from_utf8(&buf[..n as usize]).unwrap_or("").trim();
        let s = app();
        if q != s.search {
            s.search = q.into();
            s.limit = ui::PAGE;
            if matches!(s.nav, Nav::Accounts | Nav::Tools) {
                s.nav = Nav::All;
            }
            s.render();
        }
    });
    app().win.on_resize(|_| app().render());
    app().win.on_theme_changed(|_| app().render());
    app().win.on_close(|_| anyui::quit());
    app().render();
    internet::refresh(app(), true);
    anyui::set_timer(500, poll);
    anyui::run();
}
