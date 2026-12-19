//! MS-RDPBCGR slow and fast paths over enhanced RDP security (TLS).
extern crate alloc;
use alloc::{vec, vec::Vec};
pub type Result<T> = core::result::Result<T, &'static str>;
const BAD: &str = "Unerwartete RDP-Antwort";
#[derive(Debug, PartialEq, Eq)]
pub struct Channels {
    user: u16,
    global: u16,
    server: u16,
    share: [u16; 2],
}

pub trait Link {
    fn preferences(&self) -> (u16, u16, u16) {
        (1024, 768, 0x409)
    }
    fn send(&mut self, data: &[u8]) -> Result<()>;
    fn read(&mut self, data: &mut [u8]) -> Result<()>;
    fn secure(&mut self) -> Result<()>;
    fn nla(&mut self, _user: &str, _password: &str) -> Result<()> {
        Err("CredSSP nicht verfügbar")
    }
}

fn per_length(p: &mut &[u8]) -> Result<usize> {
    let n = take(p, 1)?[0] as usize;
    if n < 128 {
        Ok(n)
    } else {
        Ok(((n & 127) << 8) | take(p, 1)?[0] as usize)
    }
}
fn ber<'a>(p: &mut &'a [u8], tag: &[u8]) -> Result<&'a [u8]> {
    if take(p, tag.len())? != tag {
        return Err(BAD);
    }
    let n = match take(p, 1)?[0] {
        x @ 0..=127 => x as usize,
        129 => take(p, 1)?[0] as usize,
        130 => u16::from_be_bytes(take(p, 2)?.try_into().unwrap()) as usize,
        _ => return Err(BAD),
    };
    take(p, n)
}
fn global_id(mut packet: &[u8]) -> Result<u16> {
    let mut response = ber(&mut packet, &[127, 102])?;
    if !packet.is_empty() || ber(&mut response, &[10])? != [0] {
        return Err(BAD);
    }
    ber(&mut response, &[2])?;
    ber(&mut response, &[48])?;
    let mut gcc = ber(&mut response, &[4])?;
    if !response.is_empty() || take(&mut gcc, 7)? != [0, 5, 0, 20, 124, 0, 1] {
        return Err(BAD);
    }
    per_length(&mut gcc)?;
    // ConferenceCreateResponse, node ID, tag, result and a single H.221 key.
    if take(&mut gcc, 1)? != [20] {
        return Err(BAD);
    }
    take(&mut gcc, 2)?;
    let len = per_length(&mut gcc)?;
    take(&mut gcc, len)?;
    if take(&mut gcc, 8)? != b"\0\x01\xc0\0McDn" || per_length(&mut gcc)? != gcc.len() {
        return Err(BAD);
    }
    let mut id = None;
    while !gcc.is_empty() {
        let len = word(gcc, 2)? as usize;
        if len < 4 {
            return Err(BAD);
        }
        let block = take(&mut gcc, len)?;
        if word(block, 0)? == 0x0c03 {
            let channel = word(block, 4)?;
            if id.is_some() || channel < 1001 || word(block, 6)? != 0 {
                return Err(BAD);
            }
            id = Some(channel);
        }
    }
    id.ok_or(BAD)
}

fn words(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn word(data: &[u8], i: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        data.get(i..i + 2).ok_or(BAD)?.try_into().unwrap(),
    ))
}
fn take<'a>(p: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (a, b) = p.split_at_checked(n).ok_or(BAD)?;
    *p = b;
    Ok(a)
}
fn mcs(io: &mut impl Link, p: &[u8]) -> Result<()> {
    let [a, b] = ((p.len() + 7) as u16).to_be_bytes();
    io.send(&[&[3, 0, a, b, 2, 240, 128][..], p].concat())
}
fn receive(io: &mut impl Link) -> Result<Vec<u8>> {
    let mut h = [0; 7];
    io.read(&mut h)?;
    let len = u16::from_be_bytes([h[2], h[3]]) as usize;
    if h[..2] != [3, 0] || h[4..] != [2, 240, 128] || !(8..=65535).contains(&len) {
        return Err(BAD);
    }
    let mut p = vec![0; len - 7];
    io.read(&mut p)?;
    Ok(p)
}
fn global(c: &Channels, io: &mut impl Link, p: &[u8]) -> Result<()> {
    let [a, b] = (0x8000 | p.len() as u16).to_be_bytes();
    let mut packet = vec![3, 0, 0, 0, 2, 240, 128, 100, 0, 0, 0, 0, 112, a, b];
    packet[8..10].copy_from_slice(&(c.user - 1001).to_be_bytes());
    packet[10..12].copy_from_slice(&c.global.to_be_bytes());
    packet.extend_from_slice(p);
    let len = packet.len() as u16;
    packet[2..4].copy_from_slice(&len.to_be_bytes());
    let result = io.send(&packet);
    wipe(&mut packet);
    result
}
pub fn wipe(bytes: &mut [u8]) {
    for b in bytes {
        unsafe { core::ptr::write_volatile(b, 0) }
    }
}
fn indication(c: &Channels, io: &mut impl Link) -> Result<Vec<u8>> {
    decode_indication(c, receive(io)?)
}
fn decode_indication(c: &Channels, mut p: Vec<u8>) -> Result<Vec<u8>> {
    let mut payload = &p[..];
    let h = take(&mut payload, 6)?;
    if h[0] != 104
        || h[3..5] != c.global.to_be_bytes()
        || h[5] & 0x3f != 0x30
        || (c.server != 0 && h[1..3] != (c.server - 1001).to_be_bytes())
        || per_length(&mut payload)? != payload.len()
    {
        return Err(BAD);
    }
    p.drain(..p.len() - payload.len());
    Ok(p)
}
fn initial(protocol: u16, (width, height, kbd): (u16, u16, u16)) -> Vec<u8> {
    let mut blocks = words(&[0xc001, 216, 4, 8, width, height, 0xca01, 0xaa03]);
    blocks.extend((kbd as u32).to_le_bytes());
    blocks.extend(19045u32.to_le_bytes());
    blocks.extend("anyOS".encode_utf16().flat_map(u16::to_le_bytes));
    blocks.resize(56, 0);
    blocks.extend(words(&[4, 0, 0, 0, 12, 0]));
    blocks.resize(132, 0);
    blocks.extend(words(&[0xca01, 1, 0, 0]));
    blocks.extend(words(&[24, 15, 3]));
    blocks.resize(212, 0);
    blocks.extend(words(&[
        protocol, 0, 0xc004, 12, 0x0d, 0, 0, 0, 0xc002, 12, 0, 0, 0, 0, 0xc003, 8, 0, 0,
    ]));
    let n = blocks.len() as u16;
    let mut gcc = vec![
        0,
        5,
        0,
        20,
        124,
        0,
        1,
        (0x80 | ((14 + n) >> 8)) as u8,
        (14 + n) as u8,
        0,
        8,
        0,
        16,
        0,
        1,
        192,
        0,
        68,
        117,
        99,
        97,
        (0x80 | ((n) >> 8)) as u8,
        n as u8,
    ];
    gcc.extend(blocks);
    let mut body = vec![4, 1, 1, 4, 1, 1, 1, 1, 255];
    for values in [
        [34u16, 2, 0, 1, 0, 1, 65535, 2],
        [1, 1, 1, 1, 0, 1, 1056, 2],
        [65535, 64535, 65535, 1, 0, 1, 65535, 2],
    ] {
        let start = body.len();
        body.extend([48, 0]);
        for v in values {
            if v < 128 {
                body.extend([2, 1, v as u8]);
            } else {
                body.extend([2, 2]);
                body.extend(v.to_be_bytes());
            }
        }
        body[start + 1] = (body.len() - start - 2) as u8;
    }
    body.extend([4, 130]);
    body.extend((gcc.len() as u16).to_be_bytes());
    body.extend(gcc);
    let [hi, lo] = (body.len() as u16).to_be_bytes();
    let mut out = vec![127, 101, 130, hi, lo];
    out.extend(body);
    out
}
fn data(c: &Channels, kind: u16, body: &[u16]) -> Vec<u8> {
    let n = body.len() as u16 * 2;
    let mut p = words(&[
        18 + n,
        23,
        c.user,
        c.share[0],
        c.share[1],
        256,
        18 + n,
        kind,
        0,
    ]);
    p.extend(words(body));
    p
}
pub fn input(c: &Channels, io: &mut impl Link, event: [u16; 4]) -> Result<()> {
    let [code, flags, x, y] = event;
    global(c, io, &data(c, 28, &[1, 0, 0, 0, code, flags, x, y]))
}
fn dimensions(c: &mut Channels, p: &[u8]) -> Result<(u16, u16, u16)> {
    if word(p, 0)? as usize != p.len() || word(p, 2)? != 17 || word(p, 4)? < 1001 {
        return Err(BAD);
    }
    c.server = word(p, 4)?;
    c.share = [word(p, 6)?, word(p, 8)?];
    let mut caps = p.get(14 + word(p, 10)? as usize..).ok_or(BAD)?;
    let count = word(caps, 0)?;
    take(&mut caps, 4)?;
    for _ in 0..count {
        let kind = word(caps, 0)?;
        let n = word(caps, 2)? as usize;
        if n < 4 {
            return Err(BAD);
        }
        let cap = take(&mut caps, n)?;
        if kind == 2 {
            let (w, h) = (word(cap, 12)?, word(cap, 14)?);
            if !matches!(word(cap, 4)?, 16 | 24 | 32)
                || w == 0
                || h == 0
                || w as usize * h as usize > 9_000_000
            {
                return Err("Bildformat nicht unterstützt");
            }
            return Ok((w, h, word(cap, 4)?));
        }
    }
    Err(BAD)
}

// MS-RDPBCGR 2.2.1.13.2. Request fast-path bitmap output without drawing orders or caches.
// Use the bitmap path for both anyOS and Windows.
fn confirm(c: &Channels, w: u16, h: u16, depth: u16, kbd: u16) -> Vec<u8> {
    let mut p = words(&[0, 19, c.user, c.share[0], c.share[1], c.server, 6, 0]);
    p.extend(b"anyOS\0");
    let start = p.len();
    p.extend([0; 4]);
    let mut count = 0u16;
    let mut cap = |id: u16, len: u16, values: &[u16]| {
        let end = p.len() + len as usize;
        p.extend(words(&[id, len]));
        p.extend(words(values));
        p.resize(end, 0);
        count += 1;
    };
    cap(1, 24, &[1, 3, 512, 0, 0, 5, 0, 0, 0, 1]);
    cap(
        2,
        28,
        &[depth, 1, 1, 1, w, h, 0, 1, (depth != 32) as u16, 0, 1, 0],
    );
    cap(3, 88, &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 20, 0, 1, 0, 0x2a]);
    cap(4, 40, &[]);
    cap(5, 12, &[0, 0, 2, 2]);
    cap(7, 12, &[]);
    cap(8, 10, &[1, 20, 20]);
    cap(9, 8, &[]);
    cap(10, 8, &[6]);
    cap(12, 8, &[]);
    cap(13, 88, &[1, 0, kbd, 0, 4, 0, 0, 0, 12, 0]);
    cap(14, 8, &[1]);
    cap(15, 8, &[]);
    cap(16, 52, &[]);
    let len = p.len() as u16;
    p[..2].copy_from_slice(&len.to_le_bytes());
    p[14..16].copy_from_slice(&(len - start as u16).to_le_bytes());
    p[start..start + 2].copy_from_slice(&count.to_le_bytes());
    p
}

pub fn connect(io: &mut impl Link, user: &str, password: &str) -> Result<(Channels, u16, u16)> {
    for s in [user, password] {
        if s.is_empty() || s.contains('\0') || s.encode_utf16().count() > 512 {
            return Err("Anmeldedaten prüfen");
        }
    }
    io.send(&[3, 0, 0, 19, 14, 224, 0, 0, 0, 0, 0, 1, 0, 8, 0, 11, 0, 0, 0])?;
    let mut reply = [0; 19];
    io.read(&mut reply)?;
    if reply[..6] == [3, 0, 0, 19, 14, 208] && reply[11] == 3 && reply[13..] == [8, 0, 5, 0, 0, 0] {
        return Err("Server lehnt die CredSSP-Aushandlung ab.");
    }
    if reply[..6] != [3, 0, 0, 19, 14, 208]
        || reply[11] != 2
        || !matches!(reply[13..], [8, 0, 1 | 2 | 8, 0, 0, 0])
    {
        return Err("Server unterstützt diesen RDP-TLS-Modus nicht");
    }
    if reply[15] == 1 && user.contains('@') {
        return Err("Für Kerberos muss der Server NLA unterstützen.");
    }
    io.secure()?;
    if reply[15] != 1 {
        io.nla(user, password)?;
    }
    if reply[15] == 8 {
        let mut authorization = [0; 4];
        io.read(&mut authorization)?;
        if authorization != [0; 4] {
            return Err("RDP-Anmeldung nicht zugelassen.");
        }
    }
    let preferences = io.preferences();
    mcs(io, &initial(reply[15] as u16, preferences))?;
    let global_channel = global_id(&receive(io)?)?;
    mcs(io, &[4, 1, 0, 1, 0])?;
    mcs(io, &[40])?;
    let attach = receive(io)?;
    let [46, 0, a, b] = attach[..] else {
        return Err(BAD);
    };
    let user_id = u16::from_be_bytes([a, b]).checked_add(1001).ok_or(BAD)?;
    if user_id == global_channel {
        return Err(BAD);
    }
    let mut c = Channels {
        user: user_id,
        global: global_channel,
        server: 0,
        share: [0; 2],
    };
    for id in [user_id, global_channel] {
        let [hi, lo] = id.to_be_bytes();
        mcs(io, &[56, a, b, hi, lo])?;
        if receive(io)? != [62, 0, a, b, hi, lo, hi, lo] {
            return Err(BAD);
        }
    }
    // CredSSP already delegated credentials inside the protected context.
    let password = if reply[15] != 1 { "" } else { password };
    let (domain, user) = user.split_once('\\').unwrap_or(("", user));
    if user.is_empty() {
        return Err("Kontoname fehlt");
    }
    let mut info = words(&[
        64,
        0,
        0,
        0,
        if reply[15] == 1 { 0x1b } else { 0x173 },
        0,
        domain.encode_utf16().count() as u16 * 2,
        user.encode_utf16().count() as u16 * 2,
        password.encode_utf16().count() as u16 * 2,
        0,
        0,
    ]);
    info.reserve(2060);
    for s in [domain, user, password, "", ""] {
        info.extend(s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    if reply[15] != 1 {
        info.extend(words(&[2, 2, 0, 2, 0]));
        info.resize(info.len() + 172, 0);
        info.extend(words(&[0, 0, 0x07, 0, 0, 0, 0]));
    }
    let sent = global(&c, io, &info);
    wipe(&mut info);
    sent?;
    if indication(&c, io).map_err(|_| "Anmeldung fehlgeschlagen")?
        != words(&[128, 0, 0x3ff, 16, 7, 0, 2, 0, 4, 0])
    {
        return Err(BAD);
    }
    let demand = indication(&c, io)?;
    let (w, h, depth) = dimensions(&mut c, &demand)?;
    global(&c, io, &confirm(&c, w, h, depth, preferences.2))?;
    for message in [
        data(&c, 31, &[1, c.server]),
        data(&c, 20, &[4, 0, 0, 0]),
        data(&c, 20, &[1, 0, 0, 0]),
        data(&c, 39, &[0, 0, 3, 50]),
    ] {
        global(&c, io, &message)?;
    }
    for k in [31, 20, 20, 40] {
        let p = indication(&c, io)?;
        if word(&p, 14)? != k {
            return Err(BAD);
        }
    }
    if reply[15] != 1 {
        global(&c, io, &data(&c, 33, &[1, 0, 0, 0, w - 1, h - 1]))?;
    }
    Ok((c, w, h))
}

pub fn update(c: &Channels, io: &mut impl Link, w: usize, pixels: &mut [u32]) -> Result<()> {
    let mut header = [0; 2];
    io.read(&mut header)?;
    if header == [3, 0] {
        let mut h = [0; 5];
        io.read(&mut h)?;
        if h[2..] != [2, 240, 128] {
            return Err(BAD);
        }
        let len = u16::from_be_bytes([h[0], h[1]]) as usize;
        let mut body = vec![0; len.checked_sub(7).ok_or(BAD)?];
        io.read(&mut body)?;
        let p = decode_indication(c, body)?;
        if word(&p, 0)? as usize != p.len() || word(&p, 2)? != 23 {
            return Err(BAD);
        }
        return match word(&p, 14)? {
            47 if p.get(18..22) == Some(&[0; 4]) => Ok(()),
            27 | 31 | 38 | 40 => Ok(()),
            2 if word(&p, 18)? == 3 => Ok(()),
            2 => bitmap(&p[18..], w, pixels),
            _ => Err(BAD),
        };
    }
    if header[0] != 0 {
        return Err(BAD);
    }
    let n = if header[1] & 128 == 0 {
        (header[1] as usize).checked_sub(2)
    } else {
        let mut low = [0];
        io.read(&mut low)?;
        (u16::from_be_bytes([header[1] & 127, low[0]]) as usize).checked_sub(3)
    };
    let mut packet = vec![0; n.ok_or(BAD)?];
    io.read(&mut packet)?;
    let mut rem = &packet[..];
    while !rem.is_empty() {
        let kind = take(&mut rem, 1)?[0];
        let size = word(&rem, 0)? as usize;
        take(&mut rem, 2)?;
        let payload = take(&mut rem, size)?;
        match kind {
            1 => bitmap(payload, w, pixels)?,
            3 | 5 | 6 | 8..=12 => (),
            0 if payload == [0, 0] => (),
            _ => return Err("Unbekanntes RDP-Grafikformat"),
        }
    }
    Ok(())
}
fn bitmap(p: &[u8], w: usize, pixels: &mut [u32]) -> Result<()> {
    if word(p, 0)? != 1 {
        return Err(BAD);
    }
    let count = word(p, 2)?;
    let mut rem = &p[4..];
    for _ in 0..count {
        let rect = take(&mut rem, 18)?;
        let field = |i| u16::from_le_bytes([rect[i], rect[i + 1]]) as usize;
        let (x, y, right, bottom, stride, rows) =
            (field(0), field(2), field(4), field(6), field(8), field(10));
        let raw = take(&mut rem, field(16))?;
        if w == 0
            || x > right
            || right >= w
            || y > bottom
            || bottom >= pixels.len() / w
            || stride < right + 1 - x
            || rows != bottom + 1 - y
            || stride > w + 3
            || stride * rows > 9_000_000
        {
            return Err(BAD);
        }
        let bytes = match field(12) {
            16 => 2,
            24 => 3,
            32 => 4,
            _ => return Err(BAD),
        };
        let compressed;
        let (raw, pitch) = match field(14) {
            0 => (raw, (stride * bytes + 3) & !3),
            f @ (1 | 0x401) if bytes != 4 => {
                let body = if f == 1 {
                    raw.get(8..).ok_or(BAD)?
                } else {
                    raw
                };
                compressed = interleaved(body, stride, rows, bytes)?;
                (compressed.as_slice(), stride * bytes)
            }
            _ => return Err(BAD),
        };
        if raw.len() != pitch * rows {
            return Err(BAD);
        }
        for (row, line) in raw.chunks_exact(pitch).enumerate() {
            let start = (bottom - row) * w + x;
            for (dst, src) in pixels[start..=start + right - x]
                .iter_mut()
                .zip(line.chunks_exact(bytes))
            {
                *dst = if bytes == 2 {
                    let v = u16::from_le_bytes([src[0], src[1]]) as u32;
                    0xff000000
                        | (((v >> 11) * 255 / 31) << 16)
                        | ((((v >> 5) & 63) * 255 / 63) << 8)
                        | ((v & 31) * 255 / 31)
                } else {
                    u32::from_le_bytes([src[0], src[1], src[2], 255])
                };
            }
        }
    }
    if rem.is_empty() {
        Ok(())
    } else {
        Err(BAD)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interleaved_rows_and_bounds() {
        // Red run, then copy previous row and invert the second pixel.
        assert_eq!(
            interleaved(&[0x62, 0, 0xf8, 1, 0x21], 2, 2, 2).unwrap(),
            [0, 0xf8, 0, 0xf8, 0, 0xf8, 0xff, 7]
        );
        for bad in [
            &[0x62, 0][..],
            &[0x63, 0, 0],
            &[0xf0, 0, 0],
            &[0xf2, 8, 0],
            &[0x82, 1, 2],
        ] {
            assert!(interleaved(bad, 2, 1, 2).is_err());
        }
    }

    #[test]
    fn bitmap_565_with_header_crops_padding_and_flips_rows() {
        let mut p = words(&[1, 1, 1, 0, 1, 1, 2, 2, 16, 1, 14, 0, 6, 4, 8]);
        p.extend([0x62, 0, 0xf8, 0x62, 0x1f, 0]);
        let mut pixels = [0; 4];
        bitmap(&p, 2, &mut pixels).unwrap();
        assert_eq!(pixels, [0, 0xff0000ff, 0, 0xffff0000]);
        for i in 0..p.len() {
            assert!(bitmap(&p[..i], 2, &mut pixels).is_err());
        }
    }

    #[test]
    fn read_assigned_global_channel_and_reject_truncation() {
        let response = [
            127, 102, 40, 10, 1, 0, 2, 1, 0, 48, 0, 4, 30, 0, 5, 0, 20, 124, 0, 1, 42, 20, 118, 10,
            1, 1, 0, 1, 192, 0, 77, 99, 68, 110, 8, 3, 12, 8, 0, 0x55, 0x04, 0, 0,
        ];
        assert_eq!(global_id(&response), Ok(0x455));
        for n in 0..response.len() {
            assert!(global_id(&response[..n]).is_err());
        }
    }

    #[test]
    fn input_uses_assigned_user_global_and_share() {
        struct Capture;
        impl Link for Capture {
            fn send(&mut self, data: &[u8]) -> Result<()> {
                assert_eq!(&data[8..12], &[1, 0, 4, 0x55]);
                assert_eq!(&data[19..25], &[0xe9, 4, 0x34, 0x12, 0x78, 0x56]);
                Ok(())
            }
            fn read(&mut self, _: &mut [u8]) -> Result<()> {
                panic!()
            }
            fn secure(&mut self) -> Result<()> {
                panic!()
            }
        }
        let channels = Channels {
            user: 1257,
            global: 0x455,
            server: 1002,
            share: [0x1234, 0x5678],
        };
        input(&channels, &mut Capture, [4, 0, 28, 0]).unwrap();
    }
}

// MS-RDPBCGR 2.2.9.1.1.3.1.2.4. Background pixels refer to the
// previous scanline in wire order, never to the desktop framebuffer.
fn interleaved(mut p: &[u8], w: usize, h: usize, b: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut fg = [255u8; 3];
    let mut bg = false;
    while !p.is_empty() {
        let header = take(&mut p, 1)?[0];
        let (op, mut n) = match header {
            0..=191 => (header >> 5, usize::from(header & 31)),
            192..=239 => (header >> 4, usize::from(header & 15)),
            240..=248 => {
                let n = word(p, 0)?;
                take(&mut p, 2)?;
                (header & 15, n as usize)
            }
            249 | 250 => (header, 8),
            253 | 254 => (header, 1),
            _ => return Err(BAD),
        };
        if header < 240 {
            if matches!(op, 2 | 13) {
                n = if n == 0 {
                    1 + take(&mut p, 1)?[0] as usize
                } else {
                    n * 8
                };
            } else if n == 0 {
                n = (if header < 192 { 32 } else { 16 }) + take(&mut p, 1)?[0] as usize;
            }
        }
        let op = match op {
            12 => 6,
            13 => 7,
            14 => 8,
            x => x,
        };
        if op == 8 {
            n *= 2
        }
        let at = out.len() / b;
        if n == 0 || at + n > w * h {
            return Err(BAD);
        }
        if matches!(op, 6 | 7) {
            fg[..b].copy_from_slice(take(&mut p, b)?)
        }
        let colors = match op {
            3 => take(&mut p, b)?,
            8 => take(&mut p, 2 * b)?,
            _ => &[][..],
        };
        let masks = match op {
            2 | 7 => take(&mut p, n.div_ceil(8))?,
            249 => &[3][..],
            250 => &[5][..],
            _ => &[][..],
        };
        if op == 4 {
            out.extend_from_slice(take(&mut p, n * b)?);
        } else {
            for i in 0..n {
                let xor = match op {
                    0 => bg && i == 0 && at != w,
                    1 | 6 => true,
                    2 | 7 | 249 | 250 => masks[i / 8] & (1 << (i % 8)) != 0,
                    3 | 8 | 253 | 254 => false,
                    _ => return Err(BAD),
                };
                for k in 0..b {
                    let value = match op {
                        3 => colors[k],
                        8 => colors[(i % 2) * b + k],
                        253 => 255,
                        254 => 0,
                        _ => {
                            let prev = if at + i < w {
                                0
                            } else {
                                out[out.len() - w * b]
                            };
                            prev ^ if xor { fg[k] } else { 0 }
                        }
                    };
                    out.push(value);
                }
            }
        }
        bg = op == 0;
    }
    if out.len() != w * h * b {
        return Err(BAD);
    }
    Ok(out)
}
