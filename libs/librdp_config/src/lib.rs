//! Shared by Settings and rdpd. The entire access policy is one System
//! registry value so a reader can never see a new port with an old allowlist.
//! Host tests: rustc --edition 2021 --test libs/librdp_config/src/lib.rs

#![cfg_attr(not(test), no_std)]

extern crate alloc;

use self::alloc::{format, string::String, vec::Vec};
use core::fmt::Write;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Policy {
    pub enabled: bool,
    pub port: u16,
    pub software_avc: bool,
    pub users: Vec<(u16, String)>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 3389,
            software_avc: false,
            users: Vec::new(),
        }
    }
}

impl Policy {
    pub fn allows(&self, uid: u16, username: &str) -> bool {
        self.enabled
            && self.port != 0
            && self
                .users
                .iter()
                .any(|(id, name)| *id == uid && name == username)
    }

    fn valid(&self) -> bool {
        // Match the kernel's user table and username field.
        self.port != 0
            && (!self.enabled || !self.users.is_empty())
            && self.users.len() <= 16
            && self.users.iter().enumerate().all(|(i, (uid, name))| {
                valid_name(name) && !self.users[..i].iter().any(|(u, n)| u == uid || n == name)
            })
    }

    fn encode(&self) -> String {
        // A bitmap-only daemon can safely use the original policy.
        // An explicitly requested codec requires a version-aware reader.
        let mut record = if self.software_avc {
            format!("rdp2:{}:{}:1", self.enabled as u8, self.port)
        } else {
            format!("rdp1:{}:{}", self.enabled as u8, self.port)
        };
        for (uid, name) in &self.users {
            // Keep the ConfD wire value ASCII, including for UTF-8 usernames.
            let _ = write!(record, ":{}=", uid);
            for b in name.bytes() {
                let _ = write!(record, "{:02x}", b);
            }
        }
        record.push_str(":end");
        record
    }

    fn decode(record: &str) -> Option<Self> {
        // Reject truncated writes, including those ending at a user boundary.
        let mut fields = record.strip_suffix(":end")?.split(':');
        let version = fields.next()?;
        let enabled = match fields.next()? {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        let port = parse_port(fields.next()?)?;
        let software_avc = match version {
            "rdp1" => false,
            "rdp2" => match fields.next()? {
                "0" => false,
                "1" => true,
                _ => return None,
            },
            _ => return None,
        };
        let mut users = Vec::new();
        for field in fields {
            let (id, hex) = field.split_once('=')?;
            if users.len() >= 16
                || hex.len() > 64
                || hex.len() % 2 != 0
                || !hex.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return None;
            }
            let mut bytes = Vec::new();
            for pos in (0..hex.len()).step_by(2) {
                bytes.push(u8::from_str_radix(&hex[pos..pos + 2], 16).ok()?);
            }
            users.push((number(id)?, String::from_utf8(bytes).ok()?));
        }
        let policy = Self {
            enabled,
            port,
            software_avc,
            users,
        };
        policy.valid().then_some(policy)
    }
}

fn number(text: &str) -> Option<u16> {
    if text.len() > 5 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

pub fn parse_port(text: &str) -> Option<u16> {
    number(text).filter(|n| *n != 0)
}

/// Only display complete SHA-256 digests, in the notation used by TLS clients.
pub fn format_fingerprint(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let sep = match bytes.len() {
        64 => None,
        95 if matches!(bytes[2], b':' | b' ') => Some(bytes[2]),
        _ => return None,
    };
    let mut formatted = String::with_capacity(95);
    for (i, &b) in bytes.iter().enumerate() {
        if sep.is_some() && i % 3 == 2 {
            if Some(b) != sep {
                return None;
            }
            continue;
        }
        if !b.is_ascii_hexdigit() {
            return None;
        }
        if formatted.len() % 3 == 2 {
            formatted.push(':');
        }
        formatted.push(b.to_ascii_uppercase() as char);
    }
    Some(formatted)
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name.trim() == name
        && !name.contains(':')
        && !name.chars().any(char::is_control)
}

/// SYS_LISTUSERS includes a display name after the username. Ignore that
/// field and verify each UID independently against the kernel user table.
fn accounts(raw: &str, current: impl Fn(u16, &str) -> bool) -> Vec<(u16, String)> {
    let mut users = Vec::new();
    for line in raw.split_terminator('\n') {
        let mut parts = line.splitn(3, ':');
        let Some(uid) = parts.next().and_then(number) else {
            continue;
        };
        let Some(name) = parts.next() else { continue };
        if valid_name(name) && current(uid, name) && !users.iter().any(|(id, _)| *id == uid) {
            users.push((uid, String::from(name)));
        }
    }
    users
}

fn save_checked(
    policy: &Policy,
    uid: u16,
    current: impl Fn(u16, &str) -> bool,
    store: impl FnOnce(&str) -> bool,
) -> bool {
    uid == 0
        && policy.valid()
        && policy.users.iter().all(|(uid, name)| current(*uid, name))
        && store(&policy.encode())
}

#[cfg(not(test))]
mod system {
    use super::*;
    use anyos_std::{process, users};
    use libconf_schema::{manifest, RegistryScope, ServiceSchema};

    const MANIFEST: libconf_schema::RegistryManifest<'static> =
        manifest("rdpd", RegistryScope::System, 1, &[], &[], &[]);
    const SCHEMA: ServiceSchema<'static> = ServiceSchema::new("rdpd", &MANIFEST);
    const KEY: &str = "access";

    pub fn load() -> Policy {
        SCHEMA
            .read_string(KEY)
            .as_deref()
            .and_then(Policy::decode)
            .unwrap_or_default()
    }

    fn current(uid: u16, name: &str) -> bool {
        let mut buf = [0u8; 64];
        let n = process::getusername(uid, &mut buf) as usize;
        buf.get(..n) == Some(name.as_bytes())
    }

    pub fn local_users() -> Vec<(u16, String)> {
        let mut buf = [0u8; 4096];
        let n = users::listusers(&mut buf) as usize;
        let raw = buf
            .get(..n)
            .and_then(|b| core::str::from_utf8(b).ok())
            .unwrap_or("");
        accounts(raw, current)
    }

    pub fn save(policy: &Policy) -> bool {
        save_checked(policy, process::getuid(), current, |value| {
            let settings = ServiceSchema::new("settings", &MANIFEST);
            settings.write_string(KEY, value).is_ok()
                && settings.read_string(KEY).as_deref() == Some(value)
        })
    }
}

#[cfg(not(test))]
pub use system::{load, local_users, save};

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Policy {
        Policy {
            enabled: true,
            port: 3389,
            software_avc: false,
            users: vec![(12, "müller".into()), (23, "alice".into())],
        }
    }

    #[test]
    fn exact_identity_and_explicit_enable_required() {
        let mut policy = example();
        assert!(policy.allows(12, "müller"));
        assert!(!policy.allows(12, "alice"));
        assert!(!policy.allows(13, "müller"));
        assert!(!policy.allows(23, "Alice"));
        assert!(!policy.allows(0, "root"));
        policy.enabled = false;
        assert!(!policy.allows(12, "müller"));
        assert_eq!(Policy::decode(&policy.encode()), Some(policy));
        assert_eq!(Policy::default().port, 3389);
        assert!(!Policy::default().enabled);
    }

    #[test]
    fn software_avc_is_opt_in() {
        let mut policy = example();
        assert!(!Policy::decode("rdp1:1:3389:1=61:end").unwrap().software_avc);
        assert!(Policy::decode("rdp2:1:3389:2:1=61:end").is_none());
        policy.software_avc = true;
        assert_eq!(Policy::decode(&policy.encode()), Some(policy));
    }

    #[test]
    fn corrupted_or_partial_records_deny_access() {
        let encoded = example().encode();
        for len in 0..encoded.len() {
            assert_eq!(Policy::decode(&encoded[..len]), None);
        }
        for raw in [
            "rdp1:1:3389:end",
            "rdp1:1:0:1=61:end",
            "rdp1:1:65536:1=61:end",
            "rdp1:1:3389:65536=61:end",
            "rdp1:yes:3389:1=61:end",
            "rdp2:1:3389:1=61:end",
            "rdp1:1:3389:1=61:1=62:end",
            "rdp1:1:3389:1=61:2=61:end",
            "rdp1:1:3389:1=61:2=ff:end",
            "rdp1:1:3389:1=61:2=00:end",
            "rdp1:1:3389:1=61:2=:end",
            "rdp1:1:3389:1=61:2=6:end",
            "rdp1:1:3389:1=61:2=é:end",
            "rdp1:1:3389:1=61:end:evil",
        ] {
            assert_eq!(Policy::decode(raw), None, "{raw}");
        }
    }

    #[test]
    fn one_write_only_for_root_and_still_local_users() {
        let policy = example();
        let never = |_: &str| panic!("unauthorized write");
        assert!(!save_checked(&policy, 1, |_, _| true, never));
        assert!(!save_checked(&policy, 0, |uid, _| uid != 23, never));
        let empty = Policy {
            enabled: true,
            ..Policy::default()
        };
        assert!(!save_checked(&empty, 0, |_, _| true, never));
        assert!(!save_checked(&policy, 0, |_, _| true, |_| false));
        assert!(save_checked(
            &policy,
            0,
            |_, _| true,
            |value| { value.is_ascii() && Policy::decode(value).as_ref() == Some(&policy) }
        ));
        assert!(save_checked(
            &Policy::default(),
            0,
            |_, _| false,
            |value| { Policy::decode(value) == Some(Policy::default()) }
        ));
    }

    #[test]
    fn show_only_complete_sha256_fingerprints() {
        let expected = ["AB"; 32].join(":");
        for raw in ["ab".repeat(32), ["Ab"; 32].join(" "), expected.clone()] {
            assert_eq!(format_fingerprint(&raw), Some(expected.clone()));
        }
        for raw in [
            "aa".repeat(31),
            "AA".repeat(33),
            "gg".repeat(32),
            ["00"; 32].join("-"),
            expected.replacen(':', " ", 1),
        ] {
            assert_eq!(format_fingerprint(&raw), None);
        }
    }

    #[test]
    fn kernel_users_and_ports() {
        let listed = accounts(
            "0:root:Admin\n12:müller:Max Müller\n23:wrong:Alice\n12:müller:\n42::no name\n",
            |uid, name| uid == 0 || name == "müller",
        );
        assert_eq!(listed, vec![(0, "root".into()), (12, "müller".into())]);
        for invalid in ["", "0", "65536", "1.5", "+12", " 80", "3389x", "-1"] {
            assert_eq!(parse_port(invalid), None);
        }
        assert_eq!(parse_port("1"), Some(1));
        assert_eq!(parse_port("65535"), Some(65535));
    }
}
