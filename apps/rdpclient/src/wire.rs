//! MS-RDPBCGR slow path over enhanced RDP security (TLS).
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
    fn send(&mut self, data: &[u8]) -> Result<()>;
    fn read(&mut self, data: &mut [u8]) -> Result<()>;
    fn secure(&mut self) -> Result<()>;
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
    if h[..2] != [3, 0] || h[4..] != [2, 240, 128] || !(8..=16384).contains(&len) {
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
    let mut p = receive(io)?;
    let mut payload = &p[..];
    let h = take(&mut payload, 6)?;
    if h[0] != 104
        || h[3..5] != c.global.to_be_bytes()
        || h[5] != 112
        || (c.server != 0 && h[1..3] != (c.server - 1001).to_be_bytes())
        || per_length(&mut payload)? != payload.len()
    {
        return Err(BAD);
    }
    p.drain(..p.len() - payload.len());
    Ok(p)
}
fn initial() -> Vec<u8> {
    let mut blocks = words(&[0xc001, 146, 4, 8, 1024, 768, 0xca01, 0xaa03]);
    blocks.resize(140, 0);
    blocks.extend(words(&[24, 9, 2, 0xc002, 12, 0, 0, 0, 0]));
    let n = blocks.len() as u8;
    let mut gcc = vec![
        0,
        5,
        0,
        20,
        124,
        0,
        1,
        128,
        14 + n,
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
        128,
        n,
    ];
    gcc.extend(blocks);
    let mut body = vec![4, 1, 1, 4, 1, 1, 1, 1, 255];
    for _ in 0..3 {
        body.extend([
            48, 26, 2, 1, 34, 2, 1, 2, 2, 1, 0, 2, 1, 1, 2, 1, 0, 2, 1, 1, 2, 3, 0, 255, 248, 2, 1,
            2,
        ]);
    }
    body.extend([4, 129, gcc.len() as u8]);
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
fn dimensions(c: &mut Channels, p: &[u8]) -> Result<(u16, u16)> {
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
            if word(cap, 4)? != 32 || w == 0 || h == 0 || w as usize * h as usize > 9_000_000 {
                return Err("Bildformat nicht unterstützt");
            }
            return Ok((w, h));
        }
    }
    Err(BAD)
}

pub fn connect(io: &mut impl Link, user: &str, password: &str) -> Result<(Channels, u16, u16)> {
    for s in [user, password] {
        if s.is_empty() || s.contains('\0') || s.encode_utf16().count() > 512 {
            return Err("Anmeldedaten prüfen");
        }
    }
    io.send(&[3, 0, 0, 19, 14, 224, 0, 0, 0, 0, 0, 1, 0, 8, 0, 1, 0, 0, 0])?;
    let mut reply = [0; 19];
    io.read(&mut reply)?;
    if reply[..6] == [3, 0, 0, 19, 14, 208] && reply[11] == 3 && reply[13..] == [8, 0, 5, 0, 0, 0] {
        return Err("Dieser Server verlangt NLA (CredSSP). Noch nicht verfügbar.");
    }
    if reply[..6] != [3, 0, 0, 19, 14, 208] || reply[11] != 2 || reply[13..] != [8, 0, 1, 0, 0, 0] {
        return Err("Server unterstützt diesen RDP-TLS-Modus nicht");
    }
    io.secure()?;
    mcs(io, &initial())?;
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
    let (domain, user) = user.split_once('\\').unwrap_or(("", user));
    if user.is_empty() {
        return Err("Kontoname fehlt");
    }
    let mut info = words(&[
        64,
        0,
        0,
        0,
        24,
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
    let sent = global(&c, io, &info);
    wipe(&mut info);
    sent?;
    if indication(&c, io).map_err(|_| "Anmeldung fehlgeschlagen")?
        != words(&[128, 0, 0x3ff, 16, 7, 0, 2, 0, 4, 0])
    {
        return Err(BAD);
    }
    let demand = indication(&c, io)?;
    let (w, h) = dimensions(&mut c, &demand)?;
    // Request uncompressed BGRX updates and slow-path input.
    global(
        &c,
        io,
        &words(&[
            72, 19, c.user, c.share[0], c.share[1], c.server, 0, 56, 2, 0, 1, 24, 1, 3, 512, 0, 0,
            4, 0, 0, 0, 1, 2, 28, 32, 1, 1, 1, w, h, 0, 1, 0, 0, 1, 0,
        ]),
    )?;
    let mut finalise = data(&c, 31, &[1, c.server]);
    finalise.extend(data(&c, 20, &[4, 0, 0, 0]));
    finalise.extend(data(&c, 20, &[1, 0, 0, 0]));
    finalise.extend(data(&c, 39, &[0, 0, 3, 50]));
    global(&c, io, &finalise)?;
    for k in [31, 20, 20, 40] {
        let p = indication(&c, io)?;
        if word(&p, 14)? != k {
            return Err(BAD);
        }
    }
    Ok((c, w, h))
}

pub fn update(c: &Channels, io: &mut impl Link, w: usize, pixels: &mut [u32]) -> Result<()> {
    let p = indication(c, io)?;
    if word(&p, 0)? as usize != p.len()
        || word(&p, 2)? != 23
        || word(&p, 14)? != 2
        || word(&p, 18)? != 1
    {
        return Err(BAD);
    }
    let count = word(&p, 20)?;
    let mut rem = &p[22..];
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
            || field(12) != 32
            || field(14) != 0
            || raw.len() != stride * rows * 4
        {
            return Err(BAD);
        }
        for (row, line) in raw.chunks_exact(stride * 4).enumerate() {
            let start = (bottom - row) * w + x;
            for (dst, src) in pixels[start..=start + right - x]
                .iter_mut()
                .zip(line.chunks_exact(4))
            {
                *dst = u32::from_le_bytes([src[0], src[1], src[2], 255]);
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
