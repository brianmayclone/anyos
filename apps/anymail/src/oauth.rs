// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
use crate::mail::base64;
use crate::storage::account::Account;
use anyos_std::{format, String};
pub(crate) use libentra::{poll, start_login, Poll, Provider};

/// SASL XOAUTH2 initial response, base64 encoded.
pub(crate) fn xoauth2_response(user: &str, token: &str) -> String {
    let raw = format!("user={}\x01auth=Bearer {}\x01\x01", user, token);
    base64::encode_str(raw.as_bytes())
}

// ── Shared state ───────────────────────────────────────────────────────────

/// Apply OAuth data to `acc` built from the account form: a fresh grant for
/// the same address wins, otherwise OAuth settings of the stored account with
/// that address are kept (the form itself does not carry them).
pub(crate) fn attach(acc: &mut Account, existing: &[Account]) {
    let grant = libentra::completed();
    if let Some(g) = grant {
        if g.email.eq_ignore_ascii_case(&acc.email) {
            acc.oauth_provider = String::from(g.provider.id());
            acc.oauth_refresh = g.refresh;
            return;
        }
    }
    if let Some(old) = existing
        .iter()
        .find(|a| a.system_id.is_none() && a.incoming_protocol == acc.incoming_protocol
            && a.email.eq_ignore_ascii_case(&acc.email))
    {
        acc.oauth_provider = old.oauth_provider.clone();
        acc.oauth_refresh = old.oauth_refresh.clone();
    }
}

/// Get a valid access token for an OAuth account, refreshing when needed.
pub(crate) fn access_token(account: &Account) -> Result<String, String> {
    if let Some(id) = &account.system_id {
        #[cfg(feature = "internet-accounts")]
        if account.is_graph() {
            return libaccounts::access_token(id, libaccounts::Service::Mail);
        }
        return Err(anyos_std::i18n::t("System account unavailable.").into());
    }
    let Some(provider) = Provider::from_id(&account.oauth_provider) else {
        return Err(String::from(anyos_std::i18n::t("Account does not use OAuth.")));
    };
    let (access, new_refresh) =
        libentra::access_token(provider, &account.email, &account.oauth_refresh)?;
    if new_refresh != account.oauth_refresh {
        crate::storage::account::store_oauth_refresh(&account.id, &new_refresh);
    }
    Ok(access)
}

/// IMAP sign-in for an OAuth account.
pub(crate) fn imap_login(
    client: &mut crate::protocol::imap::ImapClient,
    account: &Account,
    user: &str,
) -> Result<(), String> {
    let token = access_token(account)?;
    client
        .authenticate_xoauth2(user, &token)
        .map_err(|e| format!("{:?}", e))
}

/// SMTP sign-in for an OAuth account.
pub(crate) fn smtp_login(
    smtp: &mut crate::protocol::smtp::SmtpClient,
    account: &Account,
    user: &str,
) -> Result<(), String> {
    let token = access_token(account)?;
    smtp.auth_xoauth2(user, &token)
        .map_err(|e| format!("{:?}", e))
}

// ── Worker ─────────────────────────────────────────────────────────────────
