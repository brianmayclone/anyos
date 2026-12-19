//! DNS SRV for Kerberos and AD controller discovery. Resolve selected hosts via the OS resolver,
//! never trust additional address records in a service response.
use super::{dns, format, vec, Result, String, Vec};
const BAD: &str = "Ungültige DNS-SRV-Antwort";
pub(crate) const UNAVAILABLE: &str = "Kerberos ist für diese Domäne nicht verfügbar.";
#[derive(Debug)]
pub(crate) struct Target {
    pub name: String,
    pub port: u16,
    priority: u16,
    weight: u16,
}
pub(crate) fn query(domain: &str, id: u16) -> Result<Vec<u8>> {
    query_for("_kerberos._tcp", domain, id)
}

pub(crate) fn query_for(service: &str, domain: &str, id: u16) -> Result<Vec<u8>> {
    if !dns(domain)
        || service.len() + 1 + domain.len() > 253
        || !service
            .split('.')
            .all(|label| (1..=63).contains(&label.len()))
    {
        return Err(BAD);
    }
    let mut q = id.to_be_bytes().to_vec();
    q.extend([1, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in format!("{service}.{domain}").split('.') {
        q.push(label.len() as u8);
        q.extend(label.as_bytes());
    }
    q.extend([0, 0, 33, 0, 1]);
    Ok(q)
}
fn word(p: &[u8], i: usize) -> Result<u16> {
    Ok(u16::from_be_bytes(
        p.get(i..i + 2).ok_or(BAD)?.try_into().unwrap(),
    ))
}
fn name(p: &[u8], cursor: &mut usize) -> Result<String> {
    let mut i = *cursor;
    let mut jumped = false;
    let mut s = String::new();
    for _ in 0..144 {
        let len = *p.get(i).ok_or(BAD)? as usize;
        if len >= 192 {
            let next = (word(p, i)? & 0x3fff) as usize;
            if next >= i || next < 12 {
                return Err(BAD);
            }
            if !jumped {
                *cursor = i + 2;
            }
            jumped = true;
            i = next;
            continue;
        }
        if len > 63 {
            return Err(BAD);
        }
        i += 1;
        if len == 0 {
            if !jumped {
                *cursor = i;
            }
            return Ok(s);
        }
        let part = p.get(i..i + len).ok_or(BAD)?;
        if !part.is_ascii() || part.contains(&b'.') {
            return Err(BAD);
        }
        if !s.is_empty() {
            s.push('.')
        }
        s.push_str(core::str::from_utf8(part).map_err(|_| BAD)?);
        if s.len() > 253 {
            return Err(BAD);
        }
        i += len;
    }
    Err(BAD)
}
pub(crate) fn parse(
    p: &[u8],
    domain: &str,
    id: u16,
    random: impl FnMut() -> Result<u32>,
) -> Result<Vec<Target>> {
    parse_for(p, "_kerberos._tcp", domain, id, random, |_, _| true)
}

pub(crate) fn parse_for(
    p: &[u8],
    service: &str,
    domain: &str,
    id: u16,
    mut random: impl FnMut() -> Result<u32>,
    accept: impl Fn(&str, u16) -> bool,
) -> Result<Vec<Target>> {
    if word(p, 0)? != id || word(p, 2)? & 0xfa00 != 0x8000 || word(p, 4)? != 1 {
        return Err(BAD);
    }
    let mut i = 12;
    let expected = format!("{service}.{domain}");
    if !name(p, &mut i)?.eq_ignore_ascii_case(&expected)
        || word(p, i)? != 33
        || word(p, i + 2)? != 1
    {
        return Err(BAD);
    }
    i += 4;
    match p[3] & 15 {
        0 => (),
        3 => return Ok(vec![]),
        _ => return Err(BAD),
    }
    let mut candidates = Vec::new();
    if word(p, 6)? > 128 {
        return Err(BAD);
    }
    for _ in 0..word(p, 6)? {
        let owner = name(p, &mut i)?;
        let srv =
            word(p, i)? == 33 && word(p, i + 2)? == 1 && owner.eq_ignore_ascii_case(&expected);
        let len = word(p, i + 8)? as usize;
        i += 10;
        let end = i + len;
        if end > p.len() {
            return Err(BAD);
        }
        if srv {
            let priority = word(p, i)?;
            let weight = word(p, i + 2)?;
            let port = word(p, i + 4)?;
            i += 6;
            let host = name(p, &mut i)?;
            if i != end {
                return Err(BAD);
            }
            if host.is_empty() {
                return Err(UNAVAILABLE);
            }
            if port == 0 || !dns(&host) {
                return Err(BAD);
            }
            if !accept(&host, port) {
                continue;
            }
            candidates.push(Target {
                name: host,
                port,
                priority,
                weight,
            });
        }
        i = end;
    }
    if candidates.is_empty() && word(p, 6)? != 0 {
        // A redirection or rejected target is not an absent SRV record.
        return Err(BAD);
    }
    // RFC 2782. Exhaust the lowest priority group first, redrawing weights
    // without replacement. Bound the total number of connection attempts.
    candidates.sort_by_key(|x| (x.priority, x.weight));
    let mut out = Vec::new();
    while !candidates.is_empty() && out.len() < 8 {
        let count = candidates.partition_point(|x| x.priority == candidates[0].priority);
        let sum: u32 = candidates[..count].iter().map(|x| x.weight as u32).sum();
        let mut draw = random()?;
        let index = if sum == 0 {
            draw as usize % count
        } else {
            draw %= sum + 1;
            let mut total = 0;
            candidates[..count]
                .iter()
                .position(|x| {
                    total += x.weight as u32;
                    total >= draw
                })
                .ok_or(BAD)?
        };
        out.push(candidates.remove(index));
    }
    Ok(out)
}
