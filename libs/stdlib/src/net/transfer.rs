//! Whole transfers over a TCP connection.
//!
//! [`tcp_send`] may accept fewer bytes than given, and [`tcp_recv`] gives up
//! after a few seconds. The functions here go on until everything is through,
//! and tell a slow other side from a lost connection.

use super::{tcp_recv, tcp_send, tcp_status};

/// Send all of `data`. Returns false if the connection was lost or the other
/// side took nothing for minutes. Waits as long as a slow receiver needs.
pub fn tcp_send_all(socket_id: u32, data: &[u8]) -> bool {
    tcp_send_all_with(socket_id, data, |_| true)
}

/// Like [`tcp_send_all`], but reports after every piece how many bytes have
/// been accepted so far. Sending ends if `progress` returns false.
pub fn tcp_send_all_with(socket_id: u32, data: &[u8], mut progress: impl FnMut(usize) -> bool) -> bool {
    const PIECE: usize = 256 * 1024;
    let mut done = 0;
    while done < data.len() {
        let end = data.len().min(done + PIECE);
        match tcp_send(socket_id, &data[done..end]) {
            0 | u32::MAX => return false,
            n => done = end.min(done + n as usize),
        }
        if !progress(done) {
            return false;
        }
    }
    true
}

/// How long the other side of a transfer may do nothing at all.
pub const TRANSFER_PATIENCE_MS: u32 = 120_000;

/// Receive data, and wait up to `patience_ms` for it. A single [`tcp_recv`]
/// gives up after a few seconds, which says nothing about the connection.
/// `Some(0)` is the end of the data. `None` if the connection was lost or
/// nothing came: what was received until then is not complete.
pub fn tcp_recv_wait(socket_id: u32, buf: &mut [u8], patience_ms: u32) -> Option<usize> {
    // Established, or only our own half is closed.
    const OPEN: core::ops::RangeInclusive<u32> = 2..=4;
    let begun = crate::sys::uptime_ms();
    loop {
        let n = tcp_recv(socket_id, buf);
        if n != u32::MAX {
            return Some(n as usize);
        }
        if !OPEN.contains(&tcp_status(socket_id)) || crate::sys::uptime_ms().wrapping_sub(begun) >= patience_ms {
            return None;
        }
        crate::process::sleep(1);
    }
}
