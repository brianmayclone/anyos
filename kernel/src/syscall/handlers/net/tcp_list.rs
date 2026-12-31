use super::copy_to_user_bytes;

/// sys_tcp_list - List all TCP connections.
/// arg1=buf_ptr, arg2=max_entries. Each entry is 16 bytes:
///   [local_ip:4, local_port:u16, remote_ip:4, remote_port:u16, state:u8, owner_tid_lo:u8, recv_buf_len:u16]
/// The extended format adds the full owner TID at offset 16 (20 bytes per entry).
/// Returns number of entries written.
pub fn sys_tcp_list(buf_ptr: u64, max_entries: u32, extended: bool) -> u32 {
    if buf_ptr == 0 || max_entries == 0 {
        return 0;
    }
    let conns = crate::net::tcp::list_connections();
    let count = conns.len().min(max_entries as usize);
    if count == 0 {
        return 0;
    }
    // Keep the original record intact for existing callers. The extended
    // record appends a little-endian owner from the same locked snapshot.
    let stride = if extended { 20 } else { 16 };
    let mut buf = alloc::vec![0u8; count * stride];

    for (i, info) in conns.iter().take(count).enumerate() {
        let off = i * stride;
        buf[off..off + 4].copy_from_slice(info.local_ip.as_bytes());
        let lp = info.local_port.to_be_bytes();
        buf[off + 4] = lp[0];
        buf[off + 5] = lp[1];
        buf[off + 6..off + 10].copy_from_slice(info.remote_ip.as_bytes());
        let rp = info.remote_port.to_be_bytes();
        buf[off + 10] = rp[0];
        buf[off + 11] = rp[1];
        buf[off + 12] = info.state as u8;
        buf[off + 13] = (info.owner_tid & 0xFF) as u8;
        let recv_len = (info.recv_buf_len.min(u16::MAX as usize) as u16).to_le_bytes();
        buf[off + 14] = recv_len[0];
        buf[off + 15] = recv_len[1];
        if extended {
            buf[off + 16..off + 20].copy_from_slice(&info.owner_tid.to_le_bytes());
        }
    }

    if !copy_to_user_bytes(buf_ptr, &buf, buf.len()) {
        return 0;
    }
    count as u32
}
