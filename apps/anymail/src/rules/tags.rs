// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Local colour tags per message (`<base_dir>/tags.json`, keyed by Message-ID,
//! so a tag survives moves between folders).

use alloc::collections::BTreeMap;
use anyos_std::json::Value;
use anyos_std::String;

static mut TAGS: Option<BTreeMap<String, String>> = None;

fn map() -> &'static mut BTreeMap<String, String> {
    // SAFETY: anyMail's UI is single-threaded; only the UI thread touches this.
    unsafe {
        let slot = &mut *core::ptr::addr_of_mut!(TAGS);
        if slot.is_none() {
            *slot = Some(load(&crate::app().base_dir));
        }
        slot.as_mut().unwrap()
    }
}

fn path(base: &str) -> String {
    alloc::format!("{}/tags.json", base)
}

fn load(base: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    if let Ok(text) = anyos_std::fs::read_to_string(&path(base)) {
        if let Ok(v) = Value::parse(&text) {
            if let Some(o) = v.as_object() {
                for (k, val) in o.iter() {
                    if let Some(s) = val.as_str() {
                        m.insert(String::from(k), String::from(s));
                    }
                }
            }
        }
    }
    m
}

fn save() {
    let mut o = Value::new_object();
    for (k, v) in map().iter() {
        o.set(k, v.as_str().into());
    }
    let _ = anyos_std::fs::write_bytes(&path(&crate::app().base_dir), o.to_json_string().as_bytes());
}

/// Name of the tag of a message.
pub(crate) fn name_of(message_id: &str) -> Option<&'static str> {
    if message_id.is_empty() {
        return None;
    }
    map().get(message_id).map(|s| s.as_str())
}

/// Display colour (ARGB) of a tag name.
pub(crate) fn color(name: &str) -> u32 {
    match name {
        "red" => 0xFFE5534B,
        "orange" => 0xFFE8912D,
        "yellow" => 0xFFD4B106,
        "green" => 0xFF3FB950,
        "blue" => 0xFF4C9AFF,
        "purple" => 0xFFA371F7,
        _ => 0xFF8B949E,
    }
}

pub(crate) fn color_of(message_id: &str) -> Option<u32> {
    name_of(message_id).map(color)
}

pub(crate) fn set(message_id: &str, tag: Option<&str>) {
    if message_id.is_empty() {
        return;
    }
    match tag {
        Some(t) => {
            map().insert(String::from(message_id), String::from(t));
        }
        None => {
            map().remove(message_id);
        }
    }
    save();
}
