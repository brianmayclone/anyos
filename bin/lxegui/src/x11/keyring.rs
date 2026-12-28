//! `ANYOS-KEYRING`: lets the Secret Service of a Linux program keep its
//! records in the anyOS keyring. See bin/lxe/linux/secrets.

use super::protocol::{error, id, put32, reply};
use alloc::vec::Vec;
use libkeyring::records::{folder, run, Records};

pub(super) const OPCODE: u8 = 162;
pub(super) const NAME: &[u8] = b"ANYOS-KEYRING";

pub(super) fn answer(seq: u16, b: &[u8], program: &str, records: &mut impl Records) -> Vec<u8> {
    if b.len() < 12 || b.len() - 12 != (id(b, 8) as usize).next_multiple_of(4) {
        return error(seq, 16, OPCODE, 0).to_vec();
    }
    let data = &b[12..12 + id(b, 8) as usize];
    let Ok((value, data)) = run(b[1], id(b, 4), data, &folder("lxe", program), records) else {
        return reply(seq, 0);
    };
    let mut out = reply(seq, data.len());
    out[1] = 1;
    put32(&mut out, 8, value);
    put32(&mut out, 12, data.len() as u32);
    out[32..32 + data.len()].copy_from_slice(&data);
    out
}
