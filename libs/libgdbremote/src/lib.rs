//! The side of the GDB remote protocol that a debug server implements.
//! What is debugged is up to the `Target`: a process, or a whole machine.
#![no_std]

pub mod link;
pub mod registers;
pub mod session;

use anyos_std::{String, Vec};

/// Lower-case hex digits of the bytes, in order.
pub fn hex(data: &[u8], out: &mut String) {
    for b in data {
        for n in [b >> 4, b & 15] {
            out.push(char::from_digit(n as u32, 16).unwrap());
        }
    }
}

pub fn unhex(text: &[u8]) -> Option<Vec<u8>> {
    let digit = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    text.chunks(2).map(|c| Some(digit(c[0])? << 4 | digit(*c.get(1)?)?)).collect()
}

/// One of the hexadecimal numbers in packets.
pub fn number(text: &str) -> Option<u64> {
    u64::from_str_radix(text, 16).ok()
}

/// Two numbers with a comma between, such as an address and a length.
pub fn pair(text: &str) -> Option<(u64, u64)> {
    let (a, b) = text.split_once(',')?;
    Some((number(a)?, number(b)?))
}

/// Zero stands for any thread, `None` for all of them.
pub fn thread_id(text: &str) -> Option<u32> {
    number(text).and_then(|n| u32::try_from(n).ok())
}
