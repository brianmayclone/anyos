// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Multiple signatures per account.
//!
//! They are stored in the existing `Account::signature` string so no storage
//! schema changes. Older versions kept a single signature (HTML or plain
//! text) there; such a value is read as one signature that is the default.
//! A set is written as JSON: `{"anymail_signatures":1,"default":0,"items":[{"name":..,"body":..}]}`
//! where `body` is HTML (images embedded as `data:` URIs) or plain text.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::json::Value;

#[derive(Clone)]
pub(crate) struct Sig {
    pub name: String,
    pub body: String,
}

#[derive(Clone, Default)]
pub(crate) struct SigSet {
    pub items: Vec<Sig>,
    /// Signature used for new messages (`None` = no automatic signature).
    pub default: Option<usize>,
}

impl SigSet {
    /// Parse the stored value. `legacy_name` names a pre-existing single signature.
    pub fn parse(raw: &str, legacy_name: &str) -> SigSet {
        let t = raw.trim();
        if t.is_empty() {
            return SigSet::default();
        }
        if t.starts_with('{') {
            if let Ok(v) = Value::parse(t) {
                if v["anymail_signatures"].as_i64().is_some() {
                    let mut set = SigSet::default();
                    if let Some(arr) = v["items"].as_array() {
                        for it in arr {
                            set.items.push(Sig {
                                name: String::from(it["name"].as_str().unwrap_or("")),
                                body: String::from(it["body"].as_str().unwrap_or("")),
                            });
                        }
                    }
                    let d = v["default"].as_i64().unwrap_or(-1);
                    set.default = if d >= 0 && (d as usize) < set.items.len() {
                        Some(d as usize)
                    } else {
                        None
                    };
                    return set;
                }
            }
        }
        SigSet {
            items: alloc::vec![Sig {
                name: String::from(legacy_name),
                body: String::from(raw),
            }],
            default: Some(0),
        }
    }

    pub fn serialize(&self) -> String {
        if self.items.is_empty() {
            return String::new();
        }
        let mut obj = Value::new_object();
        obj.set("anymail_signatures", (1i64).into());
        obj.set(
            "default",
            (self.default.map(|d| d as i64).unwrap_or(-1)).into(),
        );
        let mut arr = Value::new_array();
        for s in &self.items {
            let mut o = Value::new_object();
            o.set("name", s.name.as_str().into());
            o.set("body", s.body.as_str().into());
            arr.push(o);
        }
        obj.set("items", arr);
        obj.to_json_string()
    }

    /// Dropdown "none|name1|name2…" (`|` can't occur inside names).
    pub fn dropdown_items(&self, none_label: &str) -> String {
        let mut s = String::from(none_label);
        for it in &self.items {
            s.push('|');
            let name = if it.name.trim().is_empty() { "-" } else { it.name.as_str() };
            s.push_str(&name.replace('|', "/"));
        }
        s
    }

    /// Dropdown index (0 = none) of the default signature.
    pub fn default_choice(&self) -> usize {
        self.default.map(|d| d + 1).unwrap_or(0)
    }

    /// True if the body has visible content.
    pub fn is_blank(body: &str) -> bool {
        body.trim().is_empty()
    }
}
