// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! When Google has refused to sign in with Surf, and which address another
//! browser gets.

use alloc::{format, string::{String, ToString}};

const GOOGLE: &str = "accounts.google.com";

/// Google answered this address of its own with this status and refused.
pub fn refused(host: &str, path: &str, status: u16) -> bool {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    is_google(host) && (status == 403 && path == "/gsi/client" || path.split('/').any(|part| part == "rejected"))
}

/// This page signs in with Google or leads there. Many programs open a page of
/// their own service first, such as `/login/google`, which only then goes on.
pub fn signs_in(url: &str) -> bool {
    const SIGN: [&str; 9] = ["login", "signin", "logon", "auth", "oauth", "oauth2", "authorize", "sso", "connect"];
    const PROVIDER: [&str; 6] = ["provider", "connection", "idp", "identity_provider", "kc_idp_hint", "strategy"];
    let server = server(url);
    if is_google(server) {
        return true;
    }
    let lower = url.to_ascii_lowercase();
    let lower = lower.split('#').next().unwrap_or_default();
    let (page, query) = lower.split_once('?').unwrap_or((lower, ""));
    let path = page.split('/').skip(3);
    let is_sign = |word: &str| SIGN.contains(&word);
    // A longer name is the title of an article.
    let mut named = path.clone().map(|part| part.split(['-', '_', '.'])).filter(|words| words.clone().count() <= 3);
    let google = named.any(|mut words| words.any(|word| word == "google"))
        || query.split('&').filter_map(|field| field.split_once('=')).any(|(name, value)| PROVIDER.contains(&name) && value.starts_with("google"));
    google && (path.flat_map(|part| part.split(['-', '_', '.'])).any(is_sign)
        || server.to_ascii_lowercase().split('.').any(|part| is_sign(part) || part == "accounts"))
}

/// Both addresses name the same page, whatever follows it.
pub fn same_page(one: &str, other: &str) -> bool {
    let path = |url: &str| url.split(['?', '#']).next().map(|page| page.splitn(4, '/').nth(3).unwrap_or_default().to_string());
    same_site(one, other) && path(one) == path(other)
}

pub fn is_google(host: &str) -> bool {
    host.eq_ignore_ascii_case(GOOGLE)
}

/// The name of the server in an address.
pub fn server(url: &str) -> &str {
    let rest = url.split_once("://").map_or("", |(_, rest)| rest);
    let place = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let place = place.rsplit('@').next().unwrap_or_default();
    place.rsplit_once(':').filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit())).map_or(place, |(name, _)| name)
}

/// Both addresses are on the same server.
pub fn same_site(one: &str, other: &str) -> bool {
    let site = |url: &str| {
        let (scheme, rest) = url.split_once("://")?;
        Some(format!("{scheme}://{}", rest.split(['/', '?', '#']).next()?).to_ascii_lowercase())
    };
    site(one).is_some_and(|one| site(other) == Some(one))
}

/// The address as one word for a command line. Only pages of the web are
/// handed over, and none with a name or password in front of the server.
pub fn handed_over(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let server = rest.split(['/', '?', '#']).next()?;
    if !matches!(scheme, "http" | "https") || server.is_empty()
        || !server.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._:[]".contains(&b))
    {
        return None;
    }
    let mut word = String::new();
    for byte in url.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&()*+,;=%".contains(&byte) {
            word.push(byte as char);
        } else {
            word.push_str(&format!("%{byte:02X}"));
        }
    }
    (word.len() <= 3000).then_some(word)
}
