// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! What the filters did (`filterlog.json`, newest last) and the list of
//! already redirected messages (`filter_sent.json`).

use anyos_std::json::Value;
use anyos_std::{String, Vec};

const MAX_LOG: usize = 300;
const MAX_SENT: usize = 5000;

#[derive(Clone, Default)]
pub(crate) struct Entry {
    pub(crate) time: String,
    pub(crate) rule: String,
    pub(crate) account_id: String,
    pub(crate) folder: String,
    pub(crate) message_id: String,
    pub(crate) subject: String,
    /// Target folder if the message was moved.
    pub(crate) moved_to: String,
    /// Target account id when the message went to another account.
    pub(crate) moved_account: String,
    /// Copies made ("folder (account)", comma separated).
    pub(crate) copied: String,
    /// Flag bits the filter set.
    pub(crate) flags: u32,
    pub(crate) tag: String,
    pub(crate) redirected: String,
}

impl Entry {
    pub(crate) fn undoable(&self) -> bool {
        !self.message_id.is_empty()
            && self.moved_account.is_empty()
            && (!self.moved_to.is_empty() || self.flags != 0 || !self.tag.is_empty())
    }

    pub(crate) fn describe(&self) -> String {
        let t = anyos_std::i18n::t;
        let mut parts: Vec<String> = Vec::new();
        if !self.moved_to.is_empty() {
            let acc = crate::app().config.accounts.iter().find(|a| a.id == self.moved_account).map(|a| a.label());
            match acc {
                Some(l) => parts.push(alloc::format!("{} {} ({})", t("Move to"), self.moved_to, l)),
                None => parts.push(alloc::format!("{} {}", t("Move to"), self.moved_to)),
            }
        }
        if !self.copied.is_empty() {
            parts.push(alloc::format!("{} {}", t("Copy to"), self.copied));
        }
        if self.flags & 1 != 0 {
            parts.push(String::from(t("Mark as read")));
        }
        if self.flags & 4 != 0 {
            parts.push(String::from(t("Star")));
        }
        if !self.tag.is_empty() {
            parts.push(alloc::format!("{} {}", t("Tag"), self.tag));
        }
        if !self.redirected.is_empty() {
            parts.push(alloc::format!("{} {}", t("Redirect to"), self.redirected));
        }
        parts.join(", ")
    }
}

fn log_path(base: &str) -> String {
    alloc::format!("{}/filterlog.json", base)
}

fn sent_path(base: &str) -> String {
    alloc::format!("{}/filter_sent.json", base)
}

pub(crate) fn load(base: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let Ok(text) = anyos_std::fs::read_to_string(&log_path(base)) else { return out };
    let Ok(v) = Value::parse(&text) else { return out };
    let Some(arr) = v.as_array() else { return out };
    for e in arr {
        let s = |k: &str| String::from(e[k].as_str().unwrap_or(""));
        out.push(Entry {
            time: s("time"),
            rule: s("rule"),
            account_id: s("account"),
            folder: s("folder"),
            message_id: s("mid"),
            subject: s("subject"),
            moved_to: s("moved"),
            moved_account: s("macct"),
            copied: s("copied"),
            flags: e["flags"].as_i64().unwrap_or(0).max(0) as u32,
            tag: s("tag"),
            redirected: s("redirect"),
        });
    }
    out
}

pub(crate) fn save(base: &str, entries: &[Entry]) {
    let mut arr = Value::new_array();
    let start = entries.len().saturating_sub(MAX_LOG);
    for e in &entries[start..] {
        let mut o = Value::new_object();
        o.set("time", e.time.as_str().into());
        o.set("rule", e.rule.as_str().into());
        o.set("account", e.account_id.as_str().into());
        o.set("folder", e.folder.as_str().into());
        o.set("mid", e.message_id.as_str().into());
        o.set("subject", e.subject.as_str().into());
        o.set("moved", e.moved_to.as_str().into());
        o.set("macct", e.moved_account.as_str().into());
        o.set("copied", e.copied.as_str().into());
        o.set("flags", (e.flags as i64).into());
        o.set("tag", e.tag.as_str().into());
        o.set("redirect", e.redirected.as_str().into());
        arr.push(o);
    }
    let _ = anyos_std::fs::write_bytes(&log_path(base), arr.to_json_string().as_bytes());
}

pub(crate) fn append(base: &str, new: Vec<Entry>) {
    if new.is_empty() {
        return;
    }
    let mut all = load(base);
    all.extend(new);
    save(base, &all);
}

fn sent_load(base: &str) -> Vec<String> {
    let Ok(text) = anyos_std::fs::read_to_string(&sent_path(base)) else { return Vec::new() };
    let Ok(v) = Value::parse(&text) else { return Vec::new() };
    v.as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// Key identifying "this message was already redirected to this address".
pub(crate) fn sent_key(message_id: &str, addr: &str) -> String {
    alloc::format!("{}|{}", message_id, addr.to_lowercase())
}

pub(crate) fn already_redirected(base: &str, key: &str) -> bool {
    sent_load(base).iter().any(|k| k == key)
}

pub(crate) fn mark_redirected(base: &str, keys: &[String]) {
    if keys.is_empty() {
        return;
    }
    let mut all = sent_load(base);
    all.extend(keys.iter().cloned());
    let start = all.len().saturating_sub(MAX_SENT);
    let mut arr = Value::new_array();
    for k in &all[start..] {
        arr.push(k.as_str().into());
    }
    let _ = anyos_std::fs::write_bytes(&sent_path(base), arr.to_json_string().as_bytes());
}
