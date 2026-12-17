//! Private WXE address lookup. Keep policy, hosts files and DNS in anyOS.
use crate::syscall::{self, handlers::helpers::copy_to_user_bytes};

const WSAEACCES: u64 = 10013;
const WSAEFAULT: u64 = 10014;
const WSAEAFNOSUPPORT: u64 = 10047;
const WSAHOST_NOT_FOUND: u64 = 11001;

pub(super) fn lookup(name: u64, family: u64, result: u64) -> u64 {
    let service = match family {
        2 => syscall::SYS_NET_DNS,
        23 => syscall::SYS_NET_DNS6,
        _ => return WSAEAFNOSUPPORT,
    };
    if !syscall::syscall_capability_allowed(service) {
        return WSAEACCES;
    }
    // Take an owned copy before the resolver can block.
    let Some(name) = super::read_user_cstr_owned(name, 254) else {
        return WSAEFAULT;
    };
    if !name.is_ascii()
        || name
            .split('.')
            .any(|label| label.is_empty() || label.len() > 63)
    {
        return WSAHOST_NOT_FOUND;
    }
    let copy = |bytes: &[u8]| {
        if copy_to_user_bytes(result, bytes, bytes.len()) {
            0
        } else {
            WSAEFAULT
        }
    };
    if family == 2 {
        crate::net::dns::resolve(&name).map(|ip| copy(&ip.0))
    } else {
        crate::net::dns::resolve_v6(&name).map(|ip| copy(&ip.0))
    }
    .unwrap_or(WSAHOST_NOT_FOUND)
}
