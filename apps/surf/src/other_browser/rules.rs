// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! When Google has refused to sign in with Surf, and which address another
//! browser gets.

use alloc::{format, string::String};

const GOOGLE: &str = "accounts.google.com";

/// Google answered this address of its own with this status and refused.
pub fn refused(host: &str, path: &str, status: u16) -> bool {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    is_google(host) && (status == 403 && path == "/gsi/client" || path.split('/').any(|part| part == "rejected"))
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
    (word.len() <= 2048).then_some(word)
}
