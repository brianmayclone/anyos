//! Contact data model. Close to vCard 4.0 so that import/export is lossless.
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Person,
    Organization,
}

/// A value with a label (`home`, `work`, `cell`, ...). `pref` marks the preferred entry.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Labeled {
    pub label: String,
    pub value: String,
    pub pref: bool,
}

impl Labeled {
    pub fn new(label: &str, value: &str) -> Self {
        Self { label: label.into(), value: value.into(), pref: false }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Address {
    pub label: String,
    pub street: String,
    pub city: String,
    pub region: String,
    pub postal: String,
    pub country: String,
}

impl Address {
    pub fn is_empty(&self) -> bool {
        self.street.is_empty()
            && self.city.is_empty()
            && self.region.is_empty()
            && self.postal.is_empty()
            && self.country.is_empty()
    }

    /// One-line form for lists and CSV.
    pub fn one_line(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        let mut city = String::new();
        if !self.postal.is_empty() {
            city.push_str(&self.postal);
        }
        if !self.city.is_empty() {
            if !city.is_empty() {
                city.push(' ');
            }
            city.push_str(&self.city);
        }
        for p in [self.street.as_str(), city.as_str(), self.region.as_str(), self.country.as_str()] {
            if !p.is_empty() {
                parts.push(p);
            }
        }
        parts.join(", ")
    }
}

/// Link between a local contact and a remote entry of a sync account.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct SyncLink {
    pub account: String,
    pub href: String,
    pub etag: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Contact {
    pub id: String,
    /// `local` or `carddav:<account>`.
    pub book: String,
    pub kind: Kind,
    pub prefix: String,
    pub given: String,
    pub additional: String,
    pub family: String,
    pub suffix: String,
    /// vCard FN. Empty means "derive from the name parts".
    pub display_name: String,
    pub nickname: String,
    pub org: String,
    pub department: String,
    pub title: String,
    pub emails: Vec<Labeled>,
    pub phones: Vec<Labeled>,
    pub addresses: Vec<Address>,
    pub urls: Vec<Labeled>,
    pub birthday: String,
    pub anniversary: String,
    pub photo: Vec<u8>,
    pub photo_mime: String,
    pub notes: String,
    /// Group names (vCard CATEGORIES).
    pub groups: Vec<String>,
    pub favorite: bool,
    /// Unknown properties, kept verbatim (unfolded) and written back on export.
    pub extra: Vec<String>,
    /// Last modification, `YYYYMMDDTHHMMSSZ`.
    pub rev: String,
    pub sync: Vec<SyncLink>,
}

impl Default for Contact {
    fn default() -> Self {
        Self {
            id: String::new(),
            book: "local".into(),
            kind: Kind::Person,
            prefix: String::new(),
            given: String::new(),
            additional: String::new(),
            family: String::new(),
            suffix: String::new(),
            display_name: String::new(),
            nickname: String::new(),
            org: String::new(),
            department: String::new(),
            title: String::new(),
            emails: Vec::new(),
            phones: Vec::new(),
            addresses: Vec::new(),
            urls: Vec::new(),
            birthday: String::new(),
            anniversary: String::new(),
            photo: Vec::new(),
            photo_mime: String::new(),
            notes: String::new(),
            groups: Vec::new(),
            favorite: false,
            extra: Vec::new(),
            rev: String::new(),
            sync: Vec::new(),
        }
    }
}

impl Contact {
    pub fn new(given: &str, family: &str) -> Self {
        Self { given: given.into(), family: family.into(), ..Self::default() }
    }

    /// Name shown in lists: FN, else "Given Family", else organization, else first e-mail.
    pub fn display(&self) -> String {
        if !self.display_name.trim().is_empty() {
            return self.display_name.trim().into();
        }
        let mut s = String::new();
        for p in [&self.prefix, &self.given, &self.additional, &self.family, &self.suffix] {
            let p = p.trim();
            if !p.is_empty() {
                if !s.is_empty() {
                    s.push(' ');
                }
                s.push_str(p);
            }
        }
        if s.is_empty() {
            s = self.org.trim().into();
        }
        if s.is_empty() {
            s = self.nickname.trim().into();
        }
        if s.is_empty() {
            if let Some(e) = self.emails.first() {
                s = e.value.clone();
            }
        }
        if s.is_empty() {
            if let Some(p) = self.phones.first() {
                s = p.value.clone();
            }
        }
        s
    }

    /// Key used for sorting: family name first, then given name, case-insensitive.
    pub fn sort_key(&self) -> String {
        let mut k = if self.family.is_empty() && self.given.is_empty() {
            self.display()
        } else {
            let mut k = self.family.clone();
            k.push(' ');
            k.push_str(&self.given);
            k
        };
        k.make_ascii_lowercase();
        k
    }

    pub fn primary_email(&self) -> Option<&str> {
        self.emails
            .iter()
            .find(|e| e.pref)
            .or_else(|| self.emails.first())
            .map(|e| e.value.as_str())
    }

    pub fn primary_phone(&self) -> Option<&str> {
        self.phones
            .iter()
            .find(|e| e.pref)
            .or_else(|| self.phones.first())
            .map(|e| e.value.as_str())
    }

    /// Up to two letters for the avatar circle.
    pub fn initials(&self) -> String {
        let name = self.display();
        let mut out = String::new();
        let words: Vec<&str> = name.split_whitespace().collect();
        if let Some(w) = words.first() {
            if let Some(c) = w.chars().find(|c| c.is_alphanumeric()) {
                out.extend(c.to_uppercase());
            }
        }
        if words.len() > 1 {
            if let Some(c) = words[words.len() - 1].chars().find(|c| c.is_alphanumeric()) {
                out.extend(c.to_uppercase());
            }
        }
        if out.is_empty() {
            out.push('?');
        }
        out
    }

    /// True if any searchable field contains `q` (already lower-cased).
    pub fn matches(&self, q: &str) -> bool {
        if q.is_empty() {
            return true;
        }
        let hit = |s: &str| lower(s).contains(q);
        hit(&self.display())
            || hit(&self.given)
            || hit(&self.family)
            || hit(&self.nickname)
            || hit(&self.org)
            || self.emails.iter().any(|e| hit(&e.value))
            || self.phones.iter().any(|p| {
                let d = digits(&p.value);
                hit(&p.value) || (!digits(q).is_empty() && d.contains(&digits(q)))
            })
    }

    pub fn in_group(&self, group: &str) -> bool {
        self.groups.iter().any(|g| g.eq_ignore_ascii_case(group))
    }
}

pub fn lower(s: &str) -> String {
    s.chars().flat_map(|c| c.to_lowercase()).collect()
}

pub fn digits(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// Normalise a phone number for comparison: `+` prefix kept, `00` becomes `+`,
/// everything but digits removed.
pub fn normalize_phone(s: &str) -> String {
    let t = s.trim();
    let plus = t.starts_with('+');
    let mut d = digits(t);
    let mut out = String::new();
    if !plus && d.starts_with("00") {
        d.drain(..2);
        out.push('+');
    } else if plus {
        out.push('+');
    }
    out.push_str(&d);
    out
}

/// True if two phone numbers are the same subscriber. Uses the last nine digits
/// when the country code differs in notation (`044 ...` vs `+41 44 ...`).
pub fn phones_match(a: &str, b: &str) -> bool {
    let (na, nb) = (normalize_phone(a), normalize_phone(b));
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if na == nb {
        return true;
    }
    let (da, db) = (digits(&na), digits(&nb));
    if da.len() < 7 || db.len() < 7 {
        return false;
    }
    let n = da.len().min(db.len()).min(9);
    da[da.len() - n..] == db[db.len() - n..]
}

/// Existing contact that `c` duplicates: same e-mail, same phone, or same
/// name (+ same organisation if both have one).
pub fn find_duplicate(existing: &[Contact], c: &Contact) -> Option<usize> {
    for (i, e) in existing.iter().enumerate() {
        if !c.id.is_empty() && e.id == c.id {
            return Some(i);
        }
        if c.emails.iter().any(|a| e.emails.iter().any(|b| a.value.eq_ignore_ascii_case(&b.value) && !a.value.is_empty())) {
            return Some(i);
        }
        if c.phones.iter().any(|a| e.phones.iter().any(|b| phones_match(&a.value, &b.value))) {
            return Some(i);
        }
        let (na, nb) = (lower(&c.display()), lower(&e.display()));
        if !na.is_empty() && na == nb && (c.org.is_empty() || e.org.is_empty() || lower(&c.org) == lower(&e.org)) {
            return Some(i);
        }
    }
    None
}
