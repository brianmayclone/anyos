//! The connections of this computer, and which programs wait for some.
use crate::raw::*;

/// TCP connection info returned by `tcp_list()`.
pub struct TcpConnInfo {
    pub local_ip: [u8; 4],
    pub local_port: u16,
    pub remote_ip: [u8; 4],
    pub remote_port: u16,
    pub state: u8,
    /// Zero if detached or if an older kernel only supplies the low byte.
    pub owner_tid: u32,
    pub recv_buf_len: u16,
}

/// Whether a program with this name waits for connections at a port.
pub fn program_listens(name: &str, port: u16) -> bool {
    const LISTEN: u8 = 8;
    let owners: alloc::vec::Vec<u32> = tcp_list().iter()
        .filter(|c| c.state == LISTEN && c.local_port == port && c.owner_tid != 0)
        .map(|c| c.owner_tid)
        .collect();
    if owners.is_empty() {
        return false;
    }
    let threads = crate::sys::threads().unwrap_or_default();
    threads.chunks_exact(crate::sys::THREAD_RECORD).any(|t| {
        let end = t[8..31].iter().position(|&b| b == 0).unwrap_or(23);
        let tid = u32::from_le_bytes([t[0], t[1], t[2], t[3]]);
        t[5] <= 2 && &t[8..8 + end] == name.as_bytes() && owners.contains(&tid)
    })
}

/// List all active TCP connections/listeners. Returns a Vec of connection info.
pub fn tcp_list() -> alloc::vec::Vec<TcpConnInfo> {
    const MOST: usize = 256; // as many as the kernel has
    let mut buf = alloc::vec![0u8; MOST * 20];
    let ptr = buf.as_mut_ptr() as u64;
    let (count, stride) = match syscall3(SYS_TCP_LIST_EXT, ptr, MOST as u64, 20) {
        u32::MAX => (syscall2(SYS_TCP_LIST, ptr, MOST as u64), 16),
        count => (count, 20),
    };
    if count as usize > MOST { return alloc::vec::Vec::new(); }
    buf.chunks_exact(stride).take(count as usize).map(|row| TcpConnInfo {
        local_ip: [row[0], row[1], row[2], row[3]],
        local_port: u16::from_be_bytes([row[4], row[5]]),
        remote_ip: [row[6], row[7], row[8], row[9]],
        remote_port: u16::from_be_bytes([row[10], row[11]]),
        state: row[12],
        owner_tid: if stride == 20 {
            u32::from_le_bytes([row[16], row[17], row[18], row[19]])
        } else {
            0
        },
        recv_buf_len: u16::from_le_bytes([row[14], row[15]]),
    }).collect()
}
