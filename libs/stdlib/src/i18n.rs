// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Internationalization (i18n) support for anyOS.
//!
//! Provides a simple translation system based on JSON files stored in
//! `/System/translations/{lang}.json`. English strings are used as keys,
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

use crate::hashmap::HashMap;
use crate::{env, fs, json};
use alloc::string::String;

/// Path to the system-wide language preference file.
const LANG_CONF_PATH: &str = "/System/settings/language.conf";

/// Base directory for translation JSON files.
const TRANSLATIONS_DIR: &str = "/System/translations";

// ── Global state ─────────────────────────────────────────────────────────

static mut TRANSLATIONS: Option<HashMap<String, String>> = None;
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

    // Load translation file
    let path = alloc::format!("{}/{}.json", TRANSLATIONS_DIR, lang);
    let map = load_translations(&path);

    unsafe {
        CURRENT_LANG = Some(String::from(lang.as_str()));
        TRANSLATIONS = map;
    }
}

/// Translate a string. Returns the translated text if available, otherwise
/// returns the original English key unchanged.
///
/// If `init()` has not been called yet, always returns the key as-is.
#[inline]
pub fn t(key: &str) -> &str {
    unsafe {
        if let Some(ref map) = TRANSLATIONS {
            if let Some(val) = map.get(&String::from(key)) {
                return val.as_str();
            }
        }
    }
    key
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
