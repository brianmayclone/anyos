// SPDX-License-Identifier: MIT
//! Reception of group frames under TKIP (IEEE 802.11-2020, 12.5.2). Access
//! points that also admit WPA stations still send their group traffic this way.
//! There is no TKIP transmission: the station's own traffic uses CCMP.
use zeroize::Zeroize;

pub(crate) enum Verdict {
    /// Payload length without header and trailers
    Good(usize),
    Ignored,
    /// Correct checksum, wrong Michael code. This needs countermeasures.
    Forged,
}

pub(crate) struct Slot {
    key: [u8; 16],
    mic: [u8; 8],
    rx: [u64; 17],
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.key.zeroize();
        self.mic.zeroize();
    }
}

/// Multiply by two in the AES field.
const fn double(v: u8) -> u8 {
    (v << 1) ^ if v & 128 != 0 { 0x1b } else { 0 }
}
/// The substitution of TKIP: the AES S-box times two and three.
const SBOX: [u16; 256] = {
    let mut table = [0u16; 256];
    let (mut p, mut q) = (1u8, 1u8);
    loop {
        // `p` runs through the powers of three, `q` through their inverses.
        p = p ^ double(p);
        q ^= q << 1;
        q ^= q << 2;
        q ^= q << 4;
        if q & 128 != 0 {
            q ^= 9;
        }
        let s = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4) ^ 0x63;
        table[p as usize] = (double(s) as u16) << 8 | (double(s) ^ s) as u16;
        if p == 1 {
            break;
        }
    }
    table[0] = 0xc6a5;
    table
};
fn substitute(v: u16) -> u16 {
    SBOX[usize::from(v & 255)] ^ SBOX[usize::from(v >> 8)].swap_bytes()
}

/// Both phases of the key mixing, for one packet number.
fn packet_key(key: &[u8; 16], sender: &[u8; 6], tsc: u64) -> [u8; 16] {
    let word = |i: usize| u16::from_le_bytes([key[2 * i], key[2 * i + 1]]);
    let address = |i: usize| u16::from_le_bytes([sender[2 * i], sender[2 * i + 1]]);
    let mut p = [(tsc >> 16) as u16, (tsc >> 32) as u16, address(0), address(1), address(2)];
    for i in 0..8u16 {
        let j = usize::from(i & 1);
        for n in 0..5 {
            let k = word(j + 2 * (n % 4));
            p[n] = p[n].wrapping_add(substitute(p[(n + 4) % 5] ^ k));
        }
        p[4] = p[4].wrapping_add(i);
    }
    let low = tsc as u16;
    let mut q = [p[0], p[1], p[2], p[3], p[4], p[4].wrapping_add(low)];
    for n in 0..6 {
        q[n] = q[n].wrapping_add(substitute(q[(n + 5) % 6] ^ word(n)));
    }
    q[0] = q[0].wrapping_add((q[5] ^ word(6)).rotate_right(1));
    q[1] = q[1].wrapping_add((q[0] ^ word(7)).rotate_right(1));
    for n in 2..6 {
        q[n] = q[n].wrapping_add(q[n - 1].rotate_right(1));
    }
    let mut seed = [0; 16];
    seed[0] = (low >> 8) as u8;
    seed[1] = ((low >> 8) as u8 | 0x20) & 0x7f;
    seed[2] = low as u8;
    seed[3] = ((q[5] ^ word(0)) >> 1) as u8;
    for (out, v) in seed[4..].chunks_exact_mut(2).zip(q) {
        out.copy_from_slice(&v.to_le_bytes());
    }
    p.zeroize();
    q.zeroize();
    seed
}

fn rc4(mut seed: [u8; 16], data: &mut [u8]) {
    let mut s = [0u8; 256];
    for (i, v) in s.iter_mut().enumerate() {
        *v = i as u8;
    }
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(seed[i % 16]);
        s.swap(i, usize::from(j));
    }
    let (mut i, mut j) = (0u8, 0u8);
    for byte in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[usize::from(i)]);
        s.swap(usize::from(i), usize::from(j));
        *byte ^= s[usize::from(s[usize::from(i)].wrapping_add(s[usize::from(j)]))];
    }
    s.zeroize();
    seed.zeroize();
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |c, _| c >> 1 ^ if c & 1 != 0 { 0xedb8_8320 } else { 0 })
    })
}

fn michael(key: &[u8; 8], parts: [&[u8]; 4]) -> [u8; 8] {
    let half = |at: usize| u32::from_le_bytes([key[at], key[at + 1], key[at + 2], key[at + 3]]);
    let (mut l, mut r) = (half(0), half(4));
    let mut mix = |word: u32| {
        l ^= word;
        r ^= l.rotate_left(17);
        l = l.wrapping_add(r);
        r ^= (l & 0xff00_ff00) >> 8 | (l & 0x00ff_00ff) << 8;
        l = l.wrapping_add(r);
        r ^= l.rotate_left(3);
        l = l.wrapping_add(r);
        r ^= l.rotate_right(2);
        l = l.wrapping_add(r);
    };
    let (mut word, mut have) = (0u32, 0);
    for byte in parts.into_iter().flatten().chain(&[0x5a]) {
        word |= u32::from(*byte) << (8 * have);
        have += 1;
        if have == 4 {
            mix(word);
            (word, have) = (0, 0);
        }
    }
    // Four zeros at least, then up to the next full word
    mix(word);
    if have != 0 {
        mix(0);
    }
    let mut out = [0; 8];
    out[..4].copy_from_slice(&l.to_le_bytes());
    out[4..].copy_from_slice(&r.to_le_bytes());
    out
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

impl Slot {
    /// `key`: temporal key, then the codes for sending and for receiving
    pub(crate) fn new(key: &[u8], rsc: u64) -> Option<Self> {
        Some(Self {
            key: key.get(..16)?.try_into().ok()?,
            mic: key.get(24..32)?.try_into().ok()?,
            rx: [rsc; 17],
        })
    }

    /// `body` starts behind the 802.11 header, with the packet number. The
    /// payload replaces it in place, from offset eight on.
    pub(crate) fn open(
        &mut self,
        sender: &[u8; 6],
        [destination, source]: [&[u8]; 2],
        tid: u8,
        queue: usize,
        body: &mut [u8],
    ) -> Verdict {
        // Packet number, payload, Michael code, checksum
        if body.len() < 8 + 8 + 12 || body[3] & 0x20 == 0 || body[1] != (body[0] | 0x20) & 0x7f {
            return Verdict::Ignored;
        }
        let tsc =
            u64::from_le_bytes([body[2], body[0], body[4], body[5], body[6], body[7], 0, 0]);
        if tsc <= self.rx[queue] {
            return Verdict::Ignored;
        }
        let data = &mut body[8..];
        rc4(packet_key(&self.key, sender, tsc), data);
        let (text, sum) = data.split_at(data.len() - 4);
        if crc32(text).to_le_bytes() != sum {
            data.zeroize();
            return Verdict::Ignored;
        }
        let (payload, code) = text.split_at(text.len() - 8);
        let good = same(&michael(&self.mic, [destination, source, &[tid, 0, 0, 0], payload]), code);
        let n = payload.len();
        if !good {
            data.zeroize();
            return Verdict::Forged;
        }
        self.rx[queue] = tsc;
        Verdict::Good(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{vec, vec::Vec};

    fn hex<const N: usize>(text: &str) -> [u8; N] {
        core::array::from_fn(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap())
    }

    /// IEEE 802.11-2020, J.1 (Michael) and J.5 (key mixing)
    #[test]
    fn examples_of_the_standard() {
        assert_eq!((SBOX[0], SBOX[1], SBOX[255]), (0xc6a5, 0xf884, 0x2c3a));
        for (key, text, code) in [
            ("0000000000000000", "", "82925c1ca1d130b8"),
            ("82925c1ca1d130b8", "M", "434721ca40639b3f"),
            ("434721ca40639b3f", "Mi", "e8f9becae97e5d29"),
            ("e8f9becae97e5d29", "Mic", "90038fc6cf13c1db"),
            ("90038fc6cf13c1db", "Mich", "d55e100510128986"),
            ("d55e100510128986", "Michael", "0a942b124ecaa546"),
        ] {
            assert_eq!(michael(&hex(key), [text.as_bytes(), &[], &[], &[]]), hex(code), "{text}");
        }
        let key = hex("000102030405060708090a0b0c0d0e0f");
        let sender = hex("102233445566");
        assert_eq!(packet_key(&key, &sender, 0), hex("00200033ea8d2f60ca6d1374234a660b"));
        assert_eq!(packet_key(&key, &sender, 1), hex("00200190ffdc314389a9d9d074fd20aa"));
    }

    fn sealed(slot: &Slot, tsc: u64, tamper: bool) -> Vec<u8> {
        let t = tsc.to_le_bytes();
        let mut data = b"\xaa\xaa\x03\0\0\0\x08\0payload".to_vec();
        let mut code = michael(&slot.mic, [&[255; 6], &[4; 6], &[0; 4], &data]);
        code[0] ^= u8::from(tamper);
        data.extend(code);
        data.extend(crc32(&data).to_le_bytes());
        rc4(packet_key(&slot.key, &[2; 6], tsc), &mut data);
        let mut body = vec![t[1], (t[1] | 0x20) & 0x7f, t[0], 0x60, t[2], t[3], t[4], t[5]];
        body.extend(data);
        body
    }

    #[test]
    fn repeated_damaged_and_forged_frames() {
        let mut slot = Slot::new(&core::array::from_fn::<u8, 32, _>(|i| i as u8), 0x1_0000).unwrap();
        let mut open = |body: &mut [u8]| match slot.open(&[2; 6], [&[255; 6], &[4; 6]], 0, 16, body) {
            Verdict::Good(n) => Some(body[8..8 + n].to_vec()),
            Verdict::Ignored => None,
            Verdict::Forged => Some(vec![]),
        };
        let key = Slot::new(&core::array::from_fn::<u8, 32, _>(|i| i as u8), 0).unwrap();
        assert_eq!(open(&mut sealed(&key, 0x1_0000, false)), None);
        assert_eq!(open(&mut sealed(&key, 0x1_0001, true)), Some(vec![]));
        let good = Some(b"\xaa\xaa\x03\0\0\0\x08\0payload".to_vec());
        assert_eq!(open(&mut sealed(&key, 0x1_0001, false)), good);
        assert_eq!(open(&mut sealed(&key, 0x1_0001, false)), None);
        let mut damaged = sealed(&key, 0x1_0002, false);
        damaged[12] ^= 1;
        assert_eq!(open(&mut damaged), None);
        assert_eq!(open(&mut sealed(&key, 0x2_0003, false)), good);
        assert_eq!(open(&mut [0; 27]), None);
    }
}
