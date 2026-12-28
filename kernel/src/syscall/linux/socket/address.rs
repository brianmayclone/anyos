//! Internet addresses as Linux programs pass them: `sockaddr_in` and
//! `sockaddr_in6`, read from the program and written back.
use super::*;

pub(super) fn read_sockaddr_in(addr_ptr: u64, addr_len: u64) -> Result<(Ipv4Addr, u16), i32> {
    let family = datagram::address_family(addr_ptr, addr_len)?;
    if addr_len < 16 {
        return Err(EINVAL);
    }
    if !handlers::helpers::is_user_range_accessible(addr_ptr, 16) {
        return Err(EFAULT);
    }
    if family != AF_INET {
        return Err(EAFNOSUPPORT);
    }
    let port = unsafe {
        u16::from_be_bytes([
            *((addr_ptr + 2) as *const u8),
            *((addr_ptr + 3) as *const u8),
        ])
    };
    let ip = unsafe {
        Ipv4Addr([
            *((addr_ptr + 4) as *const u8),
            *((addr_ptr + 5) as *const u8),
            *((addr_ptr + 6) as *const u8),
            *((addr_ptr + 7) as *const u8),
        ])
    };
    Ok((ip, port))
}

pub(super) fn sockaddr_in(ip: Ipv4Addr, port: u16) -> [u8; 16] {
    let mut addr = [0; 16];
    addr[..2].copy_from_slice(&(AF_INET as u16).to_ne_bytes());
    addr[2..4].copy_from_slice(&port.to_be_bytes());
    addr[4..8].copy_from_slice(&ip.0);
    addr
}

pub(super) fn write_sockaddr_in(addr_ptr: u64, addrlen_ptr: u64, ip: Ipv4Addr, port: u16) -> u64 {
    copy_sockaddr(addr_ptr, addrlen_ptr, &sockaddr_in(ip, port)).map_or_else(linux_err, |_| 0)
}

pub(super) fn read_sockaddr_in6(addr_ptr: u64, addr_len: u64) -> Result<(Ipv6Addr, u16), i32> {
    let family = datagram::address_family(addr_ptr, addr_len)?;
    if addr_len < 28 {
        return Err(EINVAL);
    }
    if !handlers::helpers::is_user_range_accessible(addr_ptr, 28) {
        return Err(EFAULT);
    }
    if family != AF_INET6 {
        return Err(EAFNOSUPPORT);
    }
    let port = unsafe {
        u16::from_be_bytes([
            *((addr_ptr + 2) as *const u8),
            *((addr_ptr + 3) as *const u8),
        ])
    };
    let mut ip = [0u8; 16];
    unsafe {
        core::ptr::copy_nonoverlapping((addr_ptr + 8) as *const u8, ip.as_mut_ptr(), 16);
    }
    Ok((Ipv6Addr(ip), port))
}

pub(super) fn sockaddr_in6(ip: Ipv6Addr, port: u16) -> [u8; 28] {
    let mut addr = [0; 28];
    addr[..2].copy_from_slice(&(AF_INET6 as u16).to_ne_bytes());
    addr[2..4].copy_from_slice(&port.to_be_bytes());
    addr[8..24].copy_from_slice(&ip.0);
    addr
}

pub(super) fn write_sockaddr_in6(addr_ptr: u64, addrlen_ptr: u64, ip: Ipv6Addr, port: u16) -> u64 {
    copy_sockaddr(addr_ptr, addrlen_ptr, &sockaddr_in6(ip, port)).map_or_else(linux_err, |_| 0)
}

pub(super) fn ipv4_mapped_v6(ip: Ipv4Addr) -> Ipv6Addr {
    let mut out = [0u8; 16];
    out[10] = 0xff;
    out[11] = 0xff;
    out[12..16].copy_from_slice(&ip.0);
    Ipv6Addr(out)
}
