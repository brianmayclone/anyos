// SPDX-License-Identifier: MIT
//! Windows code asks here what anyOS thinks of the certificates of a server.
//! It is the check that all programs share, see docs/certificates.md.
use super::{read, send, string, Result};
use alloc::vec;

/// First word of the question. The second and third are the lengths of the
/// server name and of the certificates that follow.
pub(super) const MAGIC: u32 = 0x31435857;

pub(super) fn check(words: &[u32; 12]) -> Result<()> {
    let host = string(words[1], 253)?;
    if words[2] > 65536 {
        return Err("Invalid request");
    }
    let mut chain = vec![0; words[2] as usize];
    read(&mut chain)?;
    let certificates = libhttps::certificates(&chain).ok_or("Invalid request")?;
    send(&libtls::check_server(&certificates, &host).to_le_bytes())
}

/// The error of WinINet for a result of `libtls::check_server`.
pub(super) fn internet_error(code: i32) -> u32 {
    match code {
        -16 | -17 => 12037, // ERROR_INTERNET_SEC_CERT_DATE_INVALID
        -18 => 12038,       // _SEC_CERT_CN_INVALID
        -19 | -20 => 12045, // _INVALID_CA
        -21 => 12170,       // _SEC_CERT_REVOKED
        _ => 12169,         // _SEC_INVALID_CERT
    }
}
