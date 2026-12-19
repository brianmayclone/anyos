// SPDX-License-Identifier: MIT
// Included by the login client and kernel provisioning code.
pub struct Profile<'a> {
    pub host: &'a str,
    pub pin: [u8; 32],
    dn: &'a [u8],
    group: &'a [u8],
    attribute: &'static [u8],
    id: Vec<u8>,
    require_hours: bool,
    allow: Option<Vec<Vec<u8>>>,
    deny: Option<Vec<Vec<u8>>>,
}
fn hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != 2 * N || !text.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut result = [0; N];
    for (i, b) in result.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?
    }
    Some(result)
}

// Imported Windows interactive rights refer to domain account or group SIDs.
// Local Windows aliases cannot be mapped to an anyOS UID.
fn domain_sid(sid: &[u8]) -> bool {
    sid.len() == 28 && sid.starts_with(&[1, 5, 0, 0, 0, 0, 0, 5, 21, 0, 0, 0])
}
// All three apply after successful AD authentication at the local console.
fn console_principal(sid: &[u8]) -> bool {
    matches!(
        sid,
        [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0] | [1, 1, 0, 0, 0, 0, 0, 5, 4 | 11, 0, 0, 0]
    )
}
fn sids(list: &str) -> Option<Vec<Vec<u8>>> {
    if list.is_empty() {
        return Some(vec![]);
    }
    list.split(',')
        .map(|value| {
            if value.len() == 24 {
                let sid = hex::<12>(value)?;
                return console_principal(&sid).then(|| sid.to_vec());
            }
            let sid = hex::<28>(value)?;
            domain_sid(&sid).then(|| sid.to_vec())
        })
        .collect()
}

impl<'a> Profile<'a> {
    pub fn parse(line: &'a str, account: &str) -> Option<Self> {
        let line = line.strip_suffix('\n').unwrap_or(line);
        if line.len() > 4096 || line.chars().any(|c| c.is_control()) {
            return None;
        }
        let mut f = line.split('|');
        let backend = f.next()?;
        let host = f.next()?;
        let pin = hex(f.next()?)?;
        let upn = f.next()?;
        let dn = f.next()?;
        let id = f.next()?;
        let group = f.next()?;
        let mut require_hours = false;
        let (mut allow, mut deny) = (None, None);
        for option in f {
            if backend != "ad" {
                return None;
            }
            match option {
                "logonHours" if !require_hours => require_hours = true,
                _ if option.starts_with("allow=") && allow.is_none() => {
                    allow = Some(sids(&option[6..])?)
                }
                _ if option.starts_with("deny=") && deny.is_none() => {
                    deny = Some(sids(&option[5..])?)
                }
                _ => return None,
            }
        }
        let (user, domain) = upn.split_once('@')?;
        if upn != account
            || user.is_empty()
            || domain.is_empty()
            || domain.contains('@')
            || !dn.contains('=')
            || !(group.contains('=') || (backend == "ad" && group == "@tokenGroups"))
            || host.len() > 253
            || !host.split('.').all(|l| {
                !l.is_empty()
                    && l.len() <= 63
                    && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return None;
        }
        let (attribute, id): (&[u8], Vec<u8>) = match backend {
            "ad" => (b"objectGUID", hex::<16>(id)?.to_vec()),
            "ldap"
                if id.len() == 36
                    && id.bytes().enumerate().all(|(i, b)| {
                        if matches!(i, 8 | 13 | 18 | 23) {
                            b == b'-'
                        } else {
                            b.is_ascii_hexdigit()
                        }
                    }) =>
            {
                (b"entryUUID", id.as_bytes().to_vec())
            }
            _ => return None,
        };
        Some(Self {
            host,
            pin,
            require_hours,
            allow,
            deny,
            dn: dn.as_bytes(),
            group: group.as_bytes(),
            attribute,
            id,
        })
    }
}
