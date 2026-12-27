//! Environment variable access.

use crate::raw::*;

/// Set an environment variable. Pass value="" to set an empty value.
/// Returns 0 on success.
pub fn set(key: &str, value: &str) -> u32 {
    let mut key_buf = [0u8; 65];
    let klen = key.len().min(64);
    key_buf[..klen].copy_from_slice(&key.as_bytes()[..klen]);
    key_buf[klen] = 0;

    // The kernel reads up to 4095 bytes.
    let vlen = value.len().min(4095);
    let mut short = [0u8; 257];
    let mut long = crate::Vec::new();
    let val_buf = if vlen < short.len() {
        &mut short[..]
    } else {
        long.resize(vlen + 1, 0);
        &mut long[..]
    };
    val_buf[..vlen].copy_from_slice(&value.as_bytes()[..vlen]);

    syscall2(SYS_SETENV, key_buf.as_ptr() as u64, val_buf.as_ptr() as u64)
}

/// Remove an environment variable. Returns 0 on success.
pub fn unset(key: &str) -> u32 {
    let mut key_buf = [0u8; 65];
    let klen = key.len().min(64);
    key_buf[..klen].copy_from_slice(&key.as_bytes()[..klen]);
    key_buf[klen] = 0;

    syscall2(SYS_SETENV, key_buf.as_ptr() as u64, 0)
}

/// Get an environment variable of any length.
pub fn value(key: &str) -> Option<crate::String> {
    let mut buf = crate::vec![0u8; 512];
    loop {
        let len = get(key, &mut buf);
        if len == u32::MAX {
            return None;
        }
        let len = len as usize;
        if len <= buf.len() {
            buf.truncate(len);
            return Some(crate::String::from_utf8_lossy(&buf).into_owned());
        }
        buf.resize(len, 0);
    }
}

/// Get an environment variable. Returns the value length, or u32::MAX if not found.
/// The value is written to `buf` (null-terminated if space permits). The length
/// can be larger than `buf`, see [`value`].
pub fn get(key: &str, buf: &mut [u8]) -> u32 {
    let mut key_buf = [0u8; 65];
    let klen = key.len().min(64);
    key_buf[..klen].copy_from_slice(&key.as_bytes()[..klen]);
    key_buf[klen] = 0;

    syscall3(
        SYS_GETENV,
        key_buf.as_ptr() as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    )
}

/// List all environment variables into buf as "KEY=VALUE\0KEY2=VALUE2\0..." entries.
/// Returns total bytes needed.
pub fn list(buf: &mut [u8]) -> u32 {
    syscall2(SYS_LISTENV, buf.as_mut_ptr() as u64, buf.len() as u64)
}
