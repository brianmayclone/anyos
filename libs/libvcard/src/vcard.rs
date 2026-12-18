//! vCard 2.1/3.0/4.0 reader and 3.0/4.0 writer (RFC 2426, RFC 6350).
use crate::escape::{base64_decode, base64_encode};
use crate::model::*;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Version {
    V3,
    V4,
}

struct Prop {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Prop {
    fn types(&self) -> Vec<String> {
        let mut t = Vec::new();
        for (k, v) in &self.params {
            if k == "TYPE" || k.is_empty() {
                for p in v.split(',') {
                    let p = p.trim().trim_matches('"');
                    if !p.is_empty() {
                        t.push(p.to_ascii_lowercase());
                    }
                }
            }
        }
        t
    }
    fn param(&self, key: &str) -> Option<&str> {
        self.params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// Unfold lines (RFC 6350 §3.2): a line starting with space/tab continues the previous one.
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if (raw.starts_with(' ') || raw.starts_with('\t')) && !lines.is_empty() {
            lines.last_mut().unwrap().push_str(&raw[1..]);
        } else {
            lines.push(raw.into());
        }
    }
    // vCard 2.1 quoted-printable soft breaks: line ends with '='.
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let mut l = lines[i].clone();
        if l.to_ascii_uppercase().contains("QUOTED-PRINTABLE") {
            while l.ends_with('=') && i + 1 < lines.len() {
                l.pop();
                i += 1;
                l.push_str(&lines[i]);
            }
        }
        out.push(l);
        i += 1;
    }
    out
}

fn parse_prop(line: &str) -> Option<Prop> {
    // name[;param]*:value — a ':' inside a quoted param value does not end the head.
    let mut in_q = false;
    let mut split = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_q = !in_q,
            ':' if !in_q => {
                split = Some(i);
                break;
            }
            _ => {}
        }
    }
    let split = split?;
    let (head, value) = (&line[..split], &line[split + 1..]);
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    in_q = false;
    for c in head.chars() {
        match c {
            '"' => {
                in_q = !in_q;
                cur.push(c);
            }
            ';' if !in_q => parts.push(core::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    parts.push(cur);
    let mut name = parts[0].trim().to_ascii_uppercase();
    if let Some(dot) = name.rfind('.') {
        name = name[dot + 1..].into(); // strip item1. group prefix
    }
    if name.is_empty() {
        return None;
    }
    let params = parts[1..]
        .iter()
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (k.trim().to_ascii_uppercase(), v.trim().into()),
            None => (String::new(), p.trim().into()), // vCard 2.1 bare type
        })
        .collect();
    Some(Prop { name, params, value: value.into() })
}

fn qp_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'=' && i + 2 < b.len() {
            let h = (b[i + 1] as char).to_digit(16);
            let l = (b[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (h, l) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Split on an unescaped separator.
fn split_unescaped(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some(n) if n == sep || n == '\\' || n == ',' || n == ';' => cur.push(n),
                Some('n') | Some('N') => cur.push('\n'),
                Some(n) => {
                    cur.push('\\');
                    cur.push(n);
                }
                None => cur.push('\\'),
            }
        } else if c == sep {
            out.push(core::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out
}

fn text(s: &str) -> String {
    // TEXT value: \, \; \\ \n escapes.
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') | Some('N') => o.push('\n'),
                Some(n) => o.push(n),
                None => {}
            }
        } else {
            o.push(c);
        }
    }
    o
}

fn label_of(p: &Prop) -> (String, bool) {
    let mut pref = p.param("PREF").is_some();
    let mut label = String::new();
    for t in p.types() {
        match t.as_str() {
            "pref" => pref = true,
            "internet" | "voice" | "text" | "x400" => {}
            t if label.is_empty() => label = t.into(),
            _ => {}
        }
    }
    (label, pref)
}

/// Parse every card in `input`.
pub fn parse(input: &str) -> Vec<Contact> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut cards = Vec::new();
    let mut cur: Option<Contact> = None;
    for line in unfold(input) {
        let l = line.trim_end();
        if l.is_empty() {
            continue;
        }
        let up = l.to_ascii_uppercase();
        if up == "BEGIN:VCARD" {
            cur = Some(Contact::default());
            continue;
        }
        if up == "END:VCARD" {
            if let Some(mut c) = cur.take() {
                c.groups.sort();
                c.groups.dedup();
                cards.push(c);
            }
            continue;
        }
        let Some(c) = cur.as_mut() else { continue };
        let Some(mut p) = parse_prop(l) else { continue };
        let qp = p.param("ENCODING").is_some_and(|e| e.eq_ignore_ascii_case("QUOTED-PRINTABLE"))
            || p.params.iter().any(|(k, v)| k.is_empty() && v.eq_ignore_ascii_case("QUOTED-PRINTABLE"));
        if qp {
            p.value = qp_decode(&p.value);
        }
        apply(c, &p, l);
    }
    cards
}

fn apply(c: &mut Contact, p: &Prop, raw: &str) {
    let v = p.value.as_str();
    match p.name.as_str() {
        "VERSION" | "PRODID" | "CLIENTPIDMAP" => {}
        "UID" => {
            c.id = v.strip_prefix("urn:uuid:").unwrap_or(v).trim().into();
        }
        "FN" => c.display_name = text(v),
        "N" => {
            let f = split_unescaped(v, ';');
            let g = |i: usize| f.get(i).map(|s| s.replace(',', " ").trim().into()).unwrap_or_default();
            c.family = g(0);
            c.given = g(1);
            c.additional = g(2);
            c.prefix = g(3);
            c.suffix = g(4);
        }
        "NICKNAME" => c.nickname = text(v),
        "ORG" => {
            let f = split_unescaped(v, ';');
            c.org = f.first().cloned().unwrap_or_default();
            c.department = f.get(1).cloned().unwrap_or_default();
        }
        "TITLE" => c.title = text(v),
        "EMAIL" => {
            let (label, pref) = label_of(p);
            c.emails.push(Labeled { label, value: text(v).trim().into(), pref });
        }
        "TEL" => {
            let (label, pref) = label_of(p);
            let value = text(v).trim().strip_prefix("tel:").map(String::from).unwrap_or_else(|| text(v).trim().into());
            c.phones.push(Labeled { label, value, pref });
        }
        "URL" => {
            let (label, pref) = label_of(p);
            c.urls.push(Labeled { label, value: text(v).trim().into(), pref });
        }
        "ADR" => {
            let f = split_unescaped(v, ';');
            let g = |i: usize| f.get(i).cloned().unwrap_or_default();
            let (label, _) = label_of(p);
            let a = Address { label, street: g(2), city: g(3), region: g(4), postal: g(5), country: g(6) };
            if !a.is_empty() {
                c.addresses.push(a);
            }
        }
        "BDAY" => c.birthday = date(v),
        "ANNIVERSARY" => c.anniversary = date(v),
        "NOTE" => c.notes = text(v),
        "CATEGORIES" => {
            for g in split_unescaped(v, ',') {
                let g = g.trim();
                if !g.is_empty() {
                    c.groups.push(g.into());
                }
            }
        }
        "KIND" => {
            if v.eq_ignore_ascii_case("org") {
                c.kind = Kind::Organization;
            }
        }
        "X-ABSHOWAS" => {
            if v.eq_ignore_ascii_case("COMPANY") {
                c.kind = Kind::Organization;
            }
        }
        "REV" => c.rev = compact_rev(v),
        "PHOTO" => {
            if let Some(rest) = v.strip_prefix("data:") {
                if let Some((meta, data)) = rest.split_once(',') {
                    c.photo_mime = meta.split(';').next().unwrap_or("image/jpeg").into();
                    if let Some(d) = base64_decode(data) {
                        c.photo = d;
                    }
                }
            } else if p.param("ENCODING").is_some_and(|e| e.eq_ignore_ascii_case("b") || e.eq_ignore_ascii_case("base64"))
                || p.params.iter().any(|(k, x)| k.is_empty() && x.eq_ignore_ascii_case("base64"))
            {
                let t = p.param("TYPE").or_else(|| p.params.iter().find(|(k, _)| k.is_empty()).map(|(_, v)| v.as_str())).unwrap_or("jpeg");
                c.photo_mime = if t.contains('/') { t.into() } else { alloc::format!("image/{}", t.to_ascii_lowercase()) };
                if let Some(d) = base64_decode(v) {
                    c.photo = d;
                }
            }
            // Remote photo URLs are not fetched; keep them so they round-trip.
            else if v.starts_with("http") {
                c.extra.push(raw.into());
            }
        }
        "X-ANYOS-FAVORITE" => c.favorite = v == "1",
        "X-ANYOS-BOOK" => c.book = v.into(),
        "X-ANYOS-SYNC" => {
            let f: Vec<&str> = v.split('|').collect();
            if f.len() == 3 {
                c.sync.push(SyncLink { account: f[0].into(), href: f[1].into(), etag: f[2].into() });
            }
        }
        _ => c.extra.push(raw.into()),
    }
}

/// `1985-04-12`, `19850412`, `--0412`, `1985-04-12T00:00:00Z` -> `1985-04-12` / `--04-12`.
fn date(v: &str) -> String {
    let v = v.trim();
    let v = v.split('T').next().unwrap_or(v);
    let d: String = v.chars().filter(|c| c.is_ascii_digit()).collect();
    if v.starts_with("--") && d.len() == 4 {
        return alloc::format!("--{}-{}", &d[0..2], &d[2..4]);
    }
    if d.len() == 8 {
        return alloc::format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8]);
    }
    v.into()
}

fn compact_rev(v: &str) -> String {
    let d: String = v.chars().filter(|c| c.is_ascii_digit()).collect();
    if d.len() >= 14 {
        alloc::format!("{}T{}Z", &d[0..8], &d[8..14])
    } else if d.len() == 8 {
        alloc::format!("{}T000000Z", d)
    } else {
        String::new()
    }
}

// ───────────────────────────── writer ─────────────────────────────

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            ',' => o.push_str("\\,"),
            ';' => o.push_str("\\;"),
            '\n' => o.push_str("\\n"),
            '\r' => {}
            c => o.push(c),
        }
    }
    o
}

/// Fold at 75 octets without splitting a UTF-8 sequence.
fn fold(line: &str, out: &mut String) {
    let mut len = 0;
    for c in line.chars() {
        let n = c.len_utf8();
        if len + n > 75 {
            out.push_str("\r\n ");
            len = 1;
        }
        out.push(c);
        len += n;
    }
    out.push_str("\r\n");
}

fn type_param(label: &str, pref: bool, v: Version, upper_kind: &str) -> String {
    let mut types: Vec<String> = Vec::new();
    if !label.is_empty() {
        types.push(label.to_ascii_uppercase());
    }
    if !upper_kind.is_empty() {
        types.push(upper_kind.into());
    }
    match v {
        Version::V3 => {
            if pref {
                types.push("PREF".into());
            }
            if types.is_empty() { String::new() } else { alloc::format!(";TYPE={}", types.join(",")) }
        }
        Version::V4 => {
            let mut s = if types.is_empty() { String::new() } else { alloc::format!(";TYPE={}", types.join(",")) };
            if pref {
                s.push_str(";PREF=1");
            }
            s
        }
    }
}

/// Serialise one contact. `include_local` adds anyOS-internal properties
/// (book, favourite, sync links); leave it off for exports and for pushing to servers.
pub fn write(c: &Contact, v: Version, include_local: bool) -> String {
    let mut o = String::new();
    let mut put = |l: String| fold(&l, &mut o);
    put("BEGIN:VCARD".into());
    put(alloc::format!("VERSION:{}", if v == Version::V3 { "3.0" } else { "4.0" }));
    if !c.id.is_empty() {
        put(alloc::format!("UID:{}", c.id));
    }
    let fn_ = c.display();
    put(alloc::format!("FN:{}", esc(&fn_)));
    put(alloc::format!(
        "N:{};{};{};{};{}",
        esc(&c.family), esc(&c.given), esc(&c.additional), esc(&c.prefix), esc(&c.suffix)
    ));
    if !c.nickname.is_empty() {
        put(alloc::format!("NICKNAME:{}", esc(&c.nickname)));
    }
    if !c.org.is_empty() || !c.department.is_empty() {
        if c.department.is_empty() {
            put(alloc::format!("ORG:{}", esc(&c.org)));
        } else {
            put(alloc::format!("ORG:{};{}", esc(&c.org), esc(&c.department)));
        }
    }
    if !c.title.is_empty() {
        put(alloc::format!("TITLE:{}", esc(&c.title)));
    }
    if c.kind == Kind::Organization {
        if v == Version::V4 {
            put("KIND:org".into());
        } else {
            put("X-ABShowAs:COMPANY".into());
        }
    }
    for e in &c.emails {
        put(alloc::format!("EMAIL{}:{}", type_param(&e.label, e.pref, v, if v == Version::V3 { "INTERNET" } else { "" }), esc(&e.value)));
    }
    for t in &c.phones {
        put(alloc::format!("TEL{}:{}", type_param(&t.label, t.pref, v, ""), esc(&t.value)));
    }
    for a in &c.addresses {
        put(alloc::format!(
            "ADR{}:;;{};{};{};{};{}",
            type_param(&a.label, false, v, ""), esc(&a.street), esc(&a.city), esc(&a.region), esc(&a.postal), esc(&a.country)
        ));
    }
    for u in &c.urls {
        put(alloc::format!("URL{}:{}", type_param(&u.label, u.pref, v, ""), esc(&u.value)));
    }
    if !c.birthday.is_empty() {
        put(alloc::format!("BDAY:{}", c.birthday));
    }
    if !c.anniversary.is_empty() {
        put(alloc::format!("ANNIVERSARY:{}", c.anniversary));
    }
    if !c.notes.is_empty() {
        put(alloc::format!("NOTE:{}", esc(&c.notes)));
    }
    if !c.groups.is_empty() {
        let g: Vec<String> = c.groups.iter().map(|g| esc(g)).collect();
        put(alloc::format!("CATEGORIES:{}", g.join(",")));
    }
    if !c.photo.is_empty() {
        let mime = if c.photo_mime.is_empty() { "image/jpeg" } else { c.photo_mime.as_str() };
        let b64 = base64_encode(&c.photo);
        match v {
            Version::V3 => put(alloc::format!("PHOTO;ENCODING=b;TYPE={}:{}", mime.trim_start_matches("image/").to_ascii_uppercase(), b64)),
            Version::V4 => put(alloc::format!("PHOTO:data:{};base64,{}", mime, b64)),
        }
    }
    if !c.rev.is_empty() {
        put(alloc::format!("REV:{}", c.rev));
    }
    for x in &c.extra {
        put(x.clone());
    }
    if include_local {
        if c.book != "local" {
            put(alloc::format!("X-ANYOS-BOOK:{}", c.book));
        }
        if c.favorite {
            put("X-ANYOS-FAVORITE:1".into());
        }
        for s in &c.sync {
            put(alloc::format!("X-ANYOS-SYNC:{}|{}|{}", s.account, s.href, s.etag));
        }
    }
    put("END:VCARD".into());
    o
}

pub fn write_all(cs: &[Contact], v: Version) -> String {
    let mut o = String::new();
    for c in cs {
        o.push_str(&write(c, v, false));
    }
    o
}
