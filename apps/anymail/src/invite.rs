// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Answering calendar invitations (iTIP REPLY by mail).

use alloc::string::String;
use anyos_std::format;

use crate::mail::compose;
use crate::mail::ical::{self, Answer, Invite};
use crate::mail::rfc2822::{self, EmailAddress};
use crate::{app, set_status};

fn t(s: &str) -> &str {
    anyos_std::i18n::t(s)
}

/// The account a message was addressed to (falls back to the current one).
pub(crate) fn account_for(to: &[EmailAddress], cc: &[EmailAddress]) -> usize {
    let a = app();
    for (i, acc) in a.config.accounts.iter().enumerate() {
        for (_, addr) in acc.sender_identities() {
            if to.iter().chain(cc.iter()).any(|x| x.address.eq_ignore_ascii_case(&addr)) {
                return i;
            }
        }
    }
    a.current_account.min(a.config.accounts.len().saturating_sub(1))
}

/// Send the answer to the organizer. `sender` is used when the invitation
/// names no organizer.
pub(crate) fn answer(account_idx: usize, inv: &Invite, sender: &EmailAddress, to: &[EmailAddress], how: Answer) {
    let a = app();
    let Some(account) = a.config.accounts.get(account_idx).cloned() else { return };
    // The attendee entry the organizer knows: the address the invitation went to.
    let me = to
        .iter()
        .find(|x| account.sender_identities().iter().any(|(_, addr)| addr.eq_ignore_ascii_case(&x.address)))
        .map(|x| x.address.clone())
        .unwrap_or_else(|| account.email.clone());
    let organizer = if inv.organizer.contains('@') { inv.organizer.clone() } else { sender.address.clone() };
    let now = crate::outbox::now();
    let stamp = {
        let s = rfc2822::from_epoch(anyos_std::timezone::now_utc());
        format!("{}{}{}T{}{}{}Z", &s[0..4], &s[5..7], &s[8..10], &s[11..13], &s[14..16], &s[17..19])
    };
    let ics = ical::build_reply(inv, &me, &account.display_name, how, &stamp);
    let from = EmailAddress::with_name(&account.display_name, &me);
    let subject = format!("{}: {}", t(how.subject_prefix()), inv.summary);
    let data = compose::build_simple(
        &from,
        &[EmailAddress::new(&organizer)],
        &subject,
        &[],
        "text/calendar; method=REPLY; charset=UTF-8",
        &ics,
    );
    match crate::outbox::send_quiet(&account, &organizer, &data) {
        Ok(()) => set_status(&format!("{}: {}", t("Answer sent"), t(how.subject_prefix()))),
        Err(e) => set_status(&format!("{}: {}", t("Send failed"), e)),
    }
}

/// Short text for the banner.
pub(crate) fn banner_title(inv: &Invite) -> String {
    let what = match inv.method.as_str() {
        "CANCEL" => t("Cancelled meeting"),
        "REPLY" => t("Answer to an invitation"),
        _ => t("Invitation"),
    };
    format!("{}: {}", what, if inv.summary.is_empty() { t("(No subject)") } else { &inv.summary })
}
