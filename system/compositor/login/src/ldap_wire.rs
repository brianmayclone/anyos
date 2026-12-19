//! Shared subset of LDAP BER for login and machine enrollment.
use alloc::{vec, vec::Vec};
pub trait Transport {
    fn send(&mut self, bytes: &[u8]) -> Option<()>;
    fn read(&mut self, bytes: &mut [u8]) -> Option<()>;
}

pub fn header(v: &mut Vec<u8>, tag: u8, n: usize) {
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
pub fn tlv(tag: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![];
    header(&mut v, tag, data.len());
    v.extend(data);
    v
}
pub fn packet(id: u8, op: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![2, 1, id];
    v.extend(tlv(op, data));
    tlv(48, &v)
}
pub fn take<'a>(p: &mut &'a [u8], tag: u8) -> Option<&'a [u8]> {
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
