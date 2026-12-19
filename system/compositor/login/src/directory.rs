//! RFC 4511 LDAPv3 over pinned TLS. Only base-object searches with a configured
//! immutable ID and either direct membership or a verified AD token are accepted.
use alloc::{vec, vec::Vec};

include!("../../../../libs/stdlib/src/directory_profile.rs");
#[path = "ldap_wire.rs"]
mod wire;
pub use wire::Transport;
use wire::{header, packet, take, tlv};
fn response(io: &mut impl Transport, id: u8, op: u8, expected: &[u8]) -> Option<Vec<u8>> {
    let values = read_values(io, id, op, expected, false)?;
    if expected.is_empty() {
        return values.is_empty().then(Vec::new);
    }
    if values.len() != 1 {
        return None;
    }
    values.into_iter().next()
}
fn read_values(
    io: &mut impl Transport,
    id: u8,
    op: u8,
    expected: &[u8],
    optional: bool,
) -> Option<Vec<Vec<u8>>> {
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
        if !expected.is_empty() && !(optional && attrs.is_empty()) {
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
    let managed = p.group == b"@tokenGroups";
    let mut tests = vec![];
    for (name, value) in [
        (p.attribute, p.id.as_slice()),
        (b"memberOf" as &[u8], p.group),
    ] {
        if managed && name == b"memberOf" {
            continue;
        }
        let mut term = tlv(4, name);
        term.extend(tlv(4, value));
        tests.extend(tlv(0xa3, &term))
    }
    search.extend(tlv(0xa0, &tests));
    let attribute: &[u8] = if p.require_hours || managed {
        b"logonHours"
    } else {
        b"1.1"
    };
    let filter = search.len();
    search.extend(tlv(48, &tlv(4, attribute)));
    io.send(&packet(2, 0x63, &search))?;
    // A managed AD account has unrestricted hours only when the attribute
    // is absent. Empty, malformed, duplicate or ranged values are errors.
    let hours = if managed {
        let values = read_values(io, 2, 0x64, attribute, true)?;
        if values.len() > 1 || (p.require_hours && values.is_empty()) {
            return None;
        }
        values.into_iter().next()
    } else if p.require_hours {
        Some(response(io, 2, 0x64, attribute)?)
    } else {
        response(io, 2, 0x64, &[])?;
        None
    };
    response(io, 2, 0x65, &[])?;
    if let Some(hours) = hours {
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
    if managed || p.allow.is_some() || p.deny.is_some() {
        // Reuse the same base DN, immutable objectGUID and membership filter.
        let mut query = |id, attr: &[u8]| {
            search.truncate(filter);
            search.extend(tlv(48, &tlv(4, attr)));
            io.send(&packet(id, 0x63, &search))?;
            let result = read_values(io, id, 0x64, attr, false)?;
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
                g.len() < 12 || g[0] != 1 || g[1] > 15 || g.len() != 8 + 4 * usize::from(g[1])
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
    fn managed_profiles_require_a_complete_ad_token_even_without_gpo() {
        let line = format!(
            "ad|dc.lab.test|{}|alice@lab.test|CN=Alice|{}|@tokenGroups",
            "11".repeat(32),
            "aa".repeat(16)
        );
        let p = Profile::parse(&line, "alice@lab.test").unwrap();
        let ldap = format!("ldap|dc.lab.test|{}|alice@lab.test|CN=Alice|00000000-0000-0000-0000-000000000001|@tokenGroups","11".repeat(32));
        assert!(Profile::parse(&ldap, "alice@lab.test").is_none());
        let mut sid = vec![1, 5, 0, 0, 0, 0, 0, 5, 21, 0, 0, 0];
        sid.extend([1u32, 2, 3, 513].iter().flat_map(|n| n.to_le_bytes()));
        let mut user = sid.clone();
        user[24..].copy_from_slice(&1001u32.to_le_bytes());
        let check = |hours: Vec<u8>, id: &[u8], groups: Vec<u8>| {
            let ok = [10, 1, 0, 4, 0, 4, 0];
            let mut r = Reply(packet(1, 0x61, &ok));
            for (n, attr) in [(2, hours), (4, attribute(b"objectSid", id)), (5, groups)] {
                let mut e = tlv(4, b"CN=Alice");
                e.extend(tlv(48, &attr));
                r.0.extend(packet(n, 0x64, &e));
                r.0.extend(packet(n, 0x65, &ok));
            }
            verify(&mut r, &p, b"test").is_some()
        };
        let groups = attribute(b"tokenGroups", &sid);
        assert!(check(vec![], &user, groups.clone()));
        assert!(!check(vec![], &user[..16], groups.clone()));
        assert!(!check(vec![], &user, vec![]));
        assert!(!check(vec![], &user, attribute(b"tokenGroups", &sid[..8])));
        assert!(!check(
            vec![],
            &user,
            attribute(b"tokenGroups;range=0-1", &sid)
        ));
        assert!(!check(attribute(b"logonHours", &[]), &user, groups));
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
