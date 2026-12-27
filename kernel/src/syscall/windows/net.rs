//! Private WXE address lookup. Keep policy, hosts files and DNS in anyOS.
use crate::syscall::{self, handlers::helpers::copy_to_user_bytes};

const WSAEACCES: u64 = 10013;
const WSAEFAULT: u64 = 10014;
const WSAEAFNOSUPPORT: u64 = 10047;
const WSAHOST_NOT_FOUND: u64 = 11001;

/// HTTP and TLS are implemented in WXE user space. No URL, request
/// headers or body data are passed via command-line arguments.
pub(super) fn start_http(input: u32, output: u32) -> u64 {
    if ![syscall::SYS_TCP_CONNECT, syscall::SYS_NET_DNS, syscall::SYS_PIPE2, syscall::SYS_SPAWN]
        .iter()
        .all(|&service| syscall::syscall_capability_allowed(service))
    {
        return 0;
    }
    let Some(files) = crate::task::scheduler::InheritedFiles::pipe_pair(input, output) else {
        return 0;
    };
    start_helper("wxe --http-pipe", files)
}

/// Start a native helper that answers through its pipes. A program may ask
/// hundreds of times a second, so ended helpers must not pile up.
pub(super) fn start_helper(args: &str, files: crate::task::scheduler::InheritedFiles) -> u64 {
    let Ok(helper) = crate::task::loader::load_with_files("/System/bin/wxe", "wxe", args, files) else {
        return 0;
    };
    crate::task::scheduler::mark_unwatched_helper(helper);
    helper as u64
}

/// Show a web page in the browser of the desktop. The native helper asks the
/// session host for it, so the program gains no right of its own. A command
/// line holds 255 bytes; a longer address is refused instead of cut.
pub(super) fn open_page(url: u64) -> u64 {
    if !syscall::syscall_capability_allowed(syscall::SYS_SPAWN) {
        return 0;
    }
    let Some(url) = super::read_user_cstr_owned(url, 236) else { return 0 };
    if !["https://", "http://"].iter().any(|s| url.len() > s.len() && url.starts_with(s))
        || !url.bytes().all(|b| b.is_ascii_graphic() && b != b'"')
    {
        return 0;
    }
    let args = alloc::format!("wxe --open-page {url}");
    let Ok(helper) = crate::task::loader::load_and_run_with_args("/System/bin/wxe", "wxe", &args) else {
        return 0;
    };
    // Programs often end right after this call. The helper has to survive them.
    crate::task::scheduler::detach_child(crate::task::scheduler::current_tid(), helper);
    helper as u64
}

/// Open a document or a folder like the Finder does, with the program that the
/// user chose for its kind. As with a page, the program itself gains no right.
pub(super) fn open_file(path: u64) -> u64 {
    if !syscall::syscall_capability_allowed(syscall::SYS_SPAWN) {
        return 0;
    }
    let Some(native) = super::read_wxe_string(path, true).and_then(|name| super::dos_path_to_native(&name)) else {
        return 0;
    };
    // The caller may only show what it can see. Control characters and quotes
    // would end the name on the command line.
    if native.chars().any(|c| c < ' ' || c == '"') || super::files::query_stat(&native).is_err() {
        return 0;
    }
    let args = alloc::format!("open --choose \"{native}\"");
    let Ok(helper) = crate::task::loader::load_and_run_with_args("/System/bin/open", "open", &args) else {
        return 0;
    };
    crate::task::scheduler::detach_child(crate::task::scheduler::current_tid(), helper);
    helper as u64
}

/// Subcommand of the network queries: all TCP connections with their process.
pub(super) const TCP_TABLE: u64 = 0x100;
/// Rows of 48 bytes: state (MIB_TCP_STATE), process, 6 for IPv6, both ports in
/// network order, both addresses. Returns the number of rows there are and
/// writes as many as fit.
pub(super) fn tcp_table(out: u64, capacity: u64) -> u64 {
    use crate::net::tcp::TcpState::*;
    const FAILED: u64 = u32::MAX as u64;
    if !syscall::syscall_capability_allowed(syscall::SYS_TCP_LIST) {
        return FAILED;
    }
    let connections = crate::net::tcp::list_connections();
    let mut rows = alloc::vec::Vec::with_capacity(connections.len() * 48);
    for c in &connections {
        let state = match c.state {
            Closed => 1u32, Listen => 2, SynSent => 3, SynReceived => 4, Established => 5, FinWait1 => 6,
            FinWait2 => 7, CloseWait => 8, LastAck => 10, TimeWait => 11,
        };
        let process = if c.process != 0 { c.process } else { c.owner_tid };
        for value in [state, process, if c.ipv6.is_some() { 6 } else { 4 }] {
            rows.extend_from_slice(&value.to_le_bytes());
        }
        rows.extend_from_slice(&c.local_port.to_be_bytes());
        rows.extend_from_slice(&c.remote_port.to_be_bytes());
        let mut addresses = [0u8; 32];
        if let Some((local, remote)) = &c.ipv6 {
            addresses[..16].copy_from_slice(local.as_bytes());
            addresses[16..].copy_from_slice(remote.as_bytes());
        } else {
            addresses[..4].copy_from_slice(c.local_ip.as_bytes());
            addresses[16..20].copy_from_slice(c.remote_ip.as_bytes());
        }
        rows.extend_from_slice(&addresses);
    }
    let bytes = rows.len().min(capacity as usize / 48 * 48);
    if bytes != 0 && !copy_to_user_bytes(out, &rows, bytes) {
        return FAILED;
    }
    connections.len() as u64
}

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
    let copy = |bytes: &[u8]| {
        if copy_to_user_bytes(result, bytes, bytes.len()) {
            0
        } else {
            WSAEFAULT
        }
    };
    // A non-null empty Winsock node requests the local host. Query
    // only the caller's stack and never send the empty name to DNS.
    if name.is_empty() {
        if !syscall::syscall_capability_allowed(syscall::SYS_NET_CONFIG) {
            return WSAEACCES;
        }
        let cfg = crate::net::namespace::current().config();
        if family == 2 {
            return if cfg.ip.0 == [0; 4] {
                copy(&[127, 0, 0, 1])
            } else {
                copy(&cfg.ip.0)
            };
        }
        return if cfg.ipv6_addr.is_unspecified() {
            copy(&crate::net::types::Ipv6Addr::LOOPBACK.0)
        } else {
            copy(&cfg.ipv6_addr.0)
        };
    }
    if !name.is_ascii()
        || name
            .split('.')
            .any(|label| label.is_empty() || label.len() > 63)
    {
        return WSAHOST_NOT_FOUND;
    }
    if family == 2 {
        crate::net::dns::resolve(&name).map(|ip| copy(&ip.0))
    } else {
        crate::net::dns::resolve_v6(&name).map(|ip| copy(&ip.0))
    }
    .unwrap_or(WSAHOST_NOT_FOUND)
}

/// Only IPv4 TCP/UDP endpoints are exposed. The shared socket implementation
/// owns descriptors and releases them on process exit. Copy the four request
/// fields once, before a transport call can sleep.
pub(super) fn inet(op: u64, fd: u64, request: u64) -> u64 {
    if !syscall::syscall_capability_allowed(syscall::SYS_TCP_CONNECT)
        || !syscall::syscall_capability_allowed(syscall::SYS_UDP_BIND)
    {
        return (-13i64) as u64;
    }
    let compat = crate::task::scheduler::current_thread_abi()
        == crate::task::abi::AbiPersonality::WindowsI386;
    let width = if compat { 4 } else { 8 };
    let Some(bytes) = syscall::handlers::helpers::copy_user_bytes(request, 4 * width, 32) else {
        return (-14i64) as u64;
    };
    let mut args = [0; 4];
    for (out, field) in args.iter_mut().zip(bytes.chunks_exact(width as usize)) {
        let mut word = [0; 8];
        word[..field.len()].copy_from_slice(field);
        *out = u64::from_le_bytes(word);
    }
    syscall::linux::native_inet(op, fd as u32, args)
}
