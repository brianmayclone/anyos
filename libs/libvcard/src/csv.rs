//! CSV import (Google, Outlook, Thunderbird and generic headers) and export.
use crate::model::*;
use alloc::string::String;
use alloc::vec::Vec;

/// RFC 4180 parser; accepts `,` or `;` as separator (auto-detected from the header).
pub fn parse_rows(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first = text.lines().next().unwrap_or("");
    let sep = if first.matches(';').count() > first.matches(',').count() { ';' } else { ',' };
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if q {
            if c == '"' {
                if it.peek() == Some(&'"') {
                    cur.push('"');
                    it.next();
                } else {
                    q = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            q = true;
        } else if c == sep {
            row.push(core::mem::take(&mut cur));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && it.peek() == Some(&'\n') {
                it.next();
            }
            row.push(core::mem::take(&mut cur));
            if row.iter().any(|f| !f.is_empty()) {
                rows.push(core::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else {
            cur.push(c);
        }
    }
    row.push(cur);
    if row.iter().any(|f| !f.is_empty()) {
        rows.push(row);
    }
    rows
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Col {
    Given, Family, Additional, Prefix, Suffix, Display, Nick, Org, Dept, Title,
    Email(&'static str), Phone(&'static str), Url, Birthday, Notes, Group, Skip,
    Street, City, Region, Postal, Country,
}

fn classify(h: &str) -> Col {
    let h = crate::model::lower(h);
    let h = h.trim();
    match h {
        "given name" | "first name" | "firstname" | "vorname" => Col::Given,
        "family name" | "last name" | "lastname" | "surname" | "nachname" | "name" if h != "name" => Col::Family,
        "additional name" | "middle name" | "zweiter vorname" => Col::Additional,
        "name prefix" | "title" if h == "name prefix" => Col::Prefix,
        "name suffix" | "suffix" => Col::Suffix,
        "name" | "display name" | "full name" | "anzeigename" => Col::Display,
        "nickname" | "spitzname" => Col::Nick,
        "organization name" | "organization 1 - name" | "company" | "firma" | "organisation" => Col::Org,
        "organization 1 - department" | "department" | "abteilung" => Col::Dept,
        "organization 1 - title" | "job title" | "position" => Col::Title,
        "e-mail address" | "email address" | "e-mail" | "email" | "primary email" | "e-mail 1 - value" | "e-mail-adresse" => Col::Email(""),
        "secondary email" | "e-mail 2 - value" | "e-mail 2 address" | "e-mail 2" => Col::Email("other"),
        "e-mail 3 - value" | "e-mail 3 address" => Col::Email("other"),
        "mobile phone" | "mobile number" | "cell phone" | "mobile" | "phone 1 - value" | "mobiltelefon" | "handy" => Col::Phone("cell"),
        "home phone" | "phone 2 - value" | "telefon privat" => Col::Phone("home"),
        "business phone" | "work phone" | "phone 3 - value" | "telefon geschäftlich" => Col::Phone("work"),
        "phone" | "telephone" | "telefon" => Col::Phone(""),
        "web page" | "website" | "url" | "website 1 - value" | "work web page" | "webseite" => Col::Url,
        "birthday" | "geburtstag" => Col::Birthday,
        "notes" | "note" | "notizen" => Col::Notes,
        "labels" | "group membership" | "categories" | "gruppen" => Col::Group,
        "street address" | "address 1 - street" | "home address" | "business street" | "home street" | "strasse" | "straße" => Col::Street,
        "city" | "address 1 - city" | "home city" | "business city" | "ort" | "stadt" => Col::City,
        "state" | "address 1 - region" | "home state" | "business state" | "region" | "kanton" => Col::Region,
        "postal code" | "address 1 - postal code" | "home postal code" | "business postal code" | "plz" | "zip" => Col::Postal,
        "country" | "address 1 - country" | "home country" | "business country/region" | "land" => Col::Country,
        _ => Col::Skip,
    }
}

/// Parse a CSV file into contacts. Returns the contacts and the number of unmapped columns.
pub fn import(text: &str) -> (Vec<Contact>, usize) {
    let rows = parse_rows(text);
    let Some(head) = rows.first() else { return (Vec::new(), 0) };
    let cols: Vec<Col> = head.iter().map(|h| classify(h)).collect();
    let skipped = cols.iter().filter(|c| **c == Col::Skip).count();
    let mut out = Vec::new();
    for row in rows.iter().skip(1) {
        let mut c = Contact::default();
        let mut adr = Address::default();
        for (i, col) in cols.iter().enumerate() {
            let v = row.get(i).map(|s| s.trim()).unwrap_or("");
            if v.is_empty() {
                continue;
            }
            match col {
                Col::Given => c.given = v.into(),
                Col::Family => c.family = v.into(),
                Col::Additional => c.additional = v.into(),
                Col::Prefix => c.prefix = v.into(),
                Col::Suffix => c.suffix = v.into(),
                Col::Display => c.display_name = v.into(),
                Col::Nick => c.nickname = v.into(),
                Col::Org => c.org = v.into(),
                Col::Dept => c.department = v.into(),
                Col::Title => c.title = v.into(),
                Col::Email(l) => {
                    for e in v.split(|ch| ch == ':' || ch == ';').map(str::trim).filter(|s| s.contains('@')) {
                        c.emails.push(Labeled::new(l, e));
                    }
                }
                Col::Phone(l) => c.phones.push(Labeled::new(l, v)),
                Col::Url => c.urls.push(Labeled::new("", v)),
                Col::Birthday => c.birthday = v.into(),
                Col::Notes => c.notes = v.into(),
                Col::Group => {
                    for g in v.split(|ch| ch == ':' || ch == ';' || ch == ',') {
                        let g = g.trim().trim_start_matches("* ");
                        if !g.is_empty() && g != "myContacts" {
                            c.groups.push(g.into());
                        }
                    }
                }
                Col::Street => adr.street = v.into(),
                Col::City => adr.city = v.into(),
                Col::Region => adr.region = v.into(),
                Col::Postal => adr.postal = v.into(),
                Col::Country => adr.country = v.into(),
                Col::Skip => {}
            }
        }
        if !adr.is_empty() {
            c.addresses.push(adr);
        }
        // Dedupe repeated e-mails/phones from multi-column exports.
        c.emails.dedup();
        if !c.display().is_empty() {
            out.push(c);
        }
    }
    (out, skipped)
}

fn quote(s: &str) -> String {
    if s.contains(|c| c == ',' || c == '"' || c == '\n' || c == '\r') {
        let mut o = String::from("\"");
        o.push_str(&s.replace('"', "\"\""));
        o.push('"');
        o
    } else {
        s.into()
    }
}

pub const HEADER: &str = "First Name,Last Name,Display Name,Nickname,Company,Department,Job Title,E-mail Address,E-mail 2 Address,Mobile Phone,Home Phone,Business Phone,Web Page,Birthday,Street,City,State,Postal Code,Country,Notes,Groups";

pub fn export(cs: &[Contact]) -> String {
    let mut o = String::from(HEADER);
    o.push_str("\r\n");
    for c in cs {
        let phone = |l: &str| c.phones.iter().find(|p| p.label == l).map(|p| p.value.as_str()).unwrap_or("");
        let other_phone = c.phones.iter().find(|p| !matches!(p.label.as_str(), "cell" | "home" | "work")).map(|p| p.value.as_str()).unwrap_or("");
        let mobile = if phone("cell").is_empty() { other_phone } else { phone("cell") };
        let a = c.addresses.first().cloned().unwrap_or_default();
        let fields: [String; 21] = [
            c.given.clone(), c.family.clone(), c.display(), c.nickname.clone(), c.org.clone(), c.department.clone(), c.title.clone(),
            c.emails.first().map(|e| e.value.clone()).unwrap_or_default(),
            c.emails.get(1).map(|e| e.value.clone()).unwrap_or_default(),
            mobile.into(), phone("home").into(), phone("work").into(),
            c.urls.first().map(|e| e.value.clone()).unwrap_or_default(),
            c.birthday.clone(), a.street, a.city, a.region, a.postal, a.country, c.notes.clone(), c.groups.join(" ::: "),
        ];
        let line: Vec<String> = fields.iter().map(|f| quote(f)).collect();
        o.push_str(&line.join(","));
        o.push_str("\r\n");
    }
    o
}
