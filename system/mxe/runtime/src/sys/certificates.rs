//! Certificates of servers. All programs of anyOS share one check, see
//! `docs/certificates.md`. Exceptions of the user do not count here yet, so a
//! server that needs one is refused.
use std::ffi::{c_char, c_int, CStr};

/// `chain` holds certificates as DER one after another, each after its length
/// in four bytes, the one of the server first. 0 or an error of `libtls`.
#[no_mangle]
pub unsafe extern "C" fn mxe_check_server(chain: *const u8, len: usize, host: *const c_char) -> c_int {
    const DAMAGED: c_int = -9;
    let Ok(host) = CStr::from_ptr(host).to_str() else { return DAMAGED };
    let mut rest = std::slice::from_raw_parts(chain, len);
    let mut certificates = Vec::new();
    while let Some((size, after)) = rest.split_first_chunk::<4>() {
        let size = u32::from_le_bytes(*size) as usize;
        if size > after.len() {
            return DAMAGED;
        }
        certificates.push(&after[..size]);
        rest = &after[size..];
    }
    if !rest.is_empty() || certificates.is_empty() {
        return DAMAGED;
    }
    libtls::check_server(&certificates, host)
}
