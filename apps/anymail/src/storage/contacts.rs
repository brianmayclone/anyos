// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Address book / contacts backed by confd with JSON import compatibility.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::json::Value;

use crate::storage::schema::schema;

/// Marker stored in the legacy confd key once the contacts live in `contactsd`.
const MIGRATED: &str = "migrated-to-contactsd";

/// A contact entry (one e-mail address of a `contactsd` contact).
#[derive(Clone)]
pub struct Contact {
    pub name: String,
    pub email: String,
    pub notes: String,
    pub group: String,
    /// Id of the contact in `contactsd`; empty for entries that only exist locally.
    pub id: String,
}

impl Contact {
    pub fn new(name: &str, email: &str) -> Self {
        Self {
            name: String::from(name),
            email: String::from(email),
            notes: String::new(),
            group: String::new(),
            id: String::new(),
        }
    }
}

/// The address book.
///
/// The system address book (`contactsd`) is authoritative when the service is
/// running; `contacts` is a per-address view of it for the autocomplete and the
/// address book dialog. Without the service anyMail falls back to its old
/// confd-backed list so it keeps working.
pub struct AddressBook {
    pub contacts: Vec<Contact>,
    backend: bool,
    version: u32,
}

impl AddressBook {
    pub fn new() -> Self {
        Self {
            contacts: Vec::new(),
            backend: false,
            version: 0,
        }
    }

    /// Whether contacts are stored in the system address book.
    pub fn uses_system_book(&self) -> bool {
        self.backend
    }

    /// Reload from `contactsd` if it changed (e.g. edited in the Contacts app).
    pub fn refresh(&mut self) {
        let Ok(mut c) = libcontacts::Contacts::connect() else { return };
        if !self.backend {
            // contactsd was not running when anyMail started. Attach now
            // and move the local list over so nothing is lost.
            if let Err(e) = c.version() {
                crate::applog::warn("", &alloc::format!("contacts: refresh VER failed {:?}", e));
                return;
            }
            let mut ok = true;
            for old in &self.contacts {
                ok &= Self::push_to_system(&mut c, old).is_some();
            }
            if ok {
                let _ = schema().write_string("config/contacts_json", MIGRATED);
            }
            self.backend = true;
            self.version = c.version().unwrap_or(0);
            self.fill_from(&mut c);
            return;
        }
        match c.version() {
            Ok(v) if v != self.version => {
                self.version = v;
                self.fill_from(&mut c);
            }
            Ok(_) => {}
            Err(_) => {}
        }
    }

    fn fill_from(&mut self, c: &mut libcontacts::Contacts) {
        let Ok(list) = c.list(None, libcontacts::Filter::All) else { return };
        let mut rows = Vec::new();
        for sc in &list {
            let name = sc.display();
            for e in &sc.emails {
                if e.value.is_empty() {
                    continue;
                }
                rows.push(Contact {
                    name: name.clone(),
                    email: e.value.clone(),
                    notes: sc.notes.clone(),
                    group: sc.groups.first().cloned().unwrap_or_default(),
                    id: sc.id.clone(),
                });
            }
        }
        self.contacts = rows;
    }

    /// Write one entry to the system address book (create or update by e-mail).
    fn push_to_system(c: &mut libcontacts::Contacts, entry: &Contact) -> Option<String> {
        let mut sc = c
            .find_by_email(&entry.email)
            .ok()
            .and_then(|v| v.into_iter().next())
            .and_then(|f| c.get(&f.id).ok())
            .unwrap_or_default();
        if sc.emails.iter().all(|e| !e.value.eq_ignore_ascii_case(&entry.email)) {
            sc.emails.push(libcontacts::Labeled::new("", &entry.email));
        }
        let name = entry.name.trim();
        if !name.is_empty() && name != sc.display() {
            match name.rsplit_once(' ') {
                Some((g, f)) => {
                    sc.given = g.into();
                    sc.family = f.into();
                }
                None => {
                    sc.given = name.into();
                    sc.family.clear();
                }
            }
            sc.display_name.clear();
        }
        if !entry.notes.is_empty() {
            sc.notes = entry.notes.clone();
        }
        if !entry.group.is_empty() && !sc.groups.iter().any(|g| g.eq_ignore_ascii_case(&entry.group)) {
            sc.groups.push(entry.group.clone());
        }
        c.save(&sc).ok()
    }

    /// Load from confd, falling back to a legacy JSON file on first run.
    pub fn load(legacy_path: &str) -> Self {
        let _ = schema().register();
        let migrated = schema().read_string("config/contacts_json").as_deref() == Some(MIGRATED);
        let mut legacy = Self::new();
        if !migrated {
            legacy = match load_from_confd() {
                Some(book) => book,
                None => {
                    let book = Self::load_from_path(legacy_path);
                    if !book.contacts.is_empty() {
                        book.save();
                    }
                    book
                }
            };
        }
        // Prefer the system address book; move the old list over exactly once.
        let conn = libcontacts::Contacts::connect();
        if let Err(e) = &conn {
            crate::applog::warn("", &alloc::format!("contacts: load connect failed {:?}", e));
        }
        if let Ok(mut c) = conn {
            let ver = c.version();
            if let Err(e) = &ver {
                crate::applog::warn("", &alloc::format!("contacts: load VER failed {:?}", e));
            }
            if ver.is_ok() {
                let mut ok = true;
                for old in &legacy.contacts {
                    ok &= Self::push_to_system(&mut c, old).is_some();
                }
                if ok && !migrated {
                    let _ = schema().write_string("config/contacts_json", MIGRATED);
                }
                crate::applog::info("", "contacts: attached to contactsd");
                let mut book = Self::new();
                book.backend = true;
                book.version = c.version().unwrap_or(0);
                book.fill_from(&mut c);
                return book;
            }
        }
        legacy
    }

    pub fn load_from_path(path: &str) -> Self {
        let fd = anyos_std::fs::open(path, 0);
        if fd == u32::MAX {
            return Self::new();
        }

        let mut buf = alloc::vec![0u8; 64 * 1024];
        let mut total = 0usize;
        loop {
            let mut chunk = [0u8; 4096];
            let n = anyos_std::fs::read(fd, &mut chunk);
            if n == 0 || n == u32::MAX {
                break;
            }
            let n = n as usize;
            if total + n > buf.len() {
                break;
            }
            buf[total..total + n].copy_from_slice(&chunk[..n]);
            total += n;
        }
        anyos_std::fs::close(fd);

        let text = match core::str::from_utf8(&buf[..total]) {
            Ok(s) => s.trim(),
            Err(_) => return Self::new(),
        };
        Self::from_json_str(text)
    }

    /// Save the address book. With the system address book every change is
    /// stored immediately, so this only matters for the confd fallback.
    pub fn save(&self) {
        if self.backend {
            return;
        }
        let _ = schema().register();
        let json = self.to_json_string();
        let _ = schema().write_string("config/contacts_json", &json);
    }

    pub fn save_to_path(&self, path: &str) {
        let json_str = self.to_json_string();
        let _ = anyos_std::fs::write_bytes(path, json_str.as_bytes());
    }

    fn from_json_str(text: &str) -> Self {
        let mut book = Self::new();
        if text.is_empty() {
            return book;
        }
        let json = match Value::parse(text) {
            Ok(v) => v,
            Err(_) => return book,
        };

        if let Some(arr) = json["contacts"].as_array() {
            for item in arr {
                let mut contact = Contact::new(
                    item["name"].as_str().unwrap_or(""),
                    item["email"].as_str().unwrap_or(""),
                );
                contact.notes = String::from(item["notes"].as_str().unwrap_or(""));
                contact.group = String::from(item["group"].as_str().unwrap_or(""));
                book.contacts.push(contact);
            }
        }

        book
    }

    fn to_json_string(&self) -> String {
        let mut root = Value::new_object();
        let mut arr = Value::new_array();

        for c in &self.contacts {
            let mut obj = Value::new_object();
            obj.set("name", c.name.as_str().into());
            obj.set("email", c.email.as_str().into());
            obj.set("notes", c.notes.as_str().into());
            obj.set("group", c.group.as_str().into());
            arr.push(obj);
        }

        root.set("contacts", arr);
        root.to_json_string_pretty()
    }

    /// Add a contact (avoids duplicates by email).
    pub fn add(&mut self, mut contact: Contact) {
        if self.backend {
            if let Ok(mut c) = libcontacts::Contacts::connect() {
                if let Some(id) = Self::push_to_system(&mut c, &contact) {
                    contact.id = id;
                    self.version = c.version().unwrap_or(self.version);
                }
            }
        }
        // Update existing or add new
        for c in &mut self.contacts {
            if c.email == contact.email {
                c.name = contact.name;
                c.notes = contact.notes;
                c.group = contact.group;
                c.id = contact.id;
                return;
            }
        }
        self.contacts.push(contact);
    }

    /// Remove a contact by email.
    pub fn remove(&mut self, email: &str) {
        if self.backend {
            if let Ok(mut c) = libcontacts::Contacts::connect() {
                for found in c.find_by_email(email).unwrap_or_default() {
                    let Ok(mut full) = c.get(&found.id) else { continue };
                    full.emails.retain(|e| !e.value.eq_ignore_ascii_case(email));
                    // Delete the contact when this was its only way to be reached by mail
                    // and it holds nothing else worth keeping.
                    let bare = full.phones.is_empty() && full.addresses.is_empty() && full.notes.is_empty();
                    if full.emails.is_empty() && bare {
                        let _ = c.delete(&found.id);
                    } else {
                        let _ = c.save(&full);
                    }
                }
                self.version = c.version().unwrap_or(self.version);
            }
        }
        self.contacts.retain(|c| c.email != email);
    }

    /// Search contacts by name or email (case-insensitive substring match).
    pub fn search(&self, query: &str) -> Vec<&Contact> {
        if query.is_empty() {
            return self.contacts.iter().collect();
        }

        let q = to_lower(query);
        self.contacts
            .iter()
            .filter(|c| to_lower(&c.name).contains(&q) || to_lower(&c.email).contains(&q))
            .collect()
    }

    /// Auto-learn contacts from sent mail headers.
    pub fn learn_from_addresses(&mut self, addresses: &[crate::mail::rfc2822::EmailAddress]) {
        if !addresses.is_empty() && !self.backend {
            crate::applog::warn("", "contacts: learning locally (no contactsd backend)");
        }
        for addr in addresses {
            if !addr.address.is_empty() {
                let exists = self.contacts.iter().any(|c| c.email.eq_ignore_ascii_case(&addr.address));
                if !exists {
                    let mut entry = Contact::new(&addr.name, &addr.address);
                    entry.group = String::from("Auto");
                    if self.backend {
                        // One-off connection: this runs on the sync worker thread.
                        if let Ok(mut c) = libcontacts::Contacts::connect() {
                            match Self::push_to_system(&mut c, &entry) {
                                Some(id) => entry.id = id,
                                None => crate::applog::warn("", &alloc::format!("contacts: learn PUT failed for {}", entry.email)),
                            }
                        }
                    }
                    self.contacts.push(entry);
                }
            }
        }
    }
}

fn load_from_confd() -> Option<AddressBook> {
    let json = schema().read_string("config/contacts_json")?;
    Some(AddressBook::from_json_str(&json))
}

fn to_lower(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        if c >= 'A' && c <= 'Z' {
            r.push((c as u8 + 32) as char);
        } else {
            r.push(c);
        }
    }
    r
}
