// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! "Unsubscribe" for newsletters (`List-Unsubscribe`, RFC 2369 / RFC 8058).
//!
//! Order of preference: one-click POST (the server confirms by itself), then
//! the `mailto:` address, then the web page in the browser.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::format;

use crate::mail::compose;
use crate::mail::rfc2822::EmailAddress;
use crate::{app, link, set_status};

fn t(s: &str) -> &str {
    anyos_std::i18n::t(s)
}

#[derive(Clone, Default, Debug)]
pub(crate) struct Targets {
    pub(crate) mailto: Option<String>,
    pub(crate) web: Option<String>,
    /// `List-Unsubscribe-Post: List-Unsubscribe=One-Click` and an https target.
    pub(crate) one_click: bool,
}

impl Targets {
    pub(crate) fn any(&self) -> bool {
        self.mailto.is_some() || self.web.is_some()
    }
}

/// Split the header value `<mailto:...>, <https://...>` into its targets.
pub(crate) fn parse(header: &str, post: &str) -> Targets {
    let mut t = Targets::default();
    let mut rest = header;
    while let Some(start) = rest.find('<') {
        let Some(len) = rest[start + 1..].find('>') else { break };
        let item = rest[start + 1..start + 1 + len].trim();
        rest = &rest[start + 1 + len + 1..];
        let lower = link::ascii_lower(item);
        if lower.starts_with("mailto:") {
            if t.mailto.is_none() {
                t.mailto = Some(String::from(item));
            }
        } else if lower.starts_with("https://") || lower.starts_with("http://") {
            if t.web.is_none() {
                t.web = Some(String::from(item));
            }
        }
    }
    let one = link::ascii_lower(post).contains("list-unsubscribe=one-click");
    t.one_click = one && t.web.as_deref().map_or(false, |w| link::ascii_lower(w).starts_with("https://"));
    t
}

/// Ask, then unsubscribe from the mailing list of `sender`.
pub(crate) fn start(account_idx: usize, sender: &str, targets: Targets) {
    if !targets.any() {
        return;
    }
    let how = if targets.one_click {
        t("The sender is asked to remove you from the list right away.")
    } else if targets.mailto.is_some() {
        t("An unsubscribe message is sent to the list.")
    } else {
        t("The unsubscribe page of the sender opens in the browser.")
    };
    let text = format!("{} {}\n\n{}", t("Unsubscribe from the mailing list of"), sender, how);
    crate::dialogs::ask(t("Unsubscribe"), &text, t("Unsubscribe"), move || run(account_idx, &targets));
}

fn run(account_idx: usize, targets: &Targets) {
    if targets.one_click {
        if let Some(url) = &targets.web {
            let _ = libhttp_client::init();
            let ok = libhttp_client::post(url, b"List-Unsubscribe=One-Click", "application/x-www-form-urlencoded").is_some()
                && (200..300).contains(&libhttp_client::last_status());
            if ok {
                set_status(t("Unsubscribed (the sender confirmed the request)."));
                return;
            }
        }
    }
    if let Some(m) = targets.mailto.as_deref().and_then(link::parse_mailto) {
        if send_mailto(account_idx, &m).is_ok() {
            return;
        }
    }
    if let Some(url) = &targets.web {
        anyos_std::process::launch_app("/Applications/Surf.app", &anyos_std::format!("Surf {}", url));
        set_status(t("Unsubscribe page opened in the browser."));
    }
}

fn send_mailto(account_idx: usize, m: &link::Mailto) -> Result<(), ()> {
    let a = app();
    let account = a.config.accounts.get(account_idx).ok_or(())?.clone();
    let to: Vec<EmailAddress> = m.to.split(',').map(|x| EmailAddress::new(x.trim())).filter(|x| x.address.contains('@')).collect();
    if to.is_empty() {
        return Err(());
    }
    let subject = if m.subject.trim().is_empty() { "unsubscribe" } else { m.subject.trim() };
    let body = if m.body.trim().is_empty() { "unsubscribe" } else { m.body.trim() };
    let from = EmailAddress::with_name(&account.display_name, &account.email);
    let data = compose::build_simple(&from, &to, subject, &[], "text/plain; charset=UTF-8", body);
    match crate::outbox::send_quiet(&account, &to[0].address, &data) {
        Ok(()) => {
            set_status(t("Unsubscribe request sent."));
            Ok(())
        }
        Err(e) => {
            set_status(&format!("{}: {}", t("Send failed"), e));
            Err(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_both() {
        let t = parse("<mailto:u@x.org?subject=unsub>, <https://x.org/u?id=1>", "List-Unsubscribe=One-Click");
        assert_eq!(t.mailto.as_deref(), Some("mailto:u@x.org?subject=unsub"));
        assert!(t.one_click);
    }
}
