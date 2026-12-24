//! Per-user contact store: one `.vcf` file per contact below
//! `/System/contacts/<uid>/cards`, loaded into memory on first access.
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};
use libvcard::merge::same_content;
use libvcard::model::*;
use libvcard::vcard::{self, Version};

pub const ROOT: &str = "/System/contacts";
/// Bumped on every change; clients poll it.
pub static SEQ: AtomicU32 = AtomicU32::new(1);

pub fn bump() {
    SEQ.fetch_add(1, Ordering::Relaxed);
}

#[derive(Clone)]
pub struct GroupMeta {
    pub name: String,
    pub color: u32,
    pub icon: String,
}

#[derive(Clone)]
pub struct AccountCfg {
    pub id: String,
    pub name: String,
    pub url: String,
    pub user: String,
    pub two_way: bool,
}

pub struct Store {
    pub uid: u16,
    pub dir: String,
    pub contacts: BTreeMap<String, Contact>,
    pub groups: Vec<GroupMeta>,
    pub accounts: Vec<AccountCfg>,
}

const PALETTE: [u32; 8] = [0xFF0A84FF, 0xFF30D158, 0xFFFF9F0A, 0xFFBF5AF2, 0xFFFF375F, 0xFF64D2FF, 0xFFFFD60A, 0xFFAC8E68];

pub fn avatar_color(name: &str) -> u32 {
    let h = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    PALETTE[(h % PALETTE.len() as u32) as usize]
}

impl Store {
    pub fn open(uid: u16) -> Store {
        let _ = anyos_std::fs::mkdir(ROOT);
        let _ = anyos_std::fs::chmod_unix(ROOT, 0o700);
        let dir = format!("{}/{}", ROOT, uid);
        let _ = anyos_std::fs::mkdir(&dir);
        let _ = anyos_std::fs::chmod_unix(&dir, 0o700);
        let _ = anyos_std::fs::mkdir(&format!("{}/cards", dir));
        let mut s = Store { uid, dir, contacts: BTreeMap::new(), groups: Vec::new(), accounts: Vec::new() };
        s.load();
        s
    }

    fn load(&mut self) {
        // 64-byte entries; room for 20 000 contacts.
        let mut buf = alloc::vec![0u8; 64 * 20_000];
        let n = anyos_std::fs::readdir(&format!("{}/cards", self.dir), &mut buf);
        if n != u32::MAX {
            for e in buf.chunks_exact(64).take(n as usize) {
                if e[0] != 0 {
                    continue; // 0 = file, 1 = directory
                }
                let len = (e[1] as usize).min(56);
                let Ok(name) = core::str::from_utf8(&e[8..8 + len]) else { continue };
                if !name.ends_with(".vcf") {
                    continue;
                }
                let path = format!("{}/cards/{}", self.dir, name);
                if let Ok(data) = anyos_std::fs::read_to_vec(&path) {
                    if let Some(mut c) = vcard::parse(&String::from_utf8_lossy(&data)).into_iter().next() {
                        if c.id.is_empty() {
                            c.id = name.trim_end_matches(".vcf").into();
                        }
                        self.contacts.insert(c.id.clone(), c);
                    }
                }
            }
        }
        // groups.tsv: name \t color-hex \t icon
        if let Ok(t) = anyos_std::fs::read_to_vec(&format!("{}/groups.tsv", self.dir)) {
            for l in String::from_utf8_lossy(&t).lines() {
                let f: Vec<&str> = l.split('\t').collect();
                if f.len() >= 3 {
                    self.groups.push(GroupMeta {
                        name: libvcard::escape::unescape(f[0]),
                        color: u32::from_str_radix(f[1], 16).unwrap_or(0xFF0A84FF),
                        icon: f[2].into(),
                    });
                }
            }
        } else {
            // English names, Contacts translates them for display.
            for (n, c, i) in [("Family", 0xFFFF375Fu32, "heart"), ("Friends", 0xFF30D158, "users"), ("Work", 0xFF0A84FF, "briefcase")] {
                self.groups.push(GroupMeta { name: n.into(), color: c, icon: i.into() });
            }
            self.save_groups();
        }
        if let Ok(t) = anyos_std::fs::read_to_vec(&format!("{}/accounts.tsv", self.dir)) {
            for l in String::from_utf8_lossy(&t).lines() {
                let f: Vec<&str> = l.split('\t').collect();
                if f.len() >= 5 {
                    self.accounts.push(AccountCfg {
                        id: f[0].into(),
                        name: libvcard::escape::unescape(f[1]),
                        url: libvcard::escape::unescape(f[2]),
                        user: libvcard::escape::unescape(f[3]),
                        two_way: f[4] == "two-way",
                    });
                }
            }
        }
    }

    pub fn save_groups(&self) {
        let mut o = String::new();
        for g in &self.groups {
            o.push_str(&format!("{}\t{:08x}\t{}\n", libvcard::escape::escape(&g.name), g.color, g.icon));
        }
        let _ = anyos_std::fs::write_bytes(&format!("{}/groups.tsv", self.dir), o.as_bytes());
    }

    pub fn save_accounts(&self) {
        let mut o = String::new();
        for a in &self.accounts {
            o.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\n",
                a.id,
                libvcard::escape::escape(&a.name),
                libvcard::escape::escape(&a.url),
                libvcard::escape::escape(&a.user),
                if a.two_way { "two-way" } else { "import" }
            ));
        }
        let path = format!("{}/accounts.tsv", self.dir);
        let _ = anyos_std::fs::write_bytes(&path, o.as_bytes());
        let _ = anyos_std::fs::chmod_unix(&path, 0o600);
    }

    fn card_path(&self, id: &str) -> String {
        format!("{}/cards/{}.vcf", self.dir, id)
    }

    /// Make sure every group named by `c` has metadata.
    fn ensure_groups(&mut self, c: &Contact) {
        let mut changed = false;
        for g in &c.groups {
            if !self.groups.iter().any(|m| m.name.eq_ignore_ascii_case(g)) {
                self.groups.push(GroupMeta { name: g.clone(), color: avatar_color(g), icon: "users".into() });
                changed = true;
            }
        }
        if changed {
            self.save_groups();
        }
    }

    /// Write a contact (creating the id if empty) and return the id.
    pub fn put(&mut self, mut c: Contact, touch: bool) -> Option<String> {
        if !valid_id(&c.id) {
            c.id = new_uuid();
        }
        if touch || c.rev.is_empty() {
            c.rev = now_rev();
        }
        c.groups.sort();
        c.groups.dedup();
        let text = vcard::write(&c, Version::V3, true);
        let path = self.card_path(&c.id);
        anyos_std::fs::write_bytes(&path, text.as_bytes()).ok()?;
        let _ = anyos_std::fs::chmod_unix(&path, 0o600);
        self.ensure_groups(&c);
        let id = c.id.clone();
        self.contacts.insert(id.clone(), c);
        bump();
        Some(id)
    }

    pub fn delete(&mut self, id: &str) -> bool {
        if !valid_id(id) {
            return false;
        }
        let Some(c) = self.contacts.remove(id) else { return false };
        let _ = anyos_std::fs::unlink(&self.card_path(id));
        // Remember the server entry so the next sync can delete it there too.
        for l in &c.sync {
            let acct_dir = format!("{}/.sync/{}", self.dir, l.account);
            let _ = anyos_std::fs::unlink(&format!("{}/{}.base", acct_dir, id));
            if self.accounts.iter().any(|a| a.id == l.account && a.two_way) {
                let path = format!("{}/deleted.tsv", acct_dir);
                let mut cur = anyos_std::fs::read_to_vec(&path).unwrap_or_default();
                cur.extend_from_slice(format!("{}\t{}\n", l.href, l.etag).as_bytes());
                let _ = anyos_std::fs::write_bytes(&path, &cur);
            }
        }
        bump();
        true
    }

    pub fn sorted<'a>(&'a self, pred: impl Fn(&Contact) -> bool) -> Vec<&'a Contact> {
        let mut v: Vec<&Contact> = self.contacts.values().filter(|c| pred(c)).collect();
        v.sort_by_key(|c| c.sort_key());
        v
    }

    pub fn find_email(&self, e: &str) -> Vec<&Contact> {
        self.sorted(|c| c.emails.iter().any(|x| x.value.eq_ignore_ascii_case(e)))
    }

    pub fn find_phone(&self, p: &str) -> Vec<&Contact> {
        self.sorted(|c| c.phones.iter().any(|x| phones_match(&x.value, p)))
    }

    // ───────── groups ─────────

    pub fn group_count(&self, name: &str) -> u32 {
        self.contacts.values().filter(|c| c.in_group(name)).count() as u32
    }

    pub fn set_group(&mut self, name: &str, color: u32, icon: &str) {
        if let Some(g) = self.groups.iter_mut().find(|g| g.name.eq_ignore_ascii_case(name)) {
            g.color = color;
            g.icon = icon.into();
        } else {
            self.groups.push(GroupMeta { name: name.into(), color, icon: icon.into() });
        }
        self.save_groups();
        bump();
    }

    pub fn rename_group(&mut self, from: &str, to: &str) -> bool {
        if to.is_empty() || from.eq_ignore_ascii_case(to) && from == to {
            return false;
        }
        let ids: Vec<String> = self.contacts.values().filter(|c| c.in_group(from)).map(|c| c.id.clone()).collect();
        for g in self.groups.iter_mut() {
            if g.name.eq_ignore_ascii_case(from) {
                g.name = to.into();
            }
        }
        self.groups.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
        self.save_groups();
        for id in ids {
            if let Some(mut c) = self.contacts.get(&id).cloned() {
                for g in c.groups.iter_mut() {
                    if g.eq_ignore_ascii_case(from) {
                        *g = to.into();
                    }
                }
                self.put(c, true);
            }
        }
        bump();
        true
    }

    /// Delete the group; its members stay.
    pub fn delete_group(&mut self, name: &str) {
        let ids: Vec<String> = self.contacts.values().filter(|c| c.in_group(name)).map(|c| c.id.clone()).collect();
        self.groups.retain(|g| !g.name.eq_ignore_ascii_case(name));
        self.save_groups();
        for id in ids {
            if let Some(mut c) = self.contacts.get(&id).cloned() {
                c.groups.retain(|g| !g.eq_ignore_ascii_case(name));
                self.put(c, true);
            }
        }
        bump();
    }

    // ───────── import / export / duplicates ─────────

    /// Returns (added, merged, skipped).
    pub fn import(&mut self, cards: Vec<Contact>, policy: &str) -> (u32, u32, u32) {
        let (mut added, mut merged, mut skipped) = (0, 0, 0);
        for mut c in cards {
            let dup = if policy == "add" { None } else { self.find_dup(&c) };
            match (dup, policy) {
                (Some(_), "skip") => skipped += 1,
                (Some(id), _) => {
                    if let Some(mut e) = self.contacts.get(&id).cloned() {
                        fill_merge(&mut e, &c);
                        self.put(e, true);
                        merged += 1;
                    }
                }
                (None, _) => {
                    // Imported cards must not overwrite an unrelated contact with the same UID.
                    if self.contacts.contains_key(&c.id) || !valid_id(&c.id) {
                        c.id.clear();
                    }
                    c.book = "local".into();
                    c.sync.clear();
                    if self.put(c, false).is_some() {
                        added += 1;
                    }
                }
            }
        }
        (added, merged, skipped)
    }

    fn find_dup(&self, c: &Contact) -> Option<String> {
        for e in self.contacts.values() {
            if (!c.id.is_empty() && e.id == c.id)
                || c.emails.iter().any(|a| !a.value.is_empty() && e.emails.iter().any(|b| a.value.eq_ignore_ascii_case(&b.value)))
                || c.phones.iter().any(|a| e.phones.iter().any(|b| phones_match(&a.value, &b.value)))
                || (!c.display().is_empty()
                    && lower(&c.display()) == lower(&e.display())
                    && (c.org.is_empty() || e.org.is_empty() || lower(&c.org) == lower(&e.org)))
            {
                return Some(e.id.clone());
            }
        }
        None
    }

    /// Candidate duplicate pairs, found through shared e-mail / phone / name keys.
    pub fn duplicates(&self) -> Vec<(String, String)> {
        let mut seen: BTreeMap<String, String> = BTreeMap::new();
        let mut pairs: Vec<(String, String)> = Vec::new();
        for c in self.contacts.values() {
            let mut keys: Vec<String> = Vec::new();
            for e in &c.emails {
                keys.push(format!("m:{}", lower(&e.value)));
            }
            for p in &c.phones {
                let d = digits(&p.value);
                if d.len() >= 7 {
                    keys.push(format!("p:{}", &d[d.len() - 9.min(d.len())..]));
                }
            }
            let n = lower(&c.display());
            if !n.is_empty() {
                keys.push(format!("n:{}", n));
            }
            for k in keys {
                match seen.get(&k) {
                    Some(other) if *other != c.id => {
                        let pair = if *other < c.id { (other.clone(), c.id.clone()) } else { (c.id.clone(), other.clone()) };
                        if !pairs.contains(&pair) {
                            pairs.push(pair);
                        }
                    }
                    _ => {
                        seen.insert(k, c.id.clone());
                    }
                }
            }
        }
        pairs
    }

    pub fn merge_into(&mut self, keep: &str, drop: &str) -> bool {
        let (Some(mut a), Some(b)) = (self.contacts.get(keep).cloned(), self.contacts.get(drop).cloned()) else {
            return false;
        };
        if keep == drop {
            return false;
        }
        fill_merge(&mut a, &b);
        self.put(a, true);
        self.delete(drop)
    }
}

/// Fill empty fields of `base` from `other` and union the list fields.
pub fn fill_merge(base: &mut Contact, other: &Contact) {
    macro_rules! fill {
        ($($f:ident),*) => { $( if base.$f.is_empty() { base.$f = other.$f.clone(); } )* };
    }
    fill!(prefix, given, additional, family, suffix, display_name, nickname, org, department, title, birthday, anniversary, notes, photo, photo_mime);
    for e in &other.emails {
        if !base.emails.iter().any(|x| x.value.eq_ignore_ascii_case(&e.value)) {
            base.emails.push(e.clone());
        }
    }
    for p in &other.phones {
        if !base.phones.iter().any(|x| phones_match(&x.value, &p.value)) {
            base.phones.push(p.clone());
        }
    }
    for u in &other.urls {
        if !base.urls.contains(u) {
            base.urls.push(u.clone());
        }
    }
    for a in &other.addresses {
        if !base.addresses.contains(a) {
            base.addresses.push(a.clone());
        }
    }
    for g in &other.groups {
        if !base.in_group(g) {
            base.groups.push(g.clone());
        }
    }
    base.favorite |= other.favorite;
}

pub fn contact_changed(a: &Contact, b: &Contact) -> bool {
    !same_content(a, b)
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 48 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn new_uuid() -> String {
    let mut b = [0u8; 16];
    if !anyos_std::sys::random_strong(&mut b) {
        anyos_std::sys::random(&mut b);
    }
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let h = libvcard::escape::hex(&b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

pub fn now_rev() -> String {
    let mut t = [0u8; 8];
    anyos_std::sys::time(&mut t);
    let y = t[0] as u32 | (t[1] as u32) << 8;
    format!("{:04}{:02}{:02}T{:02}{:02}{:02}Z", y, t[2], t[3], t[4], t[5], t[6])
}
