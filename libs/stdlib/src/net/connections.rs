//! The connections of this computer, and which programs wait for some.
use crate::raw::*;

/// TCP connection info returned by `tcp_list()`.
pub struct TcpConnInfo {
    pub local_ip: [u8; 4],
    pub local_port: u16,
    pub remote_ip: [u8; 4],
    pub remote_port: u16,
    pub state: u8,
    pub owner_tid: u8,
    pub recv_buf_len: u16,
}

/// Whether a program with this name waits for connections at a port.
pub fn program_listens(name: &str, port: u16) -> bool {
    const LISTEN: u8 = 8;
    let owners: alloc::vec::Vec<u8> =
        tcp_list().iter().filter(|c| c.state == LISTEN && c.local_port == port).map(|c| c.owner_tid).collect();
    if owners.is_empty() {
        return false;
    }
    let threads = crate::sys::threads().unwrap_or_default();
    threads.chunks_exact(crate::sys::THREAD_RECORD).any(|t| {
        let end = t[8..31].iter().position(|&b| b == 0).unwrap_or(23);
        // The list of connections only has the low byte of the thread.
        t[5] <= 2 && &t[8..8 + end] == name.as_bytes() && owners.contains(&t[0])
    })
}

/// List all active TCP connections/listeners. Returns a Vec of connection info.
pub fn tcp_list() -> alloc::vec::Vec<TcpConnInfo> {
    const MOST: usize = 256; // as many as the kernel has
    let mut buf = alloc::vec![0u8; MOST * 16];
    let count = syscall2(SYS_TCP_LIST, buf.as_mut_ptr() as u64, MOST as u64);
    let mut result = alloc::vec::Vec::new();
    for i in 0..count as usize {
        let off = i * 16;
        result.push(TcpConnInfo {
            local_ip: [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]],
            local_port: u16::from_be_bytes([buf[off + 4], buf[off + 5]]),
            remote_ip: [buf[off + 6], buf[off + 7], buf[off + 8], buf[off + 9]],
            remote_port: u16::from_be_bytes([buf[off + 10], buf[off + 11]]),
            state: buf[off + 12],
            owner_tid: buf[off + 13],
            recv_buf_len: u16::from_le_bytes([buf[off + 14], buf[off + 15]]),
        });
    }
    result
}
