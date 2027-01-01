//! Settings of the network adapters, as they are kept over a restart.
use crate::raw::*;

/// Get interface configurations from the kernel.
///
/// Each interface entry is 128 bytes:
///   - `[0]`:      method (0=dhcp, 1=static, 2=loopback)
///   - `[1]`:      name length
///   - `[2..18]`:  name (max 16 chars)
///   - `[18..22]`: IPv4 address
///   - `[22..26]`: IPv4 netmask
///   - `[26..30]`: IPv4 gateway
///   - `[30..34]`: IPv4 dns
///   - `[34]`:     IPv6 prefix length
///   - `[35..37]`: reserved
///   - `[37..53]`: IPv6 address (16 bytes)
///   - `[53..69]`: IPv6 gateway (16 bytes)
///   - `[69..85]`: IPv6 dns (16 bytes)
///   - `[85..128]`: reserved
///
/// Returns the number of interface entries written.
pub fn get_interfaces(buf: &mut [u8; 1024]) -> u32 {
    syscall2(SYS_NET_CONFIG, 7, buf.as_mut_ptr() as u64)
}

/// Bytes of one entry of `get_interfaces`
pub const INTERFACE_ENTRY: usize = 128;

/// Where the settings of an adapter are in the table of `get_interfaces`.
/// Older files call any adapter with a cable eth0.
pub fn interface_place(table: &[u8; 1024], count: usize, name: &str) -> Option<usize> {
    table.chunks_exact(INTERFACE_ENTRY).take(count).position(|r| {
        let own = &r[2..2 + r[1].min(16) as usize];
        r[0] != 2 && (own == name.as_bytes() || name == "eth0" && own != b"wlan0")
    })
}

/// Save and apply interface configurations.
///
/// `buf` layout: `[count:u32, entries: count*128 bytes]` (same 128-byte format
/// as returned by `get_interfaces`).
///
/// Returns 0 on success.
pub fn set_interfaces(buf: &[u8]) -> u32 {
    syscall2(SYS_NET_CONFIG, 8, buf.as_ptr() as u64)
}
