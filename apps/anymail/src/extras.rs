// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! State of the mail-pro features that is not part of the account
//! configuration: undo-send delay, scheduled messages (outbox), snoozed
//! messages and the out-of-office responder with its answered senders.
//!
//! Everything lives in `extras.json` in the mail store; the bodies of queued
//! messages are kept as `outbox/<id>.eml` files next to it.

use anyos_std::json::Value;
use anyos_std::{format, String, Vec};

/// Seconds a sent message is held back so that the send can be undone.
pub(crate) const UNDO_CHOICES: [u32; 5] = [0, 5, 10, 20, 30];
/// A sender gets at most one out-of-office answer within this time.
pub(crate) const REPLY_PAUSE_SECS: i64 = 7 * 86400;

/// Out-of-office responder of one account.
#[derive(Clone, Default)]
pub(crate) struct Vacation {
    pub(crate) account_id: String,
    pub(crate) enabled: bool,
    /// `YYYY-MM-DD`, empty = no limit.
    pub(crate) from: String,
    pub(crate) to: String,
    pub(crate) subject: String,
    pub(crate) body: String,
}

/// Sender that already got the out-of-office answer.
#[derive(Clone)]
pub(crate) struct Replied {
    pub(crate) account_id: String,
    pub(crate) sender: String,
    pub(crate) at: i64,
}

/// Message that is hidden from its folder until `until`.
#[derive(Clone)]
pub(crate) struct Snoozed {
    pub(crate) account_id: String,
    pub(crate) folder: String,
    pub(crate) uid: u32,
    pub(crate) until: i64,
    pub(crate) subject: String,
}

/// Message waiting in the outbox.
#[derive(Clone)]
pub(crate) struct Queued {
    pub(crate) id: u32,
    pub(crate) account_id: String,
    /// Moment (epoch of the local clock) at which it is handed to the server.
    pub(crate) send_at: i64,
    /// Envelope recipients (to, cc and bcc).
    pub(crate) recipients: Vec<String>,
    /// Bcc addresses (Exchange needs them in the headers).
    pub(crate) bcc: Vec<String>,
    pub(crate) has_attach: bool,
    pub(crate) subject: String,
    pub(crate) to_text: String,
    /// The user asked for a send time (not just the undo delay).
    pub(crate) scheduled: bool,
    pub(crate) error: String,
    /// Earliest next attempt after a failure.
    pub(crate) retry_at: i64,
}

#[derive(Default)]
pub(crate) struct Extras {
    pub(crate) undo_secs: u32,
    pub(crate) vacations: Vec<Vacation>,
    pub(crate) replied: Vec<Replied>,
    pub(crate) snoozed: Vec<Snoozed>,
    pub(crate) queue: Vec<Queued>,
    pub(crate) next_id: u32,
    path: String,
    dir: String,
}

static mut EXTRAS: Option<Extras> = None;

/// The loaded store (after [`init`]).
pub(crate) fn get() -> &'static mut Extras {
    unsafe {
        let slot = &mut *core::ptr::addr_of_mut!(EXTRAS);
        slot.get_or_insert_with(Extras::default)
    }
}

pub(crate) fn init(base_dir: &str) {
    let mut e = Extras {
        undo_secs: 10,
        next_id: 1,
        path: format!("{}/extras.json", base_dir),
        dir: format!("{}/outbox", base_dir),
        ..Default::default()
    };
    if let Ok(text) = anyos_std::fs::read_to_string(&e.path) {
        if let Ok(v) = Value::parse(&text) {
            e.load(&v);
        }
    }
    let _ = anyos_std::fs::mkdir(&e.dir);
    unsafe {
        *core::ptr::addr_of_mut!(EXTRAS) = Some(e);
    }
}

fn s(v: &Value, key: &str) -> String {
    String::from(v[key].as_str().unwrap_or(""))
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str()).map(String::from).collect())
        .unwrap_or_default()
}

fn str_array(list: &[String]) -> Value {
    let mut a = Value::new_array();
    for x in list {
        a.push(x.as_str().into());
    }
    a
}

impl Extras {
    fn load(&mut self, v: &Value) {
        self.undo_secs = v["undo_secs"].as_i64().unwrap_or(10).clamp(0, 120) as u32;
        self.next_id = v["next_id"].as_i64().unwrap_or(1).max(1) as u32;
        if let Some(a) = v["vacations"].as_array() {
            for x in a {
                self.vacations.push(Vacation {
                    account_id: s(x, "account"),
                    enabled: x["enabled"].as_bool().unwrap_or(false),
                    from: s(x, "from"),
                    to: s(x, "to"),
                    subject: s(x, "subject"),
                    body: s(x, "body"),
                });
            }
        }
        if let Some(a) = v["replied"].as_array() {
            for x in a {
                self.replied.push(Replied {
                    account_id: s(x, "account"),
                    sender: s(x, "sender"),
                    at: x["at"].as_i64().unwrap_or(0),
                });
            }
        }
        if let Some(a) = v["snoozed"].as_array() {
            for x in a {
                self.snoozed.push(Snoozed {
                    account_id: s(x, "account"),
                    folder: s(x, "folder"),
                    uid: x["uid"].as_i64().unwrap_or(0) as u32,
                    until: x["until"].as_i64().unwrap_or(0),
                    subject: s(x, "subject"),
                });
            }
        }
        if let Some(a) = v["queue"].as_array() {
            for x in a {
                self.queue.push(Queued {
                    id: x["id"].as_i64().unwrap_or(0) as u32,
                    account_id: s(x, "account"),
                    send_at: x["send_at"].as_i64().unwrap_or(0),
                    recipients: strings(x, "recipients"),
                    bcc: strings(x, "bcc"),
                    has_attach: x["has_attach"].as_bool().unwrap_or(false),
                    subject: s(x, "subject"),
                    to_text: s(x, "to"),
                    scheduled: x["scheduled"].as_bool().unwrap_or(false),
                    error: s(x, "error"),
                    retry_at: x["retry_at"].as_i64().unwrap_or(0),
                });
            }
        }
    }

    pub(crate) fn save(&self) {
        let mut o = Value::new_object();
        o.set("undo_secs", (self.undo_secs as i64).into());
        o.set("next_id", (self.next_id as i64).into());
        let mut vac = Value::new_array();
        for x in &self.vacations {
            let mut e = Value::new_object();
            e.set("account", x.account_id.as_str().into());
            e.set("enabled", x.enabled.into());
            e.set("from", x.from.as_str().into());
            e.set("to", x.to.as_str().into());
            e.set("subject", x.subject.as_str().into());
            e.set("body", x.body.as_str().into());
            vac.push(e);
        }
        o.set("vacations", vac);
        let mut rep = Value::new_array();
        for x in &self.replied {
            let mut e = Value::new_object();
            e.set("account", x.account_id.as_str().into());
            e.set("sender", x.sender.as_str().into());
            e.set("at", x.at.into());
            rep.push(e);
        }
        o.set("replied", rep);
        let mut sn = Value::new_array();
        for x in &self.snoozed {
            let mut e = Value::new_object();
            e.set("account", x.account_id.as_str().into());
            e.set("folder", x.folder.as_str().into());
            e.set("uid", (x.uid as i64).into());
            e.set("until", x.until.into());
            e.set("subject", x.subject.as_str().into());
            sn.push(e);
        }
        o.set("snoozed", sn);
        let mut q = Value::new_array();
        for x in &self.queue {
            let mut e = Value::new_object();
            e.set("id", (x.id as i64).into());
            e.set("account", x.account_id.as_str().into());
            e.set("send_at", x.send_at.into());
            e.set("recipients", str_array(&x.recipients));
            e.set("bcc", str_array(&x.bcc));
            e.set("has_attach", x.has_attach.into());
            e.set("subject", x.subject.as_str().into());
            e.set("to", x.to_text.as_str().into());
            e.set("scheduled", x.scheduled.into());
            e.set("error", x.error.as_str().into());
            e.set("retry_at", x.retry_at.into());
            q.push(e);
        }
        o.set("queue", q);
        let tmp = format!("{}.tmp", self.path);
        if anyos_std::fs::write_bytes(&tmp, o.to_json_string_pretty().as_bytes()).is_ok() {
            let _ = anyos_std::fs::unlink(&self.path);
            let _ = anyos_std::fs::rename(&tmp, &self.path);
        }
    }

    pub(crate) fn vacation(&self, account_id: &str) -> Option<&Vacation> {
        self.vacations.iter().find(|v| v.account_id == account_id)
    }

    pub(crate) fn set_vacation(&mut self, v: Vacation) {
        match self.vacations.iter_mut().find(|x| x.account_id == v.account_id) {
            Some(slot) => *slot = v,
            None => self.vacations.push(v),
        }
    }

    /// True if `sender` was answered less than a week ago.
    pub(crate) fn recently_replied(&self, account_id: &str, sender: &str, now: i64) -> bool {
        self.replied.iter().any(|r| {
            r.account_id == account_id && r.sender.eq_ignore_ascii_case(sender) && now - r.at < REPLY_PAUSE_SECS
        })
    }

    pub(crate) fn note_replied(&mut self, account_id: &str, sender: &str, now: i64) {
        self.replied.retain(|r| now - r.at < REPLY_PAUSE_SECS);
        self.replied.push(Replied { account_id: String::from(account_id), sender: String::from(sender), at: now });
    }

    pub(crate) fn is_snoozed(&self, account_id: &str, folder: &str, uid: u32) -> bool {
        self.snoozed.iter().any(|x| x.uid == uid && x.account_id == account_id && x.folder == folder)
    }

    // ── Outbox files ─────────────────────────────────────────────────

    fn file(&self, id: u32) -> String {
        format!("{}/{}.eml", self.dir, id)
    }

    /// Store the message and queue it. Returns the queue id.
    pub(crate) fn enqueue(&mut self, mut q: Queued, data: &[u8]) -> Option<u32> {
        let id = self.next_id;
        self.next_id += 1;
        q.id = id;
        let _ = anyos_std::fs::mkdir(&self.dir);
        if anyos_std::fs::write_bytes(&self.file(id), data).is_err() {
            return None;
        }
        self.queue.push(q);
        self.save();
        Some(id)
    }

    pub(crate) fn queued_data(&self, id: u32) -> Option<Vec<u8>> {
        anyos_std::fs::read_to_vec(&self.file(id)).ok()
    }

    pub(crate) fn remove_queued(&mut self, id: u32) {
        self.queue.retain(|q| q.id != id);
        let _ = anyos_std::fs::unlink(&self.file(id));
        self.save();
    }
}
