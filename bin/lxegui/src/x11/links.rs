//! `ANYOS-LINKS`: a Linux program asks for a web page in the browser of the
//! user. See bin/lxe/linux/links.

use super::protocol::{error, id, reply};
use alloc::vec::Vec;

pub(super) const OPCODE: u8 = 163;
pub(super) const NAME: &[u8] = b"ANYOS-LINKS";

/// `open` checks the address again and starts nothing but the browser.
pub(super) fn answer(seq: u16, b: &[u8], open: impl FnOnce(&str) -> bool) -> Vec<u8> {
    if b.len() < 8 || b.len() - 8 != (id(b, 4) as usize).next_multiple_of(4) {
        return error(seq, 16, OPCODE, 0).to_vec();
    }
    let mut out = reply(seq, 0);
    let address = core::str::from_utf8(&b[8..8 + id(b, 4) as usize]).ok();
    if let Some(address) = address.filter(|address| is_web(address)) {
        out[1] = open(address) as u8;
    }
    out
}

fn is_web(address: &str) -> bool {
    let scheme = address.split_once("://").map_or("", |(scheme, _)| scheme);
    address.len() <= 3000
        && (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !address.contains(|c: char| c.is_control() || c.is_whitespace())
}
