// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Recipient labels for the message list and printable message headers.

use crate::mail::{message::FullMessage, rfc2822::EmailAddress};
use alloc::{format, string::String};

pub(super) fn format_to_list(addrs: &[EmailAddress]) -> String {
    let mut s = String::new();
    for (i, a) in addrs.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(a.display_short());
    }
    if s.is_empty() {
        s.push_str(anyos_std::i18n::t("(none)"));
    }
    s
}

/// Header block shown above the body.
pub(super) fn header_text(full: &FullMessage) -> String {
    let t = anyos_std::i18n::t;
    let s = &full.summary;
    let mut h = format!(
        "{}: {}\n{}: {}\n",
        t("From"),
        s.from.to_header_string(),
        t("To"),
        format_to_list(&s.to)
    );
    if !full.cc.is_empty() {
        h.push_str(&format!("{}: {}\n", t("Cc"), format_to_list(&full.cc)));
    }
    h.push_str(&format!(
        "{}: {}\n{}: {}",
        t("Subject"),
        s.subject,
        t("Date"),
        crate::dates::shown(&s.date)
    ));
    if !full.attachments.is_empty() {
        h.push_str(&format!(
            "\n{}: {} {}",
            t("Attachments"),
            full.attachments.len(),
            t("attachment(s)")
        ));
    }
    h
}
