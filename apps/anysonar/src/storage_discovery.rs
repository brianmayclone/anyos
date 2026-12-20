//! Read-only, bounded iSCSI discovery. No block devices are attached.
use crate::util;
use anyos_std::{format, String, Vec};
static SESSIONS: util::Lock<Vec<(u32, u32)>> = util::Lock::new(Vec::new());
fn alive(fd: u32) -> bool {
    SESSIONS
        .lock()
        .iter()
        .find(|s| s.0 == fd)
        .map(|s| util::now_ms().wrapping_sub(s.1) < 10_000)
        .unwrap_or(false)
}
fn send(fd: u32, b: &[u8]) -> Option<()> {
    let t = util::now_ms();
    let mut p = 0;
    while p < b.len() {
        if !alive(fd) || util::now_ms().wrapping_sub(t) > 1800 {
            return None;
        }
        let n = anyos_std::net::tcp_send(fd, &b[p..]);
        if n == u32::MAX {
            return None;
        }
        p += n as usize;
        if n == 0 {
            util::sleep(5);
        }
    }
    Some(())
}
fn read(fd: u32, b: &mut [u8]) -> Option<()> {
    let t = util::now_ms();
    let mut p = 0;
    while p < b.len() {
        if !alive(fd) || util::now_ms().wrapping_sub(t) > 1800 {
            return None;
        }
        let n = anyos_std::net::tcp_recv_available(fd);
        if n >= u32::MAX - 1 {
            return None;
        }
        if n == 0 {
            util::sleep(5);
            continue;
        }
        let end = b.len().min(p + n as usize);
        let n = anyos_std::net::tcp_recv(fd, &mut b[p..end]);
        if n == 0 || n == u32::MAX {
            return None;
        }
        p += n as usize;
    }
    Some(())
}
fn packet(op: u8, flags: u8, text: &[u8]) -> Vec<u8> {
    let mut b = alloc::vec![0;48];
    b[0] = op;
    b[1] = flags;
    let n = text.len();
    b[5] = (n >> 16) as u8;
    b[6] = (n >> 8) as u8;
    b[7] = n as u8;
    b[16..20].copy_from_slice(&1u32.to_be_bytes());
    b.extend_from_slice(text);
    while b.len() % 4 != 0 {
        b.push(0);
    }
    b
}
fn response(fd: u32) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut h = alloc::vec![0;48];
    read(fd, &mut h)?;
    if h[4] != 0 {
        return None;
    }
    let n = ((h[5] as usize) << 16) | ((h[6] as usize) << 8) | h[7] as usize;
    if n > 65536 {
        return None;
    }
    let mut b = alloc::vec![0;(n+3)&!3];
    read(fd, &mut b)?;
    b.truncate(n);
    Some((h, b))
}
pub fn target_names(text: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    for part in text.split(|b| *b == 0) {
        if let Ok(s) = core::str::from_utf8(part) {
            if let Some(n) = s.strip_prefix("TargetName=") {
                if !n.is_empty()
                    && n.len() <= 223
                    && n.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".:-_".contains(&b))
                    && names.len() < 256
                    && !names.iter().any(|v| v == n)
                {
                    names.push(String::from(n));
                }
            }
        }
    }
    names
}
fn iscsi(ip: [u8; 4], port: u16) -> Vec<String> {
    let mut out = Vec::new();
    let fd = anyos_std::net::tcp_connect(&ip, port, 350);
    if fd == u32::MAX {
        return out;
    }
    SESSIONS.lock().push((fd, util::now_ms()));
    let host = format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]);
    let mut established = false;
    let mut stat = 0u32;
    let result = (|| -> Option<()> {
        let mut login=packet(0x43,0x81,b"InitiatorName=iqn.2026-01.org.anyos:anysonar\0SessionType=Discovery\0AuthMethod=None\0HeaderDigest=None\0DataDigest=None\0");
        login[8] = 0x80;
        login[13] = 1;
        send(fd, &login)?;
        let (mut h, _) = response(fd)?;
        if h[0] & 0x3f != 0x23 {
            return None;
        }
        out.push(format!("iscsi://{}:{}/", host, port));
        if h[36] == 0 && h[1] & 0x83 == 0x81 {
            let mut operational = packet(
                0x43,
                0x87,
                b"HeaderDigest=None\0DataDigest=None\0MaxRecvDataSegmentLength=65536\0",
            );
            operational[8..16].copy_from_slice(&h[8..16]);
            operational[28..32].copy_from_slice(
                &u32::from_be_bytes(h[24..28].try_into().ok()?)
                    .wrapping_add(1)
                    .to_be_bytes(),
            );
            send(fd, &operational)?;
            h = response(fd)?.0;
            if h[0] & 0x3f != 0x23 {
                return None;
            }
        }
        if h[36] != 0 || h[1] & 0x83 != 0x83 {
            return Some(());
        }
        established = true;
        stat = u32::from_be_bytes(h[24..28].try_into().ok()?).wrapping_add(1);
        let mut req = packet(0x44, 0x80, b"SendTargets=All\0");
        req[20..24].fill(0xff);
        req[28..32].copy_from_slice(
            &u32::from_be_bytes(h[24..28].try_into().ok()?)
                .wrapping_add(1)
                .to_be_bytes(),
        );
        send(fd, &req)?;
        let mut text = Vec::new();
        for _ in 0..16 {
            let (h, b) = response(fd)?;
            if h[0] & 0x3f != 0x24 {
                return None;
            }
            if text.len() + b.len() > 128 * 1024 {
                return None;
            }
            stat = u32::from_be_bytes(h[24..28].try_into().ok()?).wrapping_add(1);
            text.extend_from_slice(&b);
            if h[1] & 0x80 != 0 {
                for name in target_names(&text) {
                    out.push(format!("iscsi://{}:{}/{}", host, port, name));
                }
                return Some(());
            }
            let mut next = packet(0x44, 0x80, &[]);
            next[20..24].copy_from_slice(&h[20..24]);
            next[28..32].copy_from_slice(
                &u32::from_be_bytes(h[24..28].try_into().ok()?)
                    .wrapping_add(1)
                    .to_be_bytes(),
            );
            send(fd, &next)?;
        }
        None
    })();
    let _ = result;
    if established {
        let mut logout = packet(0x46, 0x80, &[]);
        logout[16..20].copy_from_slice(&2u32.to_be_bytes());
        logout[28..32].copy_from_slice(&stat.to_be_bytes());
        if send(fd, &logout).is_some() {
            let _ = response(fd);
        }
    }

    SESSIONS.lock().retain(|s| s.0 != fd);
    anyos_std::net::tcp_close(fd);
    out
}
/// Protocol-confirmed discovery services and advertised target identities.
pub fn discover(ip: [u8; 4]) -> Vec<String> {
    let mut out = iscsi(ip, 3260);
    out.extend(nvme_discover(ip, 8009));
    out.extend(nvme_discover(ip, 4420));
    out
}

fn le32(b: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(p..p + 4)?.try_into().ok()?))
}
fn nv_pdu(fd: u32) -> Option<Vec<u8>> {
    let mut b = alloc::vec![0;8];
    read(fd, &mut b)?;
    let n = le32(&b, 4)? as usize;
    if n < 8 || n > 131072 || b[2] < 8 || b[2] as usize > n || b[1] & 3 != 0 {
        return None;
    }
    b.resize(n, 0);
    read(fd, &mut b[8..])?;
    Some(b)
}
fn nv_cmd(fd: u32, cmd: &[u8; 64], data: &[u8]) -> Option<()> {
    let mut p = alloc::vec![0;72];
    p[0] = 4;
    p[2] = 72;
    if !data.is_empty() {
        p[3] = 72;
    }
    let n = 72 + data.len();
    p[4..8].copy_from_slice(&(n as u32).to_le_bytes());
    p[8..].copy_from_slice(cmd);
    p.extend_from_slice(data);
    send(fd, &p)
}
fn nv_complete(fd: u32, cid: u16, wanted: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for _ in 0..256 {
        let p = nv_pdu(fd)?;
        match p[0] {
            5 => {
                if p.len() != 24
                    || u16::from_le_bytes(p[20..22].try_into().ok()?) != cid
                    || u16::from_le_bytes(p[22..24].try_into().ok()?) >> 1 != 0
                    || out.len() != wanted
                {
                    return None;
                }
                return Some(out);
            }
            7 => {
                if p.len() < 24
                    || u16::from_le_bytes(p[8..10].try_into().ok()?) != cid
                    || le32(&p, 12)? as usize != out.len()
                {
                    return None;
                }
                let n = le32(&p, 16)? as usize;
                let off = p[3] as usize;
                if off < 24 || off.checked_add(n)? != p.len() || out.len() + n > wanted {
                    return None;
                }
                out.extend_from_slice(&p[off..]);
                if p[1] & 8 != 0 {
                    return if p[1] & 4 != 0 && out.len() == wanted {
                        Some(out)
                    } else {
                        None
                    };
                }
            }
            _ => return None,
        }
    }
    None
}
fn nv_log(fd: u32, cid: u16, size: usize) -> Option<Vec<u8>> {
    let mut c = [0; 64];
    c[0] = 2;
    c[1] = 0x40;
    c[2..4].copy_from_slice(&cid.to_le_bytes());
    c[32..36].copy_from_slice(&(size as u32).to_le_bytes());
    c[39] = 0x5a;
    let num = (size / 4 - 1) as u32;
    c[40..44].copy_from_slice(&(0x70 | ((num & 0xffff) << 16)).to_le_bytes());
    c[44..48].copy_from_slice(&(num >> 16).to_le_bytes());
    nv_cmd(fd, &c, &[])?;
    nv_complete(fd, cid, size)
}
pub fn nvme_records(log: &[u8]) -> Option<Vec<String>> {
    if log.len() < 1024 || log[16..18] != [0, 0] {
        return None;
    }
    let count = u64::from_le_bytes(log[8..16].try_into().ok()?) as usize;
    if count > 64 || log.len() != 1024 + count * 1024 {
        return None;
    }
    let mut out = Vec::new();
    for r in log[1024..].chunks_exact(1024) {
        if r[0] != 3 || r[1] != 1 || r[2] != 2 || r[768] != 0 {
            continue;
        }
        let field = |s: &[u8]| -> Option<String> {
            let end = s.iter().position(|v| *v == 0).unwrap_or(s.len());
            let t = core::str::from_utf8(&s[..end]).ok()?.trim();
            if t.is_empty()
                || !t
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".:-_".contains(&b))
            {
                return None;
            }
            Some(String::from(t))
        };
        let addr = field(&r[512..768])?;
        let port = field(&r[32..64])?;
        let nqn = field(&r[256..512])?;
        if port.parse::<u16>().ok()? == 0 {
            return None;
        }
        out.push(format!("nvme+tcp://{}:{}/{}", addr, port, nqn));
    }
    Some(out)
}
fn nvme_discover(ip: [u8; 4], port: u16) -> Vec<String> {
    let mut out = Vec::new();
    let fd = anyos_std::net::tcp_connect(&ip, port, 350);
    if fd == u32::MAX {
        return out;
    }
    SESSIONS.lock().push((fd, util::now_ms()));
    let _ = (|| -> Option<()> {
        let mut req = [0u8; 128];
        req[2] = 128;
        req[4..8].copy_from_slice(&128u32.to_le_bytes());
        send(fd, &req)?;
        let resp = nv_pdu(fd)?;
        if resp.len() != 128 || resp[0] != 1 || resp[8..12] != [0, 0, 0, 0] {
            return None;
        }
        out.push(format!(
            "nvme+tcp://{}.{}.{}.{}:{}/",
            ip[0], ip[1], ip[2], ip[3], port
        ));
        let mut c = [0; 64];
        c[0] = 0x7f;
        c[1] = 0x40;
        c[2] = 1;
        c[4] = 1;
        c[32..36].copy_from_slice(&1024u32.to_le_bytes());
        c[39] = 1;
        c[44..46].copy_from_slice(&31u16.to_le_bytes());
        let mut data = [0; 1024];
        data[..16].copy_from_slice(b"anySonarDiscover");
        data[16..18].fill(0xff);
        let nqn = b"nqn.2014-08.org.nvmexpress.discovery";
        data[256..256 + nqn.len()].copy_from_slice(nqn);
        let host = b"nqn.2026-01.org.anyos:anysonar";
        data[512..512 + host.len()].copy_from_slice(host);
        nv_cmd(fd, &c, &data)?;
        nv_complete(fd, 1, 0)?;
        let mut prop = [0; 64];
        prop[0] = 0x7f;
        prop[2] = 2;
        prop[4] = 0;
        prop[44..48].copy_from_slice(&0x14u32.to_le_bytes());
        prop[48..56].copy_from_slice(&0x460001u64.to_le_bytes());
        nv_cmd(fd, &prop, &[])?;
        nv_complete(fd, 2, 0)?;
        let first = nv_log(fd, 3, 1024)?;
        let count = u64::from_le_bytes(first[8..16].try_into().ok()?) as usize;
        if count > 64 {
            return None;
        }
        let log = if count == 0 {
            first.clone()
        } else {
            nv_log(fd, 4, 1024 + count * 1024)?
        };
        if log[..16] != first[..16] {
            return None;
        }
        out.extend(nvme_records(&log)?);
        Some(())
    })();
    SESSIONS.lock().retain(|s| s.0 != fd);
    anyos_std::net::tcp_close(fd);
    out
}

/// Re-query the selected discovery endpoint. No normal I/O session is opened.
pub fn inspect(source: &str) -> Result<(Vec<String>, core::net::IpAddr), String> {
    if source.chars().any(|c| c.is_control()) {
        return Err("Ungültige Storage-Adresse".into());
    }
    let (scheme, rest) = source.split_once("://").ok_or("Storage-Protokoll fehlt")?;
    let authority = rest.split('/').next().unwrap_or("");
    if authority.contains('@') {
        return Err("Keine Zugangsdaten in Storage-Adressen".into());
    }
    let default = match scheme {
        "iscsi" => 3260,
        "nvme+tcp" => 8009,
        _ => return Err("Storage-Protokoll unbekannt".into()),
    };
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        (h, p.parse::<u16>().map_err(|_| "Port ungültig")?)
    } else {
        (authority, default)
    };
    if port == 0
        || host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
    {
        return Err("Storage-Server ungültig".into());
    }
    let ip = crate::util::resolve(host).ok_or("Storage-Server nicht auflösbar")?;
    let out = if scheme == "iscsi" {
        iscsi(ip, port)
    } else {
        nvme_discover(ip, port)
    };
    if out.is_empty() {
        Err("Discovery fehlgeschlagen. Protokoll, Port oder Zugriff prüfen. Kein Blockgerät eingebunden.".into())
    } else {
        Ok((out, ip.into()))
    }
}
