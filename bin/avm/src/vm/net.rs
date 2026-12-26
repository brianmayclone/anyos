//! Each VM has one private Ethernet segment. The gateway answers only for its
//! own address. It never uses host Ethernet, bridging, or incoming listeners.
use alloc::{vec, vec::Vec};
type Ip = [u8; 4];
const GATEWAY: Ip = [10, 31, 0, 1];
const CLIENT: Ip = [10, 31, 0, 2];
const MAC: [u8; 6] = [2, 0x41, 0x56, 0x4d, 0, 1];
/// The card of a guest that leads out.
pub(super) const GUEST_MAC: [u8; 6] = [2, 0x41, 0x56, 0x4d, 0, 2];
const BROADCAST: Ip = [255; 4];

fn short(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}
fn sum(mut acc: u32, b: &[u8]) -> u32 {
    let mut c = b.chunks_exact(2);
    for pair in &mut c {
        acc += short(pair) as u32;
    }
    if let Some(&v) = c.remainder().first() {
        acc += u32::from(v) << 8
    }
    acc
}
fn checksum(acc: u32) -> [u8; 2] {
    let f = (acc & 65535) + (acc >> 16);
    (!((f + (f >> 16)) as u16)).to_be_bytes()
}
fn ip_packet(dst: &[u8], from: Ip, to: Ip, proto: u8, body: &[u8]) -> Vec<u8> {
    let mut b = vec![0u8; 34];
    b[..6].copy_from_slice(dst);
    b[6..12].copy_from_slice(&MAC);
    b[12] = 8;
    b[14] = 0x45;
    b[16..18].copy_from_slice(&((20 + body.len()) as u16).to_be_bytes());
    b[22] = 64;
    b[23] = proto;
    b[26..30].copy_from_slice(&from);
    b[30..].copy_from_slice(&to);
    let check = checksum(sum(0, &b[14..]));
    b[24..26].copy_from_slice(&check);
    b.extend_from_slice(body);
    if matches!(proto, 6 | 17) {
        let mut check = checksum(sum(proto as u32 + body.len() as u32, &b[26..]));
        if proto == 17 && check == [0, 0] {
            check = [255, 255]
        }
        let offset = if proto == 6 { 50 } else { 40 };
        b[offset..offset + 2].copy_from_slice(&check)
    }
    b.resize(b.len().max(60), 0);
    b
}
fn udp(mac: &[u8], from: Ip, to: Ip, src: u16, dst: u16, data: &[u8]) -> Vec<u8> {
    let mut b = vec![0; 8];
    b[..2].copy_from_slice(&src.to_be_bytes());
    b[2..4].copy_from_slice(&dst.to_be_bytes());
    b[4..6].copy_from_slice(&((8 + data.len()) as u16).to_be_bytes());
    b.extend_from_slice(data);
    ip_packet(mac, from, to, 17, &b)
}
fn dhcp(data: &[u8], server: Ip, client: Ip, routed: bool) -> Option<Vec<u8>> {
    if data.get(..3)? != [1, 1, 6] || data.get(236..240)? != [99, 130, 83, 99] {
        return None;
    }
    let mut opts = &data[240..];
    let mut kind = 0;
    while !opts.is_empty() {
        let code = opts[0];
        opts = &opts[1..];
        match code {
            0 => continue,
            255 => break,
            _ => {}
        }
        let n = *opts.first()? as usize;
        let v = opts.get(1..1 + n)?;
        opts = &opts[1 + n..];
        match code {
            53 if n == 1 => kind = v[0],
            54 if v != server => return None,
            _ => {}
        }
    }
    let op = match kind {
        1 => 2,
        3 => 5,
        _ => return None,
    };
    let mut r = data[..240].to_vec();
    r[0] = 2;
    r[12..236].fill(0);
    r[16..20].copy_from_slice(&client);
    r[20..24].copy_from_slice(&server);
    r[28..34].copy_from_slice(&data[28..34]);
    r.extend_from_slice(&[53, 1, op, 54, 4]);
    r.extend_from_slice(&server);
    r.extend_from_slice(&[51, 4, 0, 0, 0x0e, 0x10, 1, 4, 255, 255, 255, 0]);
    if routed {
        r.extend_from_slice(&[3, 4]);
        r.extend_from_slice(&server);
        r.extend_from_slice(&[6, 4]);
        r.extend_from_slice(&server);
    }
    r.push(255);
    r.resize(300, 0);
    Some(udp(&[255; 6], server, BROADCAST, 67, 68, &r))
}
fn arp(b: &[u8], server: Ip) -> Option<Vec<u8>> {
    if b.get(14..22)? != [0, 1, 8, 0, 6, 4, 0, 1] || b.get(38..42)? != server {
        return None;
    }
    let mut r = vec![0; 60];
    r[..6].copy_from_slice(&b[6..12]);
    r[6..12].copy_from_slice(&MAC);
    r[12..21].copy_from_slice(&b[12..21]);
    r[21] = 2;
    r[22..28].copy_from_slice(&MAC);
    r[28..32].copy_from_slice(&server);
    r[32..42].copy_from_slice(&b[22..32]);
    Some(r)
}
pub(super) fn local(frame: &[u8]) -> Option<Vec<u8>> {
    respond(frame, None)
}
pub(super) fn private(frame: &[u8], mac: [u8; 6]) -> Option<Vec<u8>> {
    if frame.get(6..12)? != mac {
        return None;
    }
    respond(frame, Some(mac))
}
fn respond(frame: &[u8], private: Option<[u8; 6]>) -> Option<Vec<u8>> {
    match frame.get(12..14)? {
        [8, 6] => return arp(frame, private.map_or(GATEWAY, |mac| [10, 32, mac[4], 1])),
        [8, 0] => {}
        _ => return None,
    }
    let ip = frame.get(14..)?;
    let ip = ip.get(..short(ip.get(2..4)?) as usize)?;
    let header = ip.get(..20)?;
    if header[0] != 0x45 || short(&header[6..]) & 0x3fff != 0 || checksum(sum(0, header)) != [0; 2]
    {
        return None;
    }
    let p = &ip[20..];
    if ip[9] == 17 && p.len() >= 8 && short(p) == 68 && short(&p[2..]) == 67 {
        let request = p.get(8..short(&p[4..]) as usize)?;
        if let Some(mac) = private {
            if request.get(28..34)? != mac {
                return None;
            }
            return dhcp(
                request,
                [10, 32, mac[4], 1],
                [10, 32, mac[4], mac[5]],
                false,
            );
        }
        return dhcp(request, GATEWAY, CLIENT, true);
    }
    if private.is_some() || ip[12..16] != CLIENT {
        return None;
    }
    if ip[9] == 1
        && ip[16..20] == GATEWAY
        && p.len() >= 8
        && p[0] == 8
        && checksum(sum(0, p)) == [0; 2]
    {
        let mut r = p.to_vec();
        r[..4].fill(0);
        let c = checksum(sum(0, &r));
        r[2..4].copy_from_slice(&c);
        return Some(ip_packet(&frame[6..12], GATEWAY, CLIENT, 1, &r));
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Flow {
    mac: [u8; 6],
    src: u16,
    dst: u16,
    ip: Ip,
}
fn outbound(b: &[u8]) -> Option<(Flow, u8, &[u8])> {
    if b.get(..6)? != MAC || b.get(12..14)? != [8, 0] {
        return None;
    }
    let ip = b.get(14..)?;
    let ip = ip.get(..short(ip.get(2..4)?) as usize)?;
    let h = ip.get(..20)?;
    if h[0] != 0x45
        || short(&h[6..]) & 0x3fff != 0
        || checksum(sum(0, h)) != [0; 2]
        || h[12..16] != CLIENT
    {
        return None;
    }
    let p = &ip[20..];
    let proto = h[9];
    let flow = Flow {
        mac: b[6..12].try_into().ok()?,
        src: short(p.get(..2)?),
        dst: short(p.get(2..4)?),
        ip: h[16..20].try_into().ok()?,
    };
    if flow.src == 0 || flow.dst == 0 {
        return None;
    }
    let check = checksum(sum(proto as u32 + p.len() as u32, &ip[12..]));
    match proto {
        17 if p.len() >= 8
            && short(&p[4..]) as usize == p.len()
            && (short(&p[6..]) == 0 || check == [0, 0]) =>
        {
            Some((flow, 17, &p[8..]))
        }
        6 if p.len() >= 20
            && check == [0, 0]
            && (20..=p.len()).contains(&((p[12] >> 4) as usize * 4)) =>
        {
            Some((flow, 6, p))
        }
        _ => None,
    }
}

fn public(ip: Ip) -> bool {
    !matches!(
        ip,
        [0 | 10 | 127 | 224..=255, ..]
            | [169, 254, ..]
            | [100, 64..=127, ..]
            | [172, 16..=31, ..]
            | [192, 168, ..]
            | [198, 18..=19, ..]
    )
}
fn tcp(f: Flow, seq: u32, ack: u32, flags: u8, data: &[u8]) -> Vec<u8> {
    let mut b = vec![0; 20];
    b[..2].copy_from_slice(&f.dst.to_be_bytes());
    b[2..4].copy_from_slice(&f.src.to_be_bytes());
    b[4..8].copy_from_slice(&seq.to_be_bytes());
    b[8..12].copy_from_slice(&ack.to_be_bytes());
    if flags & 2 != 0 {
        b.extend_from_slice(&[2, 4, 5, 180]);
    }
    b[12] = (b.len() as u8 / 4) << 4;
    b[13] = flags;
    b[14..16].copy_from_slice(&65535u16.to_be_bytes());
    b.extend_from_slice(data);
    ip_packet(&f.mac, f.ip, CLIENT, 6, &b)
}
#[cfg(not(target_os = "linux"))]
pub(crate) mod host;
#[cfg(not(target_os = "linux"))]
pub(super) mod cable;
pub(super) mod segments;
mod window;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discovery_request_and_no_broadcast_forwarding() {
        let mut req = vec![0; 240];
        req[..3].copy_from_slice(&[1, 1, 6]);
        req[4..8].copy_from_slice(&[1, 0, 0, 255]);
        req[236..].copy_from_slice(&[99, 130, 83, 99]);
        req.extend_from_slice(&[53, 1, 1, 255]);
        for (op, response) in [(1, 2), (3, 5)] {
            req[242] = op;
            let packet = udp(&[255; 6], [0; 4], BROADCAST, 68, 67, &req);
            assert!(outbound(&packet).is_none());
            let reply = local(&packet).unwrap();
            assert_eq!(reply[42], 2);
            assert_eq!(reply[284], response);
            assert_eq!(reply[46..50], [1, 0, 0, 255]);
            assert_eq!(reply[58..62], CLIENT);
            assert_eq!(checksum(sum(0, &reply[14..34])), [0; 2]);
            assert_eq!(
                checksum(sum(17 + reply.len() as u32 - 34, &reply[26..])),
                [0; 2]
            )
        }
        req[241] = 9;
        assert!(dhcp(&req, GATEWAY, CLIENT, true).is_none())
    }
    #[test]
    fn private_lan_does_not_replace_the_nat_route_or_dns() {
        let mac = [2, 0x41, 0x56, 0x4d, 2, 17];
        let mut req = vec![0; 240];
        req[..3].copy_from_slice(&[1, 1, 6]);
        req[28..34].copy_from_slice(&mac);
        req[236..].copy_from_slice(&[99, 130, 83, 99]);
        req.extend_from_slice(&[53, 1, 1, 255]);
        let mut packet = udp(&[255; 6], [0; 4], BROADCAST, 68, 67, &req);
        packet[6..12].copy_from_slice(&mac);
        let reply = private(&packet, mac).unwrap();
        assert_eq!(&reply[58..62], &[10, 32, 2, 17]);
        assert_eq!(&reply[26..30], &[10, 32, 2, 1]);
        assert_eq!(reply[42 + 240 + 3 + 6 + 6 + 6], 255);
        packet[11] = 9;
        assert!(private(&packet, mac).is_none());
    }
    #[test]
    fn router_answers_only_its_own_address() {
        let client = [2, 0, 0, 1, 2, 3];
        let mut req = [0u8; 42];
        req[6..12].copy_from_slice(&client);
        req[12..22].copy_from_slice(&[8, 6, 0, 1, 8, 0, 6, 4, 0, 1]);
        req[22..28].copy_from_slice(&client);
        req[28..32].copy_from_slice(&CLIENT);
        req[38..42].copy_from_slice(&CLIENT);
        assert!(local(&req).is_none());
        req[38..42].copy_from_slice(&GATEWAY);
        let reply = local(&req).unwrap();
        assert_eq!(reply[20..22], [0, 2]);
        assert_eq!(reply[22..28], MAC);
        assert_eq!(reply[28..32], GATEWAY);
        assert_eq!(reply[32..38], client);
        assert_eq!(reply[38..42], CLIENT);
    }

    #[test]
    fn checks_tcp_offsets_and_checksums() {
        let flow = Flow {
            mac: MAC,
            src: 443,
            dst: 35000,
            ip: [1, 1, 1, 1],
        };
        let reply = tcp(flow, 11, 22, 0x18, b"abcdefg");
        assert_eq!(checksum(sum(6 + 27, &reply[26..])), [0; 2]);
        let mut packet = ip_packet(&MAC, CLIENT, flow.ip, 6, &{
            let mut segment = reply[34..].to_vec();
            segment[16..18].fill(0);
            segment
        });
        let (f, proto, p) = outbound(&packet).unwrap();
        assert_eq!((f.src, f.dst, proto), (35000, 443, 6));
        assert_eq!(&p[20..], b"abcdefg");
        packet[54] ^= 1;
        assert!(outbound(&packet).is_none());
        for malformed in [0x00, 0x40, 0xf0] {
            let mut segment = padded_segment();
            segment[12] = malformed;
            let b = ip_packet(&MAC, CLIENT, flow.ip, 6, &segment);
            assert!(outbound(&b).is_none());
        }
        fn padded_segment() -> [u8; 20] {
            let mut p = [0u8; 20];
            p[..4].copy_from_slice(&[12, 34, 56, 78]);
            p
        }
    }

    #[test]
    fn checked_datagrams_only() {
        let mut b = udp(&MAC, CLIENT, GATEWAY, 10000, 53, b"test message");
        assert_eq!(outbound(&b).unwrap().2, b"test message");
        b[43] ^= 1;
        assert!(outbound(&b).is_none());
        for i in 0..b.len() {
            let _ = local(&b[..i]);
            let _ = outbound(&b[..i]);
        }
        assert!(!public([127, 0, 0, 1]));
        assert!(!public([192, 168, 0, 4]));
        assert!(!public(GATEWAY));
        assert!(!public(BROADCAST));
        assert!(public([8, 8, 8, 8]))
    }
}
