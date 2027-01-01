// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Internationalization (i18n) support for anyOS.
//!
//! The translations are JSON files, `/System/translations/{lang}.json`. The
//! build also stores them as sorted catalogues, `{lang}.cat`, in which a
//! program only looks up what it shows. If a catalogue is missing or a JSON
//! file was changed, the JSON file counts. English strings are used as keys,
//! so if no translation is found the original English text is returned.
//!
//! # Usage
//! ```ignore
//! use anyos_std::i18n;
//!
//! // Call once at startup (after anyui::init() for GUI apps)
//! i18n::init();
//!
//! // Translate strings — returns original if no translation found
//! let label = i18n::t("Save");   // → "Speichern" if lang=de
//! let lang  = i18n::lang();      // → "de"
//! ```
//!
//! # Language detection order
//! 1. `LANG` environment variable (e.g. `"de"`)
//! 2. `/System/settings/language.conf` file contents
//! 3. Fallback: `"en"`

use crate::catalog::Catalog;
use crate::hashmap::HashMap;
use crate::{env, fs, json};
use alloc::string::String;

mod languages;
pub use languages::{polish_month, CODES as LANG_CODES};

/// Drop-down labels and their stable IDs. English is built in.
pub fn language_choices() -> (String, alloc::vec::Vec<usize>) {
    languages::choices(|lang| fs::stat(&json_path(lang), &mut [0; 7]) == 0)
}

/// Path to the system-wide language preference file.
const LANG_CONF_PATH: &str = "/System/settings/language.conf";

/// Base directory for translation JSON files.
const TRANSLATIONS_DIR: &str = "/System/translations";

// ── Global state ─────────────────────────────────────────────────────────

enum Texts {
    Catalog(Catalog),
    Parsed(HashMap<String, String>),
}

static mut TRANSLATIONS: Option<Texts> = None;
static mut CURRENT_LANG: Option<String> = None;

// ── Public API ───────────────────────────────────────────────────────────

/// Detect the current language and load the corresponding translation file.
///
/// Call this once at program startup. For GUI apps, call after `anyui::init()`.
/// Safe to call multiple times (reloads translations).
pub fn init() {
    let lang = detect_language();
    // A program may still hold texts of the previous language as &'static str.
    unsafe { core::mem::forget(core::mem::replace(&mut *core::ptr::addr_of_mut!(TRANSLATIONS), None)) };

    // English is the default — no translation file needed
    if lang == "en" {
        unsafe {
            CURRENT_LANG = Some(String::from("en"));
            TRANSLATIONS = None;
        }
        return;
    }

    // What has no Swiss German wording yet appears in German.
    let fallback = if lang == "gsw" { Some("de") } else { None };
    let texts = load_catalog(&lang, fallback)
        .map(Texts::Catalog)
        .or_else(|| parse_translations(&lang, fallback).map(Texts::Parsed));

    unsafe {
        CURRENT_LANG = Some(String::from(lang.as_str()));
        TRANSLATIONS = texts;
    }
}

/// Named channel that tells resident programs about another language.
const CHANGE_CHANNEL: &str = "language";

/// The user chose another language. Only the desktop calls this.
pub fn announce(lang: &str) {
    let mut code = [0u8; 4];
    let n = lang.len().min(4);
    code[..n].copy_from_slice(&lang.as_bytes()[..n]);
    let channel = crate::ipc::evt_chan_create(CHANGE_CHANNEL);
    crate::ipc::evt_chan_emit(channel, &[1, u32::from_le_bytes(code), 0, 0, 0]);
}

/// For programs that run as long as the desktop, such as the Dock. All other
/// programs use the new language from their next start on.
pub struct Changes {
    channel: u32,
    subscriber: u32,
}

impl Changes {
    pub fn subscribe() -> Self {
        let channel = crate::ipc::evt_chan_create(CHANGE_CHANNEL);
        Changes { channel, subscriber: crate::ipc::evt_chan_subscribe(channel, 0) }
    }

    /// Load the new texts. True if texts on the screen need an update.
    pub fn apply(&self) -> bool {
        let mut event = [0u32; 5];
        let mut code = None;
        while crate::ipc::evt_chan_poll(self.channel, self.subscriber, &mut event) {
            code = Some(event[1].to_le_bytes());
        }
        let Some(code) = code else { return false };
        let end = code.iter().position(|&b| b == 0).unwrap_or(code.len());
        // The code becomes part of a file name.
        let Some(new) = core::str::from_utf8(&code[..end])
            .ok()
            .filter(|new| !new.is_empty() && new.bytes().all(|b| b.is_ascii_lowercase()))
        else {
            return false;
        };
        if new == lang() {
            return false;
        }
        env::set("LANG", new);
        init();
        true
    }
}

/// Translate a string. Returns the translated text if available, otherwise
/// returns the original English key unchanged.
///
/// If `init()` has not been called yet, always returns the key as-is.
#[inline]
pub fn t(key: &str) -> &str {
    unsafe {
        match &*core::ptr::addr_of!(TRANSLATIONS) {
            Some(Texts::Catalog(catalog)) => catalog.get(key),
            Some(Texts::Parsed(map)) => map.get(&String::from(key)).map(String::as_str),
            None => None,
        }
    }
    .unwrap_or(key)
}

/// A text whose German wording is part of the program. The other languages
/// come from the catalogue, Swiss German shows the German text without one.
pub fn either(en: &'static str, german: &'static str) -> &'static str {
    match (lang(), t(en)) {
        ("de", _) => german,
        ("gsw", text) if text == en => german,
        (_, text) => text,
    }
}

/// Translate the entries of a menu or list that are separated by `|`.
pub fn t_items(items: &str) -> String {
    let mut out = String::new();
    for (i, item) in items.split('|').enumerate() {
        if i > 0 {
            out.push('|');
        }
        out.push_str(t(item));
    }
    out
}

/// Translate a template and fill its `{}` places in order.
///
/// The whole sentence is one key, so a translation can phrase it freely.
pub fn tf(key: &str, args: &[&dyn core::fmt::Display]) -> String {
    use core::fmt::Write;
    let mut out = String::new();
    let mut args = args.iter();
    for (i, part) in t(key).split("{}").enumerate() {
        if i > 0 {
            if let Some(arg) = args.next() {
                let _ = write!(out, "{}", arg);
            }
        }
        out.push_str(part);
    }
    out
}

/// Translate a count. Only look up the additional form when the language
/// needs it. Fall back to the regular plural if the catalogue lacks it.
pub fn count(n: u64, one: &str, few: &str, many: &str) -> String {
    let key = crate::quantity::count_key(n, lang(), one, few, many);
    let key = if key == few && t(key) == key { many } else { key };
    tf(key, &[&n])
}

/// The name to show for an entry of the folder `dir`. Programs and folders of
/// the system appear in the language of the user, without ".app".
pub fn shown_name<'a>(dir: &str, name: &'a str, is_dir: bool) -> &'a str {
    if !is_dir {
        return name;
    }
    match crate::names::key(dir, name) {
        Some(key) => t(key),
        None => name.strip_suffix(".app").unwrap_or(name),
    }
}

/// Returns the current language code (e.g. `"en"`, `"de"`, `"fr"`, `"it"`, `"gsw"`).
///
/// Returns `"en"` if `init()` has not been called.
pub fn lang() -> &'static str {
    unsafe {
        if let Some(ref l) = CURRENT_LANG {
            return l.as_str();
        }
    }
    "en"
}

/// The size of a file for people to read, "1.2 MB" or "1,2 MB".
pub fn size(bytes: u64) -> String {
    crate::quantity::size(bytes, lang())
}

/// A number with one place after the mark, given in tenths.
pub fn decimal(tenths: u64) -> String {
    crate::quantity::decimal(tenths, lang())
}

/// The day of a local time for people to read.
pub fn date(time: &crate::timezone::DateTime) -> String {
    crate::quantity::date(time.year, time.month, time.day, lang())
}

/// The day of a date without its year, "24. Dez" or "24 Dec".
pub fn day_and_month(time: &crate::timezone::DateTime) -> String {
    let dot = if matches!(lang(), "de" | "gsw") { "." } else { "" };
    alloc::format!("{}{} {}", time.day, dot, month_short(time.month))
}

/// The number of a day in front of the name of its month. Only the first day
/// is an ordinal in French and Italian.
pub fn day_of_month(day: u32) -> String {
    match (lang(), day) {
        ("fr", 1) => "1er".into(),
        ("it", 1) => "1º".into(),
        _ => alloc::format!("{day}"),
    }
}

/// The first letters of a month. In French, some months need four.
pub fn month_short(month: u32) -> String {
    const MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September",
        "October", "November", "December",
    ];
    let name = t(MONTHS[(month as usize).saturating_sub(1).min(11)]);
    match lang() {
        "fr" => name.to_lowercase().chars().take(if matches!(month, 1 | 2 | 6 | 7) { 4 } else { 3 }).collect(),
        "it" | "es" | "pl" => name.to_lowercase().chars().take(3).collect(),
        _ => name.chars().take(3).collect(),
    }
}

/// A stored time, "2026-12-24 08:15:30", for people to read.
pub fn stored_time(text: &str) -> String {
    crate::quantity::stored_time(text, lang())
}

/// The day and the time of day, "24.12.2026 08:15".
pub fn date_time(time: &crate::timezone::DateTime) -> String {
    alloc::format!("{} {:02}:{:02}", date(time), time.hour, time.minute)
}

// ── Internal helpers ─────────────────────────────────────────────────────

/// Detect language from environment variable or config file.
fn detect_language() -> String {
    // 1. Check LANG environment variable
    let mut buf = [0u8; 32];
    let len = env::get("LANG", &mut buf);
    if len != u32::MAX && len > 0 && len < 32 {
        if let Ok(s) = core::str::from_utf8(&buf[..len as usize]) {
            let s = s.trim();
            if !s.is_empty() {
                return String::from(s);
            }
        }
    }

    // 2. Check language.conf file
    if let Ok(content) = fs::read_to_string(LANG_CONF_PATH) {
        let s = content.trim();
        if !s.is_empty() {
            return String::from(s);
        }
    }

    // 3. Fallback
    String::from("en")
}

fn json_path(lang: &str) -> String {
    alloc::format!("{}/{}.json", TRANSLATIONS_DIR, lang)
}

fn load_catalog(lang: &str, fallback: Option<&str>) -> Option<Catalog> {
    let size = |lang: &str| {
        let mut stat = [0u32; 7];
        (fs::stat(&json_path(lang), &mut stat) == 0).then_some(stat[1])
    };
    let own = size(lang)?;
    let other = fallback.map_or(Some(0), size)?;
    let bytes = fs::read_to_vec(&alloc::format!("{}/{}.cat", TRANSLATIONS_DIR, lang)).ok()?;
    Catalog::new(bytes, own, other)
}

fn parse_translations(lang: &str, fallback: Option<&str>) -> Option<HashMap<String, String>> {
    let own = load_translations(&json_path(lang));
    let Some(mut all) = fallback.and_then(|other| load_translations(&json_path(other))) else {
        return own;
    };
    for (key, text) in own.iter().flat_map(|own| own.iter()) {
        all.insert(key.clone(), text.clone());
    }
    Some(all)
}

/// Load translations from a JSON file. Returns None if the file can't be
/// read or parsed, or if it contains no entries.
fn load_translations(path: &str) -> Option<HashMap<String, String>> {
    let content = fs::read_to_string(path).ok()?;
    let val = json::Value::parse(&content).ok()?;

    let obj = match &val {
        json::Value::Object(o) => o,
        _ => return None,
    };

    let mut map = HashMap::new();
    for (key, value) in obj.iter() {
        if let json::Value::String(s) = value {
            map.insert(String::from(key), String::from(s.as_str()));
        }
    }

    if map.len() == 0 {
        None
    } else {
        Some(map)
    }
}
