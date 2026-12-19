//! Read a selected policy or a versioned set over one signed connection.
//! The caller must separately
//! authorize the operation locally, clear its input fields and validate the
//! final profile (including its 4096-byte limit) before an atomic update.
//! No GPO discovery, filter evaluation, DFS redirects or cached credentials.
extern crate alloc;
use alloc::{collections::BTreeSet, format, string::String, vec::Vec};
use core::fmt::Write;

type ResultOf<T> = Result<T, &'static str>;
const INVALID: &str = "Malformed or duplicate policy entries.";
const SID_ERROR: &str = "Unresolved name or unsupported SID in console rights.";
const VERSION_ERROR: &str = "Missing or invalid GPT.INI version.";
const MAX_TEMPLATE: usize = 256 * 1024;

fn dns_name(name: &str) -> bool {
    name.len() <= 253
        && name.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

fn policy_dir(root: &str, domain: &str, guid: &str) -> ResultOf<String> {
    let guid = guid
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(guid);
    if !dns_name(domain)
        || guid.len() != 36
        || !guid.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return Err("Enter the AD DNS domain and the selected policy GUID.");
    }
    let base = format!("{root}/{domain}/Policies/{{{}}}", guid.to_ascii_uppercase());
    if base.len() + TEMPLATE.len() > 255 {
        return Err("The SYSVOL policy path is too long.");
    }
    Ok(base)
}

const TEMPLATE: &str = "/Machine/Microsoft/Windows NT/SecEdit/GptTmpl.inf";

fn decode(data: &[u8]) -> ResultOf<String> {
    const ERROR: &str = "Invalid policy text encoding.";
    let text = if data.starts_with(&[0xff, 0xfe]) || data.starts_with(&[0xfe, 0xff]) {
        if data.len() % 2 != 0 {
            return Err(ERROR);
        }
        let units = data[2..].chunks_exact(2).map(|p| {
            if data[0] == 0xff {
                u16::from_le_bytes([p[0], p[1]])
            } else {
                u16::from_be_bytes([p[0], p[1]])
            }
        });
        char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .map_err(|_| ERROR)?
    } else {
        let bytes = data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data);
        String::from(core::str::from_utf8(bytes).map_err(|_| ERROR)?)
    };
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(ERROR);
    }
    Ok(text)
}

// Accept only unambiguous single-line entries. A duplicate or unresolved
// assignment must never silently erase a deny rule.
fn entries<'a>(
    text: &'a str,
    section: &str,
    mut visit: impl FnMut(&str, &'a str) -> ResultOf<()>,
) -> ResultOf<()> {
    let mut sections = BTreeSet::new();
    let mut keys = BTreeSet::new();
    let mut selected = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        if line.contains('\r') {
            return Err(INVALID);
        }
        if line.starts_with('[') {
            let name = line
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .ok_or(INVALID)?;
            if name.is_empty()
                || name.contains(['[', ']'])
                || name.eq_ignore_ascii_case("DEFAULT")
                || !sections.insert(name.to_ascii_lowercase())
            {
                return Err(INVALID);
            }
            keys.clear();
            selected = name.eq_ignore_ascii_case(section);
            continue;
        }
        let (key, value) = line.split_once('=').ok_or(INVALID)?;
        let key = key.trim();
        if sections.is_empty() || key.is_empty() || !keys.insert(key.to_ascii_lowercase()) {
            return Err(INVALID);
        }
        if selected {
            visit(key, value.trim())?;
        }
    }
    Ok(())
}

fn decimal(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn version(text: &str) -> ResultOf<u32> {
    let mut value = None;
    entries(text, "General", |key, raw| {
        if key.eq_ignore_ascii_case("Version") {
            value = decimal(raw);
        }
        Ok(())
    })?;
    value.ok_or(VERSION_ERROR)
}

fn sid(out: &mut String, value: &str) -> ResultOf<()> {
    match value {
        "*S-1-1-0" => out.push_str("010100000000000100000000"),
        "*S-1-5-4" => out.push_str("010100000000000504000000"),
        "*S-1-5-11" => out.push_str("01010000000000050b000000"),
        _ => {
            let mut fields = value
                .strip_prefix("*S-1-5-21-")
                .ok_or(SID_ERROR)?
                .split('-');
            out.push_str("010500000000000515000000");
            for _ in 0..4 {
                let rid = fields.next().and_then(decimal).ok_or(SID_ERROR)?;
                for byte in rid.to_le_bytes() {
                    write!(out, "{byte:02x}").map_err(|_| SID_ERROR)?;
                }
            }
            if fields.next().is_some() {
                return Err(SID_ERROR);
            }
        }
    }
    Ok(())
}

fn rights(text: &str) -> ResultOf<String> {
    let mut allow = None;
    let mut deny = None;
    entries(text, "Privilege Rights", |key, raw| {
        if key.eq_ignore_ascii_case("SeInteractiveLogonRight") {
            allow = Some(raw);
        }
        if key.eq_ignore_ascii_case("SeDenyInteractiveLogonRight") {
            deny = Some(raw);
        }
        Ok(())
    })?;
    let mut out = String::new();
    for (name, value) in [("|allow=", allow), ("|deny=", deny)] {
        let Some(list) = value else { continue };
        out.push_str(name);
        if !list.is_empty() {
            for (i, item) in list.split(',').enumerate() {
                if i != 0 {
                    out.push(',');
                }
                sid(&mut out, item.trim())?;
                if out.len() > 4096 {
                    return Err("Policy exceeds the profile limit.");
                }
            }
        }
    }

    if out.len() >= 4096 {
        return Err("Policy exceeds the profile limit.");
    }
    Ok(out)
}

fn snapshot(
    base: &str,
    mut read: impl FnMut(&str, usize) -> ResultOf<String>,
) -> ResultOf<(u32, String)> {
    let ini = format!("{base}/GPT.INI");
    let before = version(&read(&ini, 16384)?)?;
    let inf = read(&format!("{base}{TEMPLATE}"), MAX_TEMPLATE)?;
    let after = version(&read(&ini, 16384)?)?;
    if before != after {
        return Err("The policy changed during download. Try again.");
    }
    let suffix = rights(&inf)?;
    if suffix.is_empty() {
        return Err("No supported interactive logon rights found.");
    }
    Ok((before, suffix))
}

#[cfg(not(test))]
fn read_text(path: &str, limit: usize) -> ResultOf<String> {
    use anyos_std::fs;
    const ERROR: &str = "Cannot read the complete policy file from SYSVOL.";
    let mut stat = [0; 7];
    if fs::stat(path, &mut stat) != 0 || stat[0] != 0 || !(1..=limit).contains(&(stat[1] as usize))
    {
        return Err(ERROR);
    }
    let mut bytes = alloc::vec![0; stat[1] as usize];
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return Err(ERROR);
    }
    let mut rest = bytes.as_mut_slice();
    while !rest.is_empty() {
        let n = fs::read(fd, rest) as usize;
        if n == 0 || n > rest.len() {
            break;
        }
        rest = &mut rest[n..];
    }
    let complete = rest.is_empty() && fs::read(fd, &mut [0]) == 0;
    if fs::close(fd) != 0 || !complete {
        return Err(ERROR);
    }
    decode(&bytes)
}

/// Request a temporary UID-private signed mount. Signing provides integrity,
/// not encryption. The borrowed password belongs to the caller.
#[cfg(not(test))]
pub fn fetch(
    host: &str,
    domain: &str,
    guid: &str,
    user: &str,
    password: &str,
) -> Result<(u32, anyos_std::String), &'static str> {
    policy_dir("", domain, guid)?;
    with_share(host, user, password, |root| {
        snapshot(&policy_dir(root, domain, guid)?, read_text)
    })
}

pub(crate) fn batch(
    root: &str,
    domain: &str,
    policies: &[(String, u32)],
    mut read: impl FnMut(&str, usize) -> ResultOf<String>,
) -> ResultOf<Vec<String>> {
    let mut result = Vec::new();
    let mut versions = Vec::new();
    for (guid, expected) in policies {
        let base = policy_dir(root, domain, guid)?;
        let ini = format!("{base}/GPT.INI");
        if version(&read(&ini, 16384)?)? != *expected {
            return Err("Directory and SYSVOL policy versions differ.");
        }
        versions.push((ini, *expected));
        // A policy is empty only when both directory and disk versions are zero.
        let suffix = if *expected == 0 {
            String::new()
        } else {
            rights(&read(&format!("{base}{TEMPLATE}"), MAX_TEMPLATE)?)?
        };
        result.push(suffix);
    }
    // A previous template can change while a later one is downloading.
    for (ini, expected) in versions {
        if version(&read(&ini, 16384)?)? != expected {
            return Err("The policy changed during download. Try again.");
        }
    }
    Ok(result)
}

#[cfg(not(test))]
pub fn fetch_set(
    host: &str,
    domain: &str,
    policies: &[(String, u32)],
    user: &str,
    password: &str,
) -> ResultOf<Vec<String>> {
    for (guid, _) in policies {
        policy_dir("", domain, guid)?;
    }
    with_share(host, user, password, |root| {
        batch(root, domain, policies, read_text)
    })
}

#[cfg(not(test))]
fn with_share<T>(
    host: &str,
    user: &str,
    password: &str,
    read: impl FnOnce(&str) -> ResultOf<T>,
) -> ResultOf<T> {
    use anyos_std::{fs, net, process, sys};
    if !dns_name(host)
        || user.trim().is_empty()
        || user.len() > 512
        || user.chars().any(char::is_control)
        || password.is_empty()
        || password.len() > 1024
        || password.contains('\0')
    {
        return Err("Enter a server, account and password for SYSVOL.");
    }
    let mut nonce = [0; 8];
    if !sys::random_strong(&mut nonce) {
        return Err("Cannot allocate a temporary SYSVOL mount.");
    }
    let root = format!(
        "/Volumes/SMB-private-{}-{:016x}",
        process::getuid(),
        u64::from_le_bytes(nonce)
    );

    let mut ip = [0; 4];
    if let Ok(addr) = host.parse::<core::net::Ipv4Addr>() {
        ip = addr.octets();
    } else if net::dns(host, &mut ip) != 0 {
        return Err("Cannot resolve the selected server.");
    }
    // Reserve the entire packet before appending the secret. No reallocations,
    // paths, command arguments or log output carry the password.
    let mut packet = Vec::with_capacity(4096);
    packet.extend_from_slice(&nonce);
    packet.extend_from_slice(&ip);
    for field in [host, "SYSVOL", user] {
        packet.extend_from_slice(field.as_bytes());
        packet.push(0);
    }
    packet.extend_from_slice(password.as_bytes());
    let mounted = fs::mount_private_smb(&packet);
    for byte in packet.iter_mut() {
        // SAFETY: the vector is uniquely owned and fully initialized here.
        unsafe {
            core::ptr::write_volatile(byte, 0);
        }
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    if mounted != 0 {
        return Err("Cannot open a signed SYSVOL connection.");
    }
    let result = read(&root);
    if fs::umount(&root) != 0 {
        return Err("Cannot unmount SYSVOL. Disconnect it from Finder.");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    const GUID: &str = "01234567-89ab-cdef-0123-456789abcdef";
    const INF: &str = "[Unicode]\r\nUnicode=yes\r\n[Privilege Rights]\r\nSeDenyInteractiveLogonRight = *S-1-5-21-1-2-3-1000\r\nSeInteractiveLogonRight = *S-1-1-0, *S-1-5-4, *S-1-5-11\r\n";

    #[test]
    fn restrict_paths_to_the_selected_policy() {
        let path = policy_dir("/vol", "lab.test", GUID).unwrap();
        assert_eq!(
            path,
            "/vol/lab.test/Policies/{01234567-89AB-CDEF-0123-456789ABCDEF}"
        );
        assert_eq!(
            policy_dir("/vol", "lab.test", &format!("{{{GUID}}}")).unwrap(),
            path
        );
        for bad in ["../other", "foo..bar", "a\\b", "dc:445", "-lab.test"] {
            assert!(policy_dir("/vol", bad, GUID).is_err());
        }
        for bad in ["/other", "{}", "0123456789ab-cdef-0123-456789abcdef"] {
            assert!(policy_dir("/vol", "lab.test", bad).is_err());
        }
        assert!(policy_dir(&"a".repeat(170), "lab.test", GUID).is_err());
    }

    #[test]
    fn match_directory_policy_sid_encoding() {
        let expected = "|allow=010100000000000100000000,010100000000000504000000,01010000000000050b000000|deny=010500000000000515000000010000000200000003000000e8030000";
        for little in [true, false] {
            let bytes: Vec<_> = "\u{feff}"
                .encode_utf16()
                .chain(INF.encode_utf16())
                .flat_map(|x| {
                    if little {
                        x.to_le_bytes()
                    } else {
                        x.to_be_bytes()
                    }
                })
                .collect();
            assert_eq!(rights(&decode(&bytes).unwrap()).unwrap(), expected);
        }
        assert_eq!(
            rights("[Privilege Rights]\nSeInteractiveLogonRight=").unwrap(),
            "|allow="
        );
        assert_eq!(
            rights("[Privilege Rights]\nSeDenyInteractiveLogonRight=").unwrap(),
            "|deny="
        );
    }

    #[test]
    fn reject_ambiguous_or_unsupported_assignments() {
        for raw in [
            "admins",
            "*S-1-5-32-544",
            "*S-1-5-21-1-2-3-4294967296",
            "*S-1-1-0,",
            "*S-1-5-21-1-2-3-+1",
        ] {
            assert!(rights(&format!(
                "[Privilege Rights]\nSeDenyInteractiveLogonRight={raw}"
            ))
            .is_err());
        }
        for extra in [
            "[privilege rights]",
            "SEINTERACTIVELOGONRIGHT=",
            "[DEFAULT]\nkey=value",
            "bad",
        ] {
            assert!(rights(&format!("{INF}{extra}")).is_err());
        }
        assert_eq!(
            rights("[Privilege Rights]\nSeNetworkLogonRight=*S-1-1-0").unwrap(),
            ""
        );
        assert!(rights(&format!(
            "[Privilege Rights]\nSeInteractiveLogonRight={}*S-1-1-0",
            "*S-1-1-0,".repeat(200)
        ))
        .is_err());
        for malformed in [&[255u8, 254, 0][..], &[255, 254, 0, 216], &[0], &[255]] {
            assert!(decode(malformed).is_err());
        }
    }

    #[test]
    fn version_must_be_present_and_stable_across_the_read() {
        let mut count = 0;
        for after in [131075, 131076] {
            let result = snapshot("/gpo", |path, limit| {
                count += 1;
                if count % 3 == 2 {
                    assert_eq!(path, format!("/gpo{TEMPLATE}"));
                    assert_eq!(limit, MAX_TEMPLATE);
                    return Ok(String::from(INF));
                }
                assert_eq!(path, "/gpo/GPT.INI");
                let v = if count % 3 == 0 { after } else { 131075 };
                decode(format!("\u{feff}[General]\nVersion={v}").as_bytes())
            });
            assert_eq!(result.is_ok(), after == 131075);
        }
        assert_eq!(count, 6);
        for malformed in [
            "[General]\nVersion=4294967296",
            "[General]\nVersion=2\nVersion=2",
            "[Other]\nVersion=2",
            "[General]\nVersion=-1",
        ] {
            assert!(version(malformed).is_err());
        }
    }
}
