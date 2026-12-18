// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Server auto-detection for an email address.
//!
//! Order: the provider's own Mozilla-style autoconfig XML, its
//! `.well-known` copy, the Thunderbird ISP database, and finally probing
//! the usual host names (imap./mail./smtp.). Only HTTPS is used.

use anyos_std::{format, String, Vec};

use crate::storage::account::{IncomingProtocol, Security};

pub(crate) struct Discovered {
    pub protocol: IncomingProtocol,
    pub in_host: String,
    pub in_port: u16,
    pub in_security: Security,
    pub in_user: String,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_security: Security,
    pub smtp_user: String,
    /// Where the answer came from (shown to the user).
    pub source: &'static str,
}

/// Find server settings for `email`. Blocks while it queries the network.
pub(crate) fn discover(email: &str) -> Option<Discovered> {
    let email = email.trim();
    let (local, domain) = email.split_once('@')?;
    if local.is_empty() || domain.is_empty() || domain.contains(['/', ' ', ':']) {
        return None;
    }
    let domain = domain.to_ascii_lowercase();

    let urls: [(String, &'static str); 3] = [
        (
            format!("https://autoconfig.{}/mail/config-v1.1.xml?emailaddress={}", domain, email),
            "autoconfig",
        ),
        (
            format!("https://{}/.well-known/autoconfig/mail/config-v1.1.xml?emailaddress={}", domain, email),
            "autoconfig",
        ),
        (format!("https://autoconfig.thunderbird.net/v1.1/{}", domain), "Thunderbird ISP database"),
    ];
    for (url, source) in urls.iter() {
        let Some(data) = libhttp_client::get(url) else { continue };
        let Ok(xml) = core::str::from_utf8(&data) else { continue };
        if let Some(d) = parse_config(xml, email, local, &domain, source) {
            return Some(d);
        }
    }
    probe(email, &domain)
}

/// Parse a Mozilla autoconfig document.
fn parse_config(
    xml: &str,
    email: &str,
    local: &str,
    domain: &str,
    source: &'static str,
) -> Option<Discovered> {
    let (protocol, inc) = block(xml, "incomingServer", "imap")
        .map(|b| (IncomingProtocol::Imap, b))
        .or_else(|| block(xml, "incomingServer", "pop3").map(|b| (IncomingProtocol::Pop3, b)))?;
    let out = block(xml, "outgoingServer", "smtp")?;

    let expand = |s: &str| -> String {
        s.replace("%EMAILADDRESS%", email)
            .replace("%EMAILLOCALPART%", local)
            .replace("%EMAILDOMAIN%", domain)
    };
    let in_host = expand(&tag(inc, "hostname")?);
    let smtp_host = expand(&tag(out, "hostname")?);
    if in_host.is_empty() || smtp_host.is_empty() {
        return None;
    }
    let security = |b: &str| match tag(b, "socketType").as_deref() {
        Some("SSL") => Security::Tls,
        Some("STARTTLS") => Security::StartTls,
        _ => Security::None,
    };
    let in_security = security(inc);
    let smtp_security = security(out);
    let in_port = tag(inc, "port")
        .and_then(|p| p.trim().parse().ok())
        .unwrap_or(if in_security == Security::Tls { 993 } else { 143 });
    let smtp_port = tag(out, "port")
        .and_then(|p| p.trim().parse().ok())
        .unwrap_or(if smtp_security == Security::Tls { 465 } else { 587 });
    let in_user = tag(inc, "username").map(|u| expand(&u)).unwrap_or_else(|| String::from(email));
    let smtp_user = tag(out, "username").map(|u| expand(&u)).unwrap_or_else(|| in_user.clone());
    Some(Discovered {
        protocol,
        in_host,
        in_port,
        in_security,
        in_user,
        smtp_host,
        smtp_port,
        smtp_security,
        smtp_user,
        source,
    })
}

/// The `<name type="kind"> ... </name>` block of the document.
fn block<'a>(xml: &'a str, name: &str, kind: &str) -> Option<&'a str> {
    let open = format!("<{} type=\"{}\"", name, kind);
    let start = xml.find(&open)?;
    let rest = &xml[start..];
    let end = rest.find(&format!("</{}>", name))?;
    Some(&rest[..end])
}

/// Text of the first `<name>...</name>` in `block`.
fn tag(block: &str, name: &str) -> Option<String> {
    let open = format!("<{}>", name);
    let start = block.find(&open)? + open.len();
    let end = block[start..].find(&format!("</{}>", name))?;
    let v = block[start..start + end].trim();
    if v.is_empty() { None } else { Some(String::from(v)) }
}

/// Last resort: try the usual host names and see which one answers.
fn probe(email: &str, domain: &str) -> Option<Discovered> {
    use crate::protocol::{imap::ImapClient, smtp::SmtpClient};
    let mut imap_hosts: Vec<String> = Vec::new();
    for p in ["imap", "mail"] {
        imap_hosts.push(format!("{}.{}", p, domain));
    }
    imap_hosts.push(String::from(domain));
    let in_host = imap_hosts.into_iter().find(|h| {
        let mut c = ImapClient::new();
        let ok = c.connect(h, 993, true).is_ok();
        if ok {
            c.logout();
        }
        ok
    })?;

    let mut found: Option<(String, u16, Security)> = None;
    'outer: for h in [format!("smtp.{}", domain), format!("mail.{}", domain), in_host.clone()] {
        for (port, tls) in [(465u16, true), (587u16, false)] {
            let mut c = SmtpClient::new();
            if c.connect(&h, port, tls).is_ok() {
                c.quit();
                found = Some((h, port, if tls { Security::Tls } else { Security::StartTls }));
                break 'outer;
            }
        }
    }
    let (smtp_host, smtp_port, smtp_security) = found?;
    Some(Discovered {
        protocol: IncomingProtocol::Imap,
        in_host,
        in_port: 993,
        in_security: Security::Tls,
        in_user: String::from(email),
        smtp_host,
        smtp_port,
        smtp_security,
        smtp_user: String::from(email),
        source: "probe",
    })
}
