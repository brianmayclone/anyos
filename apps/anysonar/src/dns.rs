//! Standalone DNS client: asks a chosen server directly (not the system
//! resolver), so any record type can be queried against any server.
//! UDP first; truncated answers are retried over TCP.

use crate::util;
use anyos_std::{format, String, Vec};
use core::sync::atomic::{AtomicU32, Ordering};

pub const T_A: u16 = 1;
pub const T_NS: u16 = 2;
pub const T_CNAME: u16 = 5;
pub const T_SOA: u16 = 6;
pub const T_PTR: u16 = 12;
pub const T_MX: u16 = 15;
pub const T_TXT: u16 = 16;
pub const T_AAAA: u16 = 28;
pub const T_SRV: u16 = 33;
pub const T_CAA: u16 = 257;
/// Pseudo type of the UI: query every common type one after another.
pub const T_ALL: u16 = 0;

pub fn type_name(t: u16) -> String {
    String::from(match t {
        T_A => "A",
        T_NS => "NS",
        T_CNAME => "CNAME",
        T_SOA => "SOA",
        T_PTR => "PTR",
        T_MX => "MX",
        T_TXT => "TXT",
        T_AAAA => "AAAA",
        T_SRV => "SRV",
        T_CAA => "CAA",
        T_ALL => "ALLE",
        41 => "OPT",
        46 => "RRSIG",
        48 => "DNSKEY",
        65 => "HTTPS",
        _ => return format!("TYPE{}", t),
    })
}

pub fn rcode_name(r: u8) -> &'static str {
    match r {
        0 => "NOERROR",
        1 => "FORMERR",
        2 => "SERVFAIL",
        3 => "NXDOMAIN",
        4 => "NOTIMP",
        5 => "REFUSED",
        _ => "FEHLER",
    }
}

#[derive(Clone)]
pub struct Rec {
    pub name: String,
    pub rtype: u16,
    pub ttl: u32,
    pub data: String,
    /// Section: 0 = answer, 1 = authority, 2 = additional.
    pub section: u8,
}

#[derive(Clone)]
pub struct Answer {
    pub rcode: u8,
    pub authoritative: bool,
    pub recursion: bool,
    pub truncated: bool,
    pub via_tcp: bool,
    pub records: Vec<Rec>,
    pub time_ms: u32,
}

/// Count address answers owned by the question or its bounded CNAME chain.
/// Authority and additional records do not establish a successful lookup.
pub(crate) fn answer_addresses(answer: &Answer, name: &str, kind: u16) -> Vec<core::net::IpAddr> {
    use core::net::IpAddr;
    if answer.rcode != 0 {
        return Vec::new();
    }
    let mut owner = name.trim_end_matches('.');
    for _ in 0..8 {
        let owns = |r: &&Rec| r.section == 0 && r.name.trim_end_matches('.').eq_ignore_ascii_case(owner);
        let ips: Vec<_> = answer.records.iter().filter(owns).filter(|r| r.rtype == kind)
            .filter_map(|r| r.data.parse::<IpAddr>().ok())
            .filter(|ip| matches!((kind, ip), (T_A, IpAddr::V4(_)) | (T_AAAA, IpAddr::V6(_))))
            .collect();
        if !ips.is_empty() {
            return ips;
        }
        let Some(cname) = answer.records.iter().filter(owns).find(|r| r.rtype == T_CNAME) else {
            break;
        };
        owner = cname.data.trim_end_matches('.');
    }
    Vec::new()
}

static NEXT_ID: AtomicU32 = AtomicU32::new(0x5A17);

/// Turn "192.168.1.5" into "5.1.168.192.in-addr.arpa".
pub fn reverse_name(ip: &[u8; 4]) -> String {
    format!("{}.{}.{}.{}.in-addr.arpa", ip[3], ip[2], ip[1], ip[0])
}

pub fn build_query(name: &str, qtype: u16, id: u16, rd: bool) -> Vec<u8> {
    let mut q = Vec::with_capacity(32 + name.len());
    q.extend_from_slice(&id.to_be_bytes());
    q.extend_from_slice(&[if rd { 0x01 } else { 0x00 }, 0x00]);
    q.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 0]);
    for label in name.trim_end_matches('.').split('.') {
        if label.is_empty() {
            continue;
        }
        let l = label.len().min(63);
        q.push(l as u8);
        q.extend_from_slice(&label.as_bytes()[..l]);
    }
    q.push(0);
    q.extend_from_slice(&qtype.to_be_bytes());
    q.extend_from_slice(&[0, 1]);
    q
}

/// Read a (possibly compressed) domain name at `pos`; returns (name, next).
pub fn read_name(msg: &[u8], mut pos: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut next = None;
    let mut hops = 0;
    loop {
        let len = *msg.get(pos)? as usize;
        if len == 0 {
            pos += 1;
            break;
        }
        if len & 0xC0 == 0xC0 {
            let ptr = ((len & 0x3F) << 8) | *msg.get(pos + 1)? as usize;
            if next.is_none() {
                next = Some(pos + 2);
            }
            pos = ptr;
            hops += 1;
            if hops > 32 {
                return None;
            }
            continue;
        }
        let label = msg.get(pos + 1..pos + 1 + len)?;
        if !out.is_empty() {
            out.push('.');
        }
        for &b in label {
            out.push(if (0x21..0x7F).contains(&b) {
                b as char
            } else {
                '?'
            });
        }
        pos += 1 + len;
    }
    Some((
        if out.is_empty() {
            String::from(".")
        } else {
            out
        },
        next.unwrap_or(pos),
    ))
}

fn be16(m: &[u8], p: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*m.get(p)?, *m.get(p + 1)?]))
}

fn be32(m: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *m.get(p)?,
        *m.get(p + 1)?,
        *m.get(p + 2)?,
        *m.get(p + 3)?,
    ]))
}

fn ipv6_str(b: &[u8]) -> String {
    // Compress the longest run of zero groups as "::".
    let mut g = [0u16; 8];
    for i in 0..8 {
        g[i] = u16::from_be_bytes([b[i * 2], b[i * 2 + 1]]);
    }
    let (mut best, mut best_len, mut cur, mut cur_len) = (8usize, 0usize, 0usize, 0usize);
    for i in 0..8 {
        if g[i] == 0 {
            if cur_len == 0 {
                cur = i;
            }
            cur_len += 1;
            if cur_len > best_len {
                best = cur;
                best_len = cur_len;
            }
        } else {
            cur_len = 0;
        }
    }
    let mut s = String::new();
    let mut i = 0;
    while i < 8 {
        if best_len > 1 && i == best {
            s.push_str("::");
            i += best_len;
            continue;
        }
        if !s.is_empty() && !s.ends_with(':') {
            s.push(':');
        }
        s.push_str(&format!("{:x}", g[i]));
        i += 1;
    }
    s
}

pub fn ipv6_fmt(b: &[u8; 16]) -> String {
    ipv6_str(b)
}

fn rdata(msg: &[u8], rtype: u16, p: usize, len: usize) -> String {
    let rd = match msg.get(p..p + len) {
        Some(r) => r,
        None => return String::from("(kaputt)"),
    };
    match rtype {
        T_A if len == 4 => format!("{}.{}.{}.{}", rd[0], rd[1], rd[2], rd[3]),
        T_AAAA if len == 16 => ipv6_str(rd),
        T_NS | T_CNAME | T_PTR => read_name(msg, p).map(|n| n.0).unwrap_or_default(),
        T_MX => {
            let pref = be16(msg, p).unwrap_or(0);
            let host = read_name(msg, p + 2).map(|n| n.0).unwrap_or_default();
            format!("{}  (Priorität {})", host, pref)
        }
        T_SRV => {
            let prio = be16(msg, p).unwrap_or(0);
            let weight = be16(msg, p + 2).unwrap_or(0);
            let port = be16(msg, p + 4).unwrap_or(0);
            let host = read_name(msg, p + 6).map(|n| n.0).unwrap_or_default();
            format!("{}:{}  (Prio {}, Gewicht {})", host, port, prio, weight)
        }
        T_TXT => {
            let mut s = String::new();
            let mut i = 0;
            while i < rd.len() {
                let l = rd[i] as usize;
                let part = &rd[(i + 1).min(rd.len())..(i + 1 + l).min(rd.len())];
                if !s.is_empty() {
                    s.push(' ');
                }
                s.push('"');
                for &b in part {
                    s.push(if (0x20..0x7F).contains(&b) {
                        b as char
                    } else {
                        '.'
                    });
                }
                s.push('"');
                i += 1 + l;
            }
            s
        }
        T_SOA => {
            let Some((mname, p2)) = read_name(msg, p) else {
                return String::new();
            };
            let Some((rname, p3)) = read_name(msg, p2) else {
                return String::new();
            };
            let serial = be32(msg, p3).unwrap_or(0);
            let refresh = be32(msg, p3 + 4).unwrap_or(0);
            let minimum = be32(msg, p3 + 16).unwrap_or(0);
            format!(
                "{} {}  Serial {}  Refresh {}s  Min-TTL {}s",
                mname, rname, serial, refresh, minimum
            )
        }
        T_CAA if len >= 2 => {
            let tl = rd[1] as usize;
            let tag = core::str::from_utf8(rd.get(2..2 + tl).unwrap_or(&[])).unwrap_or("");
            let val = util::printable(rd.get(2 + tl..).unwrap_or(&[]), 200);
            format!("{} {} \"{}\"", rd[0], tag, val)
        }
        _ => {
            let mut s = String::new();
            for b in rd.iter().take(48) {
                s.push_str(&format!("{:02x}", b));
            }
            if rd.len() > 48 {
                s.push('…');
            }
            s
        }
    }
}

pub fn parse(msg: &[u8], id: u16) -> Option<Answer> {
    parse_with_cache_flush(msg, id, false)
}

/// Multicast DNS uses the high RR class bit as the cache-flush flag.
pub(crate) fn parse_mdns(msg: &[u8], id: u16) -> Option<Answer> {
    parse_with_cache_flush(msg, id, true)
}

fn parse_with_cache_flush(msg: &[u8], id: u16, allow_cache_flush: bool) -> Option<Answer> {
    if msg.len() < 12 || be16(msg, 0)? != id || msg[2] & 0x80 == 0 {
        return None;
    }
    let flags = be16(msg, 2)?;
    let qd = be16(msg, 4)? as usize;
    let counts = [
        be16(msg, 6)? as usize,
        be16(msg, 8)? as usize,
        be16(msg, 10)? as usize,
    ];
    let mut pos = 12;
    for _ in 0..qd {
        let (_, p) = read_name(msg, pos)?;
        pos = p + 4;
    }
    let mut records = Vec::new();
    for (section, &count) in counts.iter().enumerate() {
        for _ in 0..count {
            let Some((name, p)) = read_name(msg, pos) else {
                break;
            };
            let (Some(rtype), Some(class), Some(ttl), Some(rdlen)) =
                (be16(msg, p), be16(msg, p + 2), be32(msg, p + 4), be16(msg, p + 8))
            else {
                break;
            };
            let rdpos = p + 10;
            // This client asks questions in class IN. Other classes cannot
            // satisfy those questions, even with the same owner and type.
            if rtype != 41 && (class == 1 || (allow_cache_flush && class == 0x8001)) {
                records.push(Rec {
                    name,
                    rtype,
                    ttl,
                    data: rdata(msg, rtype, rdpos, rdlen as usize),
                    section: section as u8,
                });
            }
            pos = rdpos + rdlen as usize;
        }
    }
    Some(Answer {
        rcode: (flags & 0x000F) as u8,
        authoritative: flags & 0x0400 != 0,
        truncated: flags & 0x0200 != 0,
        recursion: flags & 0x0080 != 0,
        via_tcp: false,
        records,
        time_ms: 0,
    })
}

pub(crate) fn matches_question(q: &[u8], reply: &[u8]) -> bool {
    q.len() >= 17 && reply.len() >= q.len() && reply[..2] == q[..2]
        && reply[2] & 0xf8 == 0x80 && reply[4..6] == [0, 1]
        && reply[12..q.len()-4].eq_ignore_ascii_case(&q[12..q.len()-4])
        && reply[q.len()-4..q.len()] == q[q.len()-4..]
}

fn query_tcp(server: core::net::IpAddr, q: &[u8], id: u16, timeout_ms: u32) -> Option<Answer> {
    let sock = util::connect_ip(server, 53, timeout_ms);
    if sock == u32::MAX {
        return None;
    }
    let mut framed = Vec::with_capacity(q.len() + 2);
    framed.extend_from_slice(&(q.len() as u16).to_be_bytes());
    framed.extend_from_slice(q);
    let mut resp = Vec::new();
    if anyos_std::net::tcp_send(sock, &framed) != u32::MAX {
        let end = util::now_ms().wrapping_add(timeout_ms);
        let mut buf = [0u8; 2048];
        while (end.wrapping_sub(util::now_ms()) as i32) > 0 {
            let avail = anyos_std::net::tcp_recv_available(sock);
            if avail >= u32::MAX - 1 {
                break;
            }
            if avail == 0 {
                util::sleep(10);
                continue;
            }
            let n = anyos_std::net::tcp_recv(sock, &mut buf);
            if n == 0 || n == u32::MAX {
                break;
            }
            resp.extend_from_slice(&buf[..n as usize]);
            if resp.len() >= 2 {
                let want = u16::from_be_bytes([resp[0], resp[1]]) as usize;
                if resp.len() >= want + 2 {
                    break;
                }
            }
        }
    }
    anyos_std::net::tcp_close(sock);
    if resp.len() < 14 {
        return None;
    }
    let len = u16::from_be_bytes([resp[0], resp[1]]) as usize;
    let body = resp.get(2..2 + len)?;
    if !matches_question(q, body) { return None; }
    let mut a = parse(body, id)?;
    if a.truncated { return None; }
    a.via_tcp = true;
    Some(a)
}

/// Query `server` for `name`/`qtype`. Reverse names are built
/// automatically for PTR queries on dotted addresses.
pub fn query(server: [u8; 4], name: &str, qtype: u16, timeout_ms: u32) -> Result<Answer, String> {
    query_ip(
        core::net::IpAddr::V4(server.into()),
        name,
        qtype,
        timeout_ms,
    )
}

pub fn query_ip(
    server: core::net::IpAddr,
    name: &str,
    qtype: u16,
    timeout_ms: u32,
) -> Result<Answer, String> {
    util::validate_target(&util::target_for_ip(server))?;
    let qname = match (qtype, crate::address::Target::parse(name)) {
        (T_PTR, Ok(ip)) => ip.reverse_name(),
        _ => String::from(name.trim()),
    };
    if qname.is_empty() {
        return Err(String::from("Kein Name angegeben"));
    }
    let domain = qname.strip_suffix('.').unwrap_or(&qname);
    if domain.len() > 253 || domain.split('.').any(|l| l.is_empty() || l.len() > 63) {
        return Err(String::from("Ungültiger DNS-Name"));
    }
    let mut nonce = [0; 2];
    #[cfg(not(test))]
    anyos_std::sys::random(&mut nonce);
    let id = u16::from_be_bytes(nonce) ^ (NEXT_ID.fetch_add(0x1F3, Ordering::Relaxed) & 0xFFFF) as u16;
    let q = build_query(&qname, qtype, id, true);
    let start = util::now_ms();
    // Two UDP attempts before giving up.
    for attempt in 0..2 {
        let wait = if attempt == 0 {
            timeout_ms / 2
        } else {
            timeout_ms - timeout_ms / 2
        };
        let resp = util::udp_exchange_ip(server, 53, &q, wait.max(200), &|p: &[u8]| {
            matches_question(&q, p)
        });
        if let Some(resp) = resp {
            if let Some(mut a) = parse(&resp, id) {
                if a.truncated {
                    if let Some(mut t) = query_tcp(server, &q, id, timeout_ms) {
                        t.time_ms = util::now_ms().wrapping_sub(start);
                        return Ok(t);
                    }
                    continue;
                }
                a.time_ms = util::now_ms().wrapping_sub(start);
                return Ok(a);
            }
        }
    }
    // Some networks block UDP/53 to public resolvers; TCP may still pass.
    if let Some(mut t) = query_tcp(server, &q, id, timeout_ms / 2) {
        t.time_ms = util::now_ms().wrapping_sub(start);
        return Ok(t);
    }
    Err(format!("Keine Antwort von {}", server))
}

/// Types asked for by "Alle", in display order.
pub const ALL_TYPES: [u16; 8] = [T_A, T_AAAA, T_CNAME, T_MX, T_NS, T_TXT, T_SOA, T_CAA];

/// Query every common type for `name` one after another and merge the
/// answers (duplicates removed). Real `ANY` queries are refused or minimized
/// by most resolvers (RFC 8482), so this asks for each type itself. An
/// address is looked up as PTR only. `on_step` names the type being asked.
pub fn query_all(
    server: [u8; 4],
    name: &str,
    timeout_ms: u32,
    on_step: &dyn Fn(u16),
) -> Result<Answer, String> {
    query_all_ip(
        core::net::IpAddr::V4(server.into()),
        name,
        timeout_ms,
        on_step,
    )
}

pub fn query_all_ip(
    server: core::net::IpAddr,
    name: &str,
    timeout_ms: u32,
    on_step: &dyn Fn(u16),
) -> Result<Answer, String> {
    if crate::address::Target::parse(name).is_ok() {
        on_step(T_PTR);
        return query_ip(server, name, T_PTR, timeout_ms);
    }
    let start = util::now_ms();
    let mut merged: Option<Answer> = None;
    let mut authority: Vec<Rec> = Vec::new();
    let mut last_err = None;
    for t in ALL_TYPES {
        on_step(t);
        let a = match query_ip(server, name, t, timeout_ms) {
            Ok(a) => a,
            Err(e) => {
                last_err = Some(e);
                continue;
            }
        };
        // A missing domain is missing for every type: stop early.
        if a.rcode == 3 {
            let mut a = a;
            a.time_ms = util::now_ms().wrapping_sub(start);
            return Ok(a);
        }
        let m = merged.get_or_insert_with(|| Answer {
            records: Vec::new(),
            ..a.clone()
        });
        m.authoritative |= a.authoritative;
        m.recursion |= a.recursion;
        m.via_tcp |= a.via_tcp;
        m.truncated |= a.truncated;
        for r in a.records {
            let list = if r.section == 0 {
                &mut m.records
            } else {
                &mut authority
            };
            if !list
                .iter()
                .any(|x| x.rtype == r.rtype && x.name == r.name && x.data == r.data)
            {
                list.push(r);
            }
        }
    }
    match merged {
        Some(mut m) => {
            // Authority data only matters when nothing answered at all.
            if m.records.is_empty() {
                m.records = authority;
            }
            m.time_ms = util::now_ms().wrapping_sub(start);
            Ok(m)
        }
        None => Err(last_err.unwrap_or_else(|| format!("Keine Antwort von {}", server))),
    }
}

/// Reverse lookup: first PTR answer, without the trailing dot.
pub fn ptr(server: [u8; 4], ip: &[u8; 4], timeout_ms: u32) -> Option<String> {
    let a = query(server, &util::ip_str(ip), T_PTR, timeout_ms).ok()?;
    a.records
        .iter()
        .find(|r| r.rtype == T_PTR && r.section == 0)
        .map(|r| String::from(r.data.trim_end_matches('.')))
}
