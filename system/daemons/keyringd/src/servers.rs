//! Servers whose certificate a user trusts although the check refused it.
//! An exception is for one user, one server and exactly one certificate. Every
//! program of that user may ask about one, but only the dialog of the system
//! may add one. Settings lists and removes them. The same holds for authorities that the user
//! adds, for example that of a company.

use crate::{hex, load, record_path, store, unhex, Failed};
use alloc::{format, string::String, vec::Vec};

/// Numbers that the kernel gives these programs.
const SETTINGS: u16 = 14;
const DIALOG: u16 = 17;
/// Names of programs have no dot here, so none can own this folder.
const FOLDER: &str = "tls.trust";
const NAME: &str = "servers";
/// A server may answer with different certificates on different ports.
const PER_SERVER: usize = 8;
const TOTAL: usize = 1000;
const AUTHORITIES: &str = "authorities";
const MAX_AUTHORITIES: usize = 16;

#[derive(Clone, PartialEq)]
struct Entry {
    host: String,
    sha256: String,
    /// Seconds since 1970, 0 for always.
    until: i64,
}

/// The answer to a request about servers, None for other requests.
pub fn handle<'a>(
    verb: &str,
    fields: &mut impl Iterator<Item = &'a str>,
    uid: u16,
    image: u16,
    master: &[u8; 32],
) -> Option<String> {
    let change = matches!(verb, "TRUST" | "UNTRUST" | "TRUSTLIST" | "ROOTADD" | "ROOTDEL");
    if !change && !matches!(verb, "TRUSTED" | "ROOTS") {
        return None;
    }
    // Programs that operate other windows never reach the dialog, so only a
    // person can add trust there.
    let add = matches!(verb, "TRUST" | "ROOTADD");
    if change && image != DIALOG && (add || image != SETTINGS) {
        return Some("ERR\tforbidden".into());
    }
    Some(answer(verb, fields, uid, master).unwrap_or_else(|| "ERR\tinvalid".into()))
}

fn answer<'a>(
    verb: &str,
    fields: &mut impl Iterator<Item = &'a str>,
    uid: u16,
    master: &[u8; 32],
) -> Option<String> {
    if verb.starts_with("ROOT") {
        return authorities(verb, fields, uid, master);
    }
    let Ok(mut entries) = read(uid, master) else { return Some(Failed::Unreadable.answer().into()) };
    if verb == "TRUSTLIST" {
        return Some(entries.iter().fold(String::from("OK"), |out, e| {
            format!("{out}\t{} {} {}", e.host, e.sha256, e.until)
        }));
    }
    let host = host(fields.next()?)?;
    if verb == "UNTRUST" {
        entries.retain(|e| e.host != host);
        return Some(write(uid, master, &entries));
    }
    let sha256 = fields.next().filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let sha256 = sha256.to_ascii_lowercase();
    if verb == "TRUSTED" {
        let known = entries.iter().any(|e| e.host == host && e.sha256 == sha256);
        return Some(if known { "OK" } else { "ERR\tnot_found" }.into());
    }
    let until = fields.next()?.parse::<i64>().ok().filter(|until| *until >= 0)?;
    entries.retain(|e| e.host != host || e.sha256 != sha256);
    while entries.iter().filter(|e| e.host == host).count() >= PER_SERVER {
        let oldest = entries.iter().position(|e| e.host == host)?;
        entries.remove(oldest);
    }
    if entries.len() >= TOTAL {
        return Some("ERR\tio".into());
    }
    entries.push(Entry { host, sha256, until });
    Some(write(uid, master, &entries))
}

/// Certificates of authorities in hexadecimal digits.
fn authorities<'a>(
    verb: &str,
    fields: &mut impl Iterator<Item = &'a str>,
    uid: u16,
    master: &[u8; 32],
) -> Option<String> {
    let aad = format!("{uid}\0{FOLDER}\0{AUTHORITIES}");
    let path = record_path(uid, FOLDER, AUTHORITIES);
    let Ok(text) = text(&path, master, &aad) else { return Some(Failed::Unreadable.answer().into()) };
    let mut list: Vec<String> = text.lines().map(String::from).collect();
    if verb == "ROOTS" {
        return Some(list.iter().fold(String::from("OK"), |out, der| format!("{out}\t{der}")));
    }
    let given = unhex(fields.next()?).filter(|der| (1..=8000).contains(&der.len()))?;
    if verb == "ROOTADD" {
        // Every program reads this list, so nothing unreadable gets in.
        let der = hex(&libtls::authority(&given)?.der);
        list.retain(|known| *known != der);
        if list.len() >= MAX_AUTHORITIES {
            return Some("ERR\tio".into());
        }
        list.push(der);
    } else {
        let given = hex(&given);
        list.retain(|known| *known != given);
    }
    let text = list.iter().fold(String::new(), |out, der| format!("{out}{der}\n"));
    let stored = store(&path, master, aad.as_bytes(), text.as_bytes());
    Some(if stored { "OK" } else { "ERR\tio" }.into())
}

/// A list, empty if there is none yet. Also if it is damaged: then nobody is
/// trusted, and the next change keeps the damaged one under another name.
fn text(path: &str, master: &[u8; 32], aad: &str) -> Result<String, Failed> {
    match load(path, master, aad.as_bytes()) {
        Err(Failed::Missing | Failed::Damaged) => Ok(String::new()),
        found => found.map(|text| String::from_utf8(text).unwrap_or_default()),
    }
}

fn host(text: &str) -> Option<String> {
    let name = text.trim_end_matches('.').to_ascii_lowercase();
    let good = |b: u8| b.is_ascii_alphanumeric() || b".-_:".contains(&b);
    (!name.is_empty() && name.len() <= 253 && name.bytes().all(good)).then_some(name)
}

fn aad(uid: u16) -> String {
    format!("{uid}\0{FOLDER}\0{NAME}")
}

/// The exceptions that still count. Without a clock only the lasting ones do.
fn read(uid: u16, master: &[u8; 32]) -> Result<Vec<Entry>, Failed> {
    let text = text(&record_path(uid, FOLDER, NAME), master, &aad(uid))?;
    let now = anyos_std::timezone::now_utc();
    Ok(text
        .lines()
        .filter_map(|line| {
            let mut parts = line.split(' ');
            let entry = Entry {
                host: parts.next()?.into(),
                sha256: parts.next()?.into(),
                until: parts.next()?.parse().ok()?,
            };
            (entry.until == 0 || now != 0 && now < entry.until).then_some(entry)
        })
        .collect())
}

fn write(uid: u16, master: &[u8; 32], entries: &[Entry]) -> String {
    let text = entries.iter().fold(String::new(), |out, e| format!("{out}{} {} {}\n", e.host, e.sha256, e.until));
    let stored = store(&record_path(uid, FOLDER, NAME), master, aad(uid).as_bytes(), text.as_bytes());
    if stored { "OK" } else { "ERR\tio" }.into()
}
