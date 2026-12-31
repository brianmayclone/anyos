// SPDX-License-Identifier: MIT
//! recvmmsg(2): several datagrams with one call.
use super::*;

const MSG_WAITFORONE: u64 = 0x1_0000;
const MOST: u64 = 1024;

/// As on Linux the limit in `time` counts only after a datagram has come. It
/// does not end the wait for one.
pub(in super::super) fn receive(fd: u32, list: u64, count: u64, mut flags: u64, time: u64, time32: bool) -> u64 {
    let limit = if time == 0 {
        None
    } else {
        match read_timespec(time, time32) {
            Ok([s, ns]) => Some(s as u128 * 1_000_000_000 + ns as u128),
            Err(errno) => return linux_err(errno),
        }
    };
    if let Err(errno) = fd_socket_id(fd) {
        return linux_err(errno);
    }
    let start = linux_monotonic_ns();
    let compat = compat32();
    // A header of seven machine words, the length and its padding
    let word = if compat { 4 } else { 8 };
    let mut received = 0;
    let mut left = limit;
    let mut error = 0;
    while received < count.min(MOST) {
        let entry = list.saturating_add(received * word * 8);
        let length = entry.saturating_add(7 * word);
        if (compat && length > (1u64 << 32) - 4) || !handlers::helpers::is_user_range_writable(length, 4) {
            error = linux_err(EFAULT);
            break;
        }
        let bytes = linux_recvmsg(fd, entry, flags & !MSG_WAITFORONE);
        if linux_is_err(bytes) {
            error = bytes;
            break;
        }
        if !handlers::helpers::copy_to_user_bytes(length, &(bytes as u32).to_le_bytes(), 4) {
            error = linux_err(EFAULT);
            break;
        }
        received += 1;
        if flags & MSG_WAITFORONE != 0 {
            flags |= MSG_DONTWAIT;
        }
        if let Some(limit) = limit {
            let rest = limit.saturating_sub(linux_monotonic_ns() - start);
            left = Some(rest);
            if rest == 0 {
                break;
            }
        }
    }
    if received == 0 {
        return error;
    }
    match left {
        Some(rest) if !write_timespec(time, rest, time32) => linux_err(EFAULT),
        _ => received,
    }
}

fn write_timespec(ptr: u64, ns: u128, time32: bool) -> bool {
    let (sec, ns) = ((ns / 1_000_000_000) as u64, (ns % 1_000_000_000) as u64);
    let mut bytes = [0; 16];
    let part = if time32 { 4 } else { 8 };
    bytes[..part].copy_from_slice(&sec.to_le_bytes()[..part]);
    bytes[part..2 * part].copy_from_slice(&ns.to_le_bytes()[..part]);
    handlers::helpers::copy_to_user_bytes(ptr, &bytes[..2 * part], 16)
}
