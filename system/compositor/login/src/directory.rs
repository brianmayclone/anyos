//! RFC 4511 LDAPv3 over pinned TLS. Only base-object searches with a configured
//! immutable ID and mandatory direct group membership are accepted.
use alloc::{vec, vec::Vec};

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
            || !group.contains('=')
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
pub trait Transport {
    fn send(&mut self, bytes: &[u8]) -> Option<()>;
    fn read(&mut self, bytes: &mut [u8]) -> Option<()>;
}

fn header(v: &mut Vec<u8>, tag: u8, n: usize) {
    v.push(tag);
    if n < 128 {
        v.push(n as u8)
    } else if n < 256 {
        v.extend([129, n as u8])
    } else {
        v.push(130);
        v.extend((n as u16).to_be_bytes())
    }
}
fn tlv(tag: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![];
    header(&mut v, tag, data.len());
    v.extend(data);
    v
}
fn packet(id: u8, op: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![2, 1, id];
    v.extend(tlv(op, data));
    tlv(48, &v)
}
fn take<'a>(p: &mut &'a [u8], tag: u8) -> Option<&'a [u8]> {
    if p.first() != Some(&tag) {
        return None;
    }
    let (n, i) = match *p.get(1)? {
        n @ 0..=127 => (n as usize, 2),
        129 => (*p.get(2)? as usize, 3),
        130 => (u16::from_be_bytes([*p.get(2)?, *p.get(3)?]) as usize, 4),
        _ => return None,
    };
    let (body, next) = p.split_at_checked(i + n)?;
    *p = next;
    Some(&body[i..])
}
fn response(io: &mut impl Transport, id: u8, op: u8, expected: &[u8]) -> Option<Vec<u8>> {
    let values = read_values(io, id, op, expected)?;
    if expected.is_empty() {
        return values.is_empty().then(Vec::new);
    }
    if values.len() != 1 {
        return None;
    }
    values.into_iter().next()
}
fn read_values(io: &mut impl Transport, id: u8, op: u8, expected: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut h = [0; 2];
    io.read(&mut h)?;
    if h[0] != 48 {
        return None;
    }
    let n = match h[1] {
        n @ 0..=127 => n as usize,
        129 => {
            io.read(&mut h[..1])?;
            h[0] as usize
        }
        130 => {
            io.read(&mut h)?;
            u16::from_be_bytes(h) as usize
        }
        _ => return None,
    };
    if n > 16384 {
        return None;
    }
    let mut v = vec![0; n];
    io.read(&mut v)?;
    let mut p = v.as_slice();
    if take(&mut p, 2)? != [id] {
        return None;
    }
    let mut body = take(&mut p, op)?;
    if !p.is_empty() {
        return None;
    }
    let mut value = Vec::new();
    if op == 0x64 {
        if take(&mut body, 4)?.is_empty() != (id == 3) {
            return None;
        }
        let mut attrs = take(&mut body, 48)?;
        if !expected.is_empty() {
            let mut attr = take(&mut attrs, 48)?;
            if !take(&mut attr, 4)?.eq_ignore_ascii_case(expected) {
                return None;
            }
            let mut values = take(&mut attr, 49)?;
            while !values.is_empty() {
                if value.len() >= 512 {
                    return None;
                }
                value.push(take(&mut values, 4)?.to_vec());
            }
            if value.is_empty() || !attr.is_empty() {
                return None;
            }
        }
        if !attrs.is_empty() {
            return None;
        }
    } else {
        if take(&mut body, 10)? != [0] {
            return None;
        }
        take(&mut body, 4)?;
        take(&mut body, 4)?;
    }
    body.is_empty().then_some(value)
}

pub fn wipe(bytes: &mut [u8]) {
    for b in bytes {
        unsafe { core::ptr::write_volatile(b, 0) }
    }
}
pub fn verify(io: &mut impl Transport, p: &Profile, password: &[u8]) -> Option<()> {
    if password.is_empty()
        || password.len() > 512
        || password.contains(&0)
        || core::str::from_utf8(password).is_err()
    {
        return None;
    }
    // Build the framing first. Copy the secret only once into its final buffer.
    let mut bind = vec![2, 1, 3];
    bind.extend(tlv(4, p.dn));
    header(&mut bind, 128, password.len());
    let mut inner = vec![2, 1, 1];
    header(&mut inner, 96, bind.len() + password.len());
    inner.extend(bind);
    let mut msg = Vec::with_capacity(inner.len() + password.len() + 4);
    header(&mut msg, 48, inner.len() + password.len());
    msg.extend(inner);
    msg.extend_from_slice(password);
    let sent = io.send(&msg);
    wipe(&mut msg);
    sent?;
    response(io, 1, 0x61, &[])?;
    let mut search = tlv(4, p.dn);
    // baseObject, neverDerefAliases, one entry, five seconds, typesOnly false.
    search.extend([10, 1, 0, 10, 1, 0, 2, 1, 1, 2, 1, 5, 1, 1, 0]);
    let mut tests = vec![];
    for (name, value) in [
        (p.attribute, p.id.as_slice()),
        (b"memberOf" as &[u8], p.group),
    ] {
        let mut term = tlv(4, name);
        term.extend(tlv(4, value));
        tests.extend(tlv(0xa3, &term))
    }
    search.extend(tlv(0xa0, &tests));
    let attribute: &[u8] = if p.require_hours {
        b"logonHours"
    } else {
        b"1.1"
    };
    let filter = search.len();
    search.extend(tlv(48, &tlv(4, attribute)));
    io.send(&packet(2, 0x63, &search))?;
    let hours = response(io, 2, 0x64, if p.require_hours { attribute } else { &[] })?;
    response(io, 2, 0x65, &[])?;
    if p.require_hours {
        // Use the time on this authenticated controller, never a user-set timezone.
        let mut root = tlv(4, &[]);
        root.extend([10, 1, 0, 10, 1, 0, 2, 1, 1, 2, 1, 5, 1, 1, 0]);
        root.extend(tlv(0x87, b"objectClass"));
        root.extend(tlv(48, &tlv(4, b"currentTime")));
        io.send(&packet(3, 0x63, &root))?;
        let time = response(io, 3, 0x64, b"currentTime")?;
        response(io, 3, 0x65, &[])?;
        allowed(&hours, &time)?;
    }
    if p.allow.is_some() || p.deny.is_some() {
        // Reuse the same base DN, immutable objectGUID and membership filter.
        let mut query = |id, attr: &[u8]| {
            search.truncate(filter);
            search.extend(tlv(48, &tlv(4, attr)));
            io.send(&packet(id, 0x63, &search))?;
            let result = read_values(io, id, 0x64, attr)?;
            response(io, id, 0x65, &[])?;
            Some(result)
        };
        let user = query(4, b"objectSid")?;
        if user.len() != 1 || !domain_sid(&user[0]) {
            return None;
        }
        let groups = query(5, b"tokenGroups")?;
        if groups.is_empty()
            || groups.iter().any(|g| {
                g.len() < 8 || g[0] != 1 || g[1] > 15 || g.len() != 8 + 4 * usize::from(g[1])
            })
        {
            return None;
        }
        let matches = |list: &Vec<Vec<u8>>| {
            list.iter()
                .any(|sid| console_principal(sid) || sid == &user[0] || groups.contains(sid))
        };
        if p.deny.as_ref().is_some_and(matches)
            || p.allow.as_ref().is_some_and(|list| !matches(list))
        {
            return None;
        }
    }
    Some(())
}

// AD logonHours uses bit 0 for Sunday 00:00 UTC, with 24 bits per day.
fn allowed(schedule: &[u8], time: &[u8]) -> Option<()> {
    let raw = time.strip_suffix(b"Z")?;
    let (ymdhms, fraction) = raw.split_at_checked(14)?;
    if schedule.len() != 21
        || !ymdhms.iter().all(u8::is_ascii_digit)
        || (!fraction.is_empty()
            && (fraction.len() < 2
                || fraction[0] != b'.'
                || !fraction[1..].iter().all(u8::is_ascii_digit)))
    {
        return None;
    }
    let pair = |i: usize| ((ymdhms[i] - b'0') as usize) * 10 + (ymdhms[i + 1] - b'0') as usize;
    let year = pair(0) * 100 + pair(2);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let months = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let month = pair(4).checked_sub(1)?;
    let day = pair(6);
    let hour = pair(8);
    if year < 1970
        || day == 0
        || day > *months.get(month)?
        || hour > 23
        || pair(10) > 59
        || pair(12) > 59
    {
        return None;
    }
    let y = year - 1;
    let weekday = (y + y / 4 - y / 100 + y / 400 + months[..month].iter().sum::<usize>() + day) % 7;
    let bit = weekday * 24 + hour;
    (schedule[bit / 8] & (1 << (bit % 8)) != 0).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hours_use_controller_utc_and_fail_closed() {
        let mut schedule = [0; 21];
        schedule[0] = 1;
        schedule[20] = 128;
        assert!(allowed(&schedule, b"20261220000000.0Z").is_some());
        assert!(allowed(&schedule, b"20261219235959Z").is_some());
        assert!(allowed(&schedule, b"20261220010000Z").is_none());
        assert!(allowed(&schedule, b"20261219225959Z").is_none());
        assert!(allowed(&schedule[..20], b"20261220000000Z").is_none());
        for time in [
            b"20260229000000Z",
            b"20261220240000Z",
            b"20261301000000Z",
            b"20261220000000X",
        ] {
            assert!(allowed(&[255; 21], time).is_none());
        }
        assert!(allowed(&[255; 21], b"20240229000000Z").is_some());
    }
}

#[cfg(test)]
mod ad_responses {
    use super::*;
    struct Reply(Vec<u8>);
    impl Transport for Reply {
        fn send(&mut self, _: &[u8]) -> Option<()> {
            Some(())
        }
        fn read(&mut self, p: &mut [u8]) -> Option<()> {
            let b = self.0.get(..p.len())?;
            p.copy_from_slice(b);
            self.0.drain(..p.len());
            Some(())
        }
    }
    fn attribute(name: &[u8], value: &[u8]) -> Vec<u8> {
        let mut data = tlv(4, name);
        data.extend(tlv(49, &tlv(4, value)));
        tlv(48, &data)
    }
    fn transcript(hours: &[u8], clock: &[u8]) -> Reply {
        let ok = [10, 1, 0, 4, 0, 4, 0];
        let mut response = packet(1, 0x61, &ok);
        for (id, dn, attr) in [
            (2, b"CN=Alice".as_slice(), hours),
            (3, b"".as_slice(), clock),
        ] {
            let mut entry = tlv(4, dn);
            entry.extend(tlv(48, attr));
            response.extend(packet(id, 0x64, &entry));
            response.extend(packet(id, 0x65, &ok));
        }
        Reply(response)
    }
    #[test]
    fn deny_lists_require_complete_ad_membership() {
        let line = format!("ad|dc.lab.test|{}|alice@lab.test|CN=Alice|{}|CN=Allowed|logonHours|deny=010500000000000515000000010000000200000003000000e8030000",
            "11".repeat(32), "aa".repeat(16));
        let p = Profile::parse(&line, "alice@lab.test").unwrap();
        let sid = &p.deny.as_ref().unwrap()[0];
        let mut user = sid.clone();
        user[24] += 1;
        let check = |group: Vec<u8>| {
            let mut r = transcript(
                &attribute(b"logonHours", &[255; 21]),
                &attribute(b"currentTime", b"20261220000000Z"),
            );
            for (id, attr) in [(4, attribute(b"objectSid", &user)), (5, group)] {
                let mut entry = tlv(4, b"CN=Alice");
                entry.extend(tlv(48, &attr));
                r.0.extend(packet(id, 0x64, &entry));
                r.0.extend(packet(id, 0x65, &[10, 1, 0, 4, 0, 4, 0]));
            }
            verify(&mut r, &p, b"test").is_some()
        };
        assert!(check(attribute(b"tokenGroups", &user)));
        assert!(!check(attribute(b"tokenGroups", sid)));
        assert!(!check(attribute(b"tokenGroups;range=0-1", &user)));
        assert!(!check(attribute(b"tokenGroups", &user[..26])));
        assert!(!check(vec![]));
        for extra in ["|deny=", "|allow=bad", "|logonHours"] {
            assert!(Profile::parse(&format!("{line}{extra}"), "alice@lab.test").is_none());
        }
    }

    #[test]
    fn require_unambiguous_ad_policy() {
        let line = format!(
            "ad|dc.lab.test|{}|alice@lab.test|CN=Alice|{}|CN=Allowed|logonHours",
            "11".repeat(32),
            "aa".repeat(16)
        );
        let p = Profile::parse(&line, "alice@lab.test").unwrap();
        let clock = attribute(b"currentTime", b"20261220000000.0Z");
        let allowed = attribute(b"logonHours", &[255; 21]);
        assert!(verify(&mut transcript(&allowed, &clock), &p, b"test").is_some());
        assert!(verify(&mut transcript(&allowed, &[]), &p, b"test").is_none());
        for v in [
            vec![],
            attribute(b"logonHours", &[0; 21]),
            attribute(b"other", &[255; 21]),
            allowed.repeat(2),
        ] {
            assert!(verify(&mut transcript(&v, &clock), &p, b"test").is_none());
        }
        assert!(Profile::parse(&line.replace("logonHours", "typo"), "alice@lab.test").is_none());
    }
}
