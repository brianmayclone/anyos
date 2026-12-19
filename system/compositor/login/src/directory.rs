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
        let (user, domain) = upn.split_once('@')?;
        if f.next().is_some()
            || upn != account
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
fn response(io: &mut impl Transport, id: u8, op: u8) -> Option<()> {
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
    if op == 0x64 {
        if take(&mut body, 4)?.is_empty() || !take(&mut body, 48)?.is_empty() {
            return None;
        }
    } else {
        if take(&mut body, 10)? != [0] {
            return None;
        }
        take(&mut body, 4)?;
        take(&mut body, 4)?;
    }
    body.is_empty().then_some(())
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
    response(io, 1, 0x61)?;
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
    search.extend(tlv(48, &tlv(4, b"1.1")));
    io.send(&packet(2, 0x63, &search))?;
    response(io, 2, 0x64)?;
    response(io, 2, 0x65)
}
