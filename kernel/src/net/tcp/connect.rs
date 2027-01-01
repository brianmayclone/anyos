//! TCP connection management — active open, passive open, and close.
//!
//! Implements `connect()`, `listen()`, `accept()`, `close()`,
//! `close_listener()`, `shutdown_write()`, and `status()`.

use crate::net::namespace;
use super::send::{send_segment, send_segment_v6, send_syn_segment, send_syn_segment_v6};
use super::tcb::*;
use super::util::{alloc_ephemeral_port, insert_slot_hash, remove_slot_hash};
use crate::net::types::{IpAddr, Ipv4Addr, Ipv6Addr};
use crate::task::launch::Launch;
use core::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectStatus {
    InProgress,
    Established,
    Failed,
}

/// Active open: connect to a remote host. Returns socket ID or u32::MAX on error.
pub fn connect_start(remote_ip: Ipv4Addr, remote_port: u16) -> u32 {
    connect_start_for_stream(remote_ip, remote_port, 0, None)
}

/// Reserve the descriptor key before sending SYN. A local RST can arrive
/// before connect returns, and the timer reclaims unowned closed sockets.
/// With `own`, only a listener of that program will do, see `own::NOT_OWN`.
pub(crate) fn connect_start_for_stream(
    remote_ip: Ipv4Addr,
    remote_port: u16,
    stream_key: u64,
    own: Option<Launch>,
) -> u32 {
    let stack = &*namespace::current();
    let local_ip = if remote_ip.0[0] == 127 {
        Ipv4Addr([127, 0, 0, 1])
    } else {
        crate::net::ipv4::source(stack, remote_ip)
    };
    // The answers would no longer fit once the adapter gets its address.
    if local_ip == Ipv4Addr::ZERO {
        return u32::MAX;
    }
    let local_port = alloc_ephemeral_port(stack);
    let tid = crate::task::scheduler::current_tid();
    let user = crate::task::scheduler::current_thread_uid();
    let process = (stream_key != 0).then(crate::task::scheduler::process_leader_tid);

    // Find a free slot and insert TCB
    let slot_id = {
        let mut conns = stack.tcp.lock();
        let table = match conns.as_mut() {
            Some(t) => t,
            None => return u32::MAX,
        };
        if !super::own::may_connect(table, own, IpAddr::V4(remote_ip), remote_port) {
            return super::own::NOT_OWN;
        }
        let mut found = None;
        for (i, slot) in table.iter_mut().enumerate() {
            if slot.is_none() {
                let mut tcb = Tcb::new(local_ip, local_port, remote_ip, remote_port);
                tcb.state = TcpState::SynSent;
                tcb.opener = Some(user);
                tcb.stream.key = stream_key;
                // Loopback can complete the handshake before the caller
                // configures its stream. Publish the Linux peer with the key.
                if let Some(process) = process {
                    tcb.stream.process = process;
                    tcb.stream.user = user;
                }
                tcb.allow_only(own);
                tcb.snd_nxt = tcb.snd_iss.wrapping_add(1);
                tcb.last_send_tick = crate::arch::hal::timer_current_ticks();
                tcb.owner_tid = tid;
                *slot = Some(tcb);
                insert_slot_hash(stack, table, i);
                found = Some(i);
                break;
            }
        }
        match found {
            Some(id) => id,
            None => return u32::MAX,
        }
    };

    // Send SYN (outside lock!)
    let iss = {
        let conns = stack.tcp.lock();
        let table = match conns.as_ref() {
            Some(t) => t,
            None => return u32::MAX,
        };
        match table[slot_id].as_ref() {
            Some(tcb) => tcb.snd_iss,
            None => return u32::MAX,
        }
    };

    crate::serial_verbose_println!(
        "TCP: connecting to {}:{} from port {}",
        remote_ip,
        remote_port,
        local_port
    );
    stack.active_opens.fetch_add(1, Ordering::Relaxed);
    if !send_syn_segment(stack, local_ip, local_port, remote_ip, remote_port, iss, 0, SYN, true) {
        let mut conns = stack.tcp.lock();
        if let Some(table) = conns.as_mut() {
            remove_slot_hash(stack, table, slot_id);
            table[slot_id] = None;
        }
        return u32::MAX;
    }

    slot_id as u32
}

pub fn connect_status(socket_id: u32) -> ConnectStatus {
    connect_status_for(socket_id, None)
}

/// Like `connect_status`, but also verifies that the slot still holds the
/// connection the caller started (identified by its ephemeral local port).
/// Closed TCBs without a stream key are reclaimed by the timer right after
/// an RST, and the slot index (= socket id) can then be reused by another
/// thread's `connect_start`. Without this check the first thread would
/// report the other thread's connection as its own (false "open").
pub(crate) fn connect_status_for(socket_id: u32, local_port: Option<u16>) -> ConnectStatus {
    match connect_result(socket_id, local_port) {
        Ok(true) => ConnectStatus::Established,
        Ok(false) => ConnectStatus::InProgress,
        Err(_) => ConnectStatus::Failed,
    }
}

/// Whether the connection is open, or why it failed. A failure is reported
/// once and releases the slot.
pub(crate) fn connect_result(socket_id: u32, local_port: Option<u16>) -> Result<bool, ConnectFailure> {
    let stack = &*namespace::current();
    let slot_id = socket_id as usize;
    let mut conns = stack.tcp.lock();
    let table = match conns.as_mut() {
        Some(t) => t,
        None => return Err(ConnectFailure::Refused),
    };
    let Some(tcb) = table.get_mut(slot_id).and_then(Option::as_mut) else {
        return Err(ConnectFailure::Refused);
    };
    if let Some(lp) = local_port {
        if tcb.local_port != lp {
            // Slot was reclaimed and reused: our connection is gone (reset).
            return Err(ConnectFailure::Refused);
        }
    }
    match tcb.state {
        // A quick peer may have sent everything and closed its side before the
        // connecting thread looks: the data is there and can be read.
        TcpState::Established | TcpState::CloseWait => {
            tcb.waiting_tid = 0;
            Ok(true)
        }
        state if state == TcpState::Closed || tcb.reset_received => {
            let failure = tcb.connect_failure;
            remove_slot_hash(stack, table, slot_id);
            table[slot_id] = None;
            Err(failure)
        }
        _ => Ok(false),
    }
}

/// Start an IPv6 active open without blocking.
pub fn connect_start_v6(remote_ip: Ipv6Addr, remote_port: u16) -> u32 {
    connect_start_v6_for_stream(remote_ip, remote_port, 0, None)
}

/// Reserve the descriptor key before sending SYN. A local RST can arrive
/// before connect returns, and the timer reclaims unowned closed sockets.
/// With `own`, only a listener of that program will do, see `own::NOT_OWN`.
pub(crate) fn connect_start_v6_for_stream(
    remote_ip: Ipv6Addr,
    remote_port: u16,
    stream_key: u64,
    own: Option<Launch>,
) -> u32 {
    let stack = &*namespace::current();
    let cfg = stack.config();
    let local_ip6 = if remote_ip.is_loopback() {
        Ipv6Addr::LOOPBACK
    } else if remote_ip.is_link_local() {
        cfg.ipv6_link_local
    } else if !cfg.ipv6_addr.is_unspecified() {
        cfg.ipv6_addr
    } else {
        cfg.ipv6_link_local
    };
    if local_ip6.is_unspecified() {
        return u32::MAX;
    }

    let local_port = alloc_ephemeral_port(stack);
    let tid = crate::task::scheduler::current_tid();
    let user = crate::task::scheduler::current_thread_uid();

    let (slot_id, iss) = {
        let mut conns = stack.tcp.lock();
        let table = match conns.as_mut() {
            Some(t) => t,
            None => return u32::MAX,
        };
        if !super::own::may_connect(table, own, IpAddr::V6(remote_ip), remote_port) {
            return super::own::NOT_OWN;
        }
        let mut found = None;
        for (i, slot) in table.iter_mut().enumerate() {
            if slot.is_none() {
                let mut tcb = Tcb::new_v6(local_ip6, local_port, remote_ip, remote_port);
                tcb.state = TcpState::SynSent;
                tcb.opener = Some(user);
                tcb.stream.key = stream_key;
                tcb.allow_only(own);
                tcb.snd_nxt = tcb.snd_iss.wrapping_add(1);
                tcb.owner_tid = tid;
                tcb.last_send_tick = crate::arch::hal::timer_current_ticks();
                let iss = tcb.snd_iss;
                *slot = Some(tcb);
                found = Some((i as u32, iss));
                break;
            }
        }
        match found {
            Some(v) => v,
            None => return u32::MAX,
        }
    };

    stack.active_opens.fetch_add(1, Ordering::Relaxed);
    if !send_syn_segment_v6(stack, local_ip6, local_port, remote_ip, remote_port, iss, 0, SYN, true) {
        let mut conns = stack.tcp.lock();
        if let Some(table) = conns.as_mut() {
            remove_slot_hash(stack, table, slot_id as usize);
            table[slot_id as usize] = None;
        }
        return u32::MAX;
    }

    slot_id
}

/// Active open: connect to a remote host. Returns socket ID or u32::MAX on error.
fn slot_local_port(socket_id: u32) -> Option<u16> {
    let stack = &*namespace::current();
    let conns = stack.tcp.lock();
    conns.as_ref()?.get(socket_id as usize)?.as_ref().map(|t| t.local_port)
}

/// Remove the slot only if it still holds our connection.
fn drop_slot_if_ours(stack: &namespace::NetworkNamespace, socket_id: u32, local_port: u16) {
    let mut conns = stack.tcp.lock();
    if let Some(table) = conns.as_mut() {
        let i = socket_id as usize;
        if table.get(i).and_then(Option::as_ref).map(|t| t.local_port) == Some(local_port) {
            remove_slot_hash(stack, table, i);
            table[i] = None;
        }
    }
}

/// After waking up or plugging in a cable, the link and then the address come
/// a little later. Where none comes, one wait for each state is enough.
fn wait_for_address(stack: &namespace::NetworkNamespace, remote_ip: Ipv4Addr, timeout_ticks: u32) {
    const SECONDS: u32 = 5;
    static IN_VAIN: AtomicU64 = AtomicU64::new(u64::MAX);
    let mut first = None;
    let start = crate::arch::hal::timer_current_ticks();
    let most = timeout_ticks.min(SECONDS * crate::arch::hal::timer_frequency_hz() as u32);
    while stack.id() == 0
        && remote_ip.0[0] != 127
        && crate::net::ipv4::source(stack, remote_ip) == Ipv4Addr::ZERO
    {
        let Some(state) = crate::net::changes::sample_link().filter(|l| l.enabled) else { return };
        let now = crate::arch::hal::timer_current_ticks();
        let link = crate::net::physical_generation() << 1 | u64::from(state.carrier);
        if age(now, start) >= most {
            // A shorter limit of the caller says nothing about the network,
            // nor does a link that came up in between.
            if most < timeout_ticks && *first.get_or_insert(link) == link {
                IN_VAIN.store(link, Ordering::Relaxed);
            }
            return;
        }
        first.get_or_insert(link);
        if IN_VAIN.load(Ordering::Relaxed) == link {
            return;
        }
        crate::task::scheduler::sleep_until(now.wrapping_add(10));
    }
}

/// Active open: connect to a remote host. Returns socket ID or u32::MAX on error.
pub fn connect(remote_ip: Ipv4Addr, remote_port: u16, timeout_ticks: u32) -> u32 {
    let stack = &*namespace::current();
    wait_for_address(stack, remote_ip, timeout_ticks);
    let socket_id = connect_start(remote_ip, remote_port);
    if socket_id == u32::MAX {
        return u32::MAX;
    }
    // Remember which connection is ours; the slot may be recycled once the
    // peer resets us.
    let Some(my_port) = slot_local_port(socket_id) else {
        return u32::MAX;
    };
    let tid = crate::task::scheduler::current_tid();

    // Wait for connection to establish (blocking)
    let start = crate::arch::hal::timer_current_ticks();

    // Poll once eagerly to process any pending packets.
    crate::net::poll();

    loop {
        match connect_status_for(socket_id, Some(my_port)) {
            ConnectStatus::Established => {
                crate::serial_verbose_println!("TCP: connected socket {}", socket_id);
                return socket_id;
            }
            ConnectStatus::Failed => {
                crate::serial_verbose_println!("TCP: connection refused");
                return u32::MAX;
            }
            ConnectStatus::InProgress => {}
        }

        {
            let mut conns = stack.tcp.lock();
            let table = match conns.as_mut() {
                Some(t) => t,
                None => return u32::MAX,
            };
            match table.get_mut(socket_id as usize).and_then(Option::as_mut) {
                Some(tcb) if tcb.local_port == my_port => tcb.waiting_tid = tid,
                _ => return u32::MAX,
            }
        }

        let now = crate::arch::hal::timer_current_ticks();
        if age(now, start) >= timeout_ticks {
            crate::serial_verbose_println!("TCP: connect timeout");
            drop_slot_if_ours(stack, socket_id, my_port);
            return u32::MAX;
        }

        let wake_at = crate::arch::hal::timer_current_ticks() + 1;
        crate::task::scheduler::sleep_until(wake_at);
        crate::net::poll();
    }
}

/// Active open over IPv6: connect to a remote host.
pub fn connect_v6(remote_ip: Ipv6Addr, remote_port: u16, timeout_ticks: u32) -> u32 {
    let stack = &*namespace::current();
    let socket_id = connect_start_v6(remote_ip, remote_port);
    if socket_id == u32::MAX {
        return u32::MAX;
    }
    let tid = crate::task::scheduler::current_tid();

    let start = crate::arch::hal::timer_current_ticks();
    crate::net::poll();

    loop {
        match connect_status(socket_id) {
            ConnectStatus::Established => return socket_id,
            ConnectStatus::Failed => return u32::MAX,
            ConnectStatus::InProgress => {}
        }

        {
            let mut conns = stack.tcp.lock();
            let table = match conns.as_mut() {
                Some(t) => t,
                None => return u32::MAX,
            };
            if let Some(tcb) = table.get_mut(socket_id as usize).and_then(Option::as_mut) {
                tcb.waiting_tid = tid;
            } else {
                return u32::MAX;
            }
        }

        let now = crate::arch::hal::timer_current_ticks();
        if age(now, start) >= timeout_ticks {
            let mut conns = stack.tcp.lock();
            if let Some(table) = conns.as_mut() {
                remove_slot_hash(stack, table, socket_id as usize);
                table[socket_id as usize] = None;
            }
            return u32::MAX;
        }
        let wake_at = crate::arch::hal::timer_current_ticks() + 1;
        crate::task::scheduler::sleep_until(wake_at);
    }
}

/// Passive open: listen on a local port. Returns listener socket ID or u32::MAX.
pub fn listen(port: u16, backlog: u16) -> u32 {
    listen_on(port, backlog, None, [true; 2], false)
}

/// Choose a port from the same sequence as outgoing connections and skip
/// existing native listeners and connections. LXE also checks its bound FDs.
pub(crate) fn available_port() -> Option<u16> {
    let stack = &*namespace::current();
    let conns = stack.tcp.lock();
    let table = conns.as_ref()?;
    (0..=table.len())
        .map(|_| alloc_ephemeral_port(stack))
        .find(|port| !table.iter().flatten().any(|tcb| tcb.local_port == *port))
}

pub(crate) fn listen_on(
    port: u16,
    _backlog: u16,
    address: Option<crate::net::types::IpAddr>,
    families: [bool; 2],
    local_only: bool,
) -> u32 {
    let local_only = local_only || crate::task::scheduler::listens_only_locally();
    let only_user = local_only.then(crate::task::scheduler::current_thread_uid);
    let stack = &*namespace::current();
    let cfg = stack.config();
    let tid = crate::task::scheduler::current_tid();
    let launch = crate::task::scheduler::current_launch();
    let mut conns = stack.tcp.lock();
    let table = match conns.as_mut() {
        Some(t) => t,
        None => return u32::MAX,
    };

    // Check if port is already in use
    for (i, slot) in table.iter().enumerate() {
        if let Some(tcb) = slot {
            let shared = (0..2).any(|i| families[i] && tcb.listen_families[i])
                && (address.is_none() || tcb.listen_addr.is_none() || address == tcb.listen_addr);
            if tcb.local_port == port && tcb.state == TcpState::Listen && shared {
                crate::serial_verbose_println!(
                    "TCP: port {} already listening (slot {} owner_tid={})",
                    port,
                    i,
                    tcb.owner_tid
                );
                return u32::MAX;
            }
        }
    }

    // Find a free slot
    let mut found = None;
    for (i, slot) in table.iter_mut().enumerate() {
        if slot.is_none() {
            let mut tcb = Tcb::new(cfg.ip, port, Ipv4Addr([0, 0, 0, 0]), 0);
            tcb.state = TcpState::Listen;
            tcb.listen_addr = address;
            tcb.listen_families = families;
            tcb.only_user = only_user;
            tcb.owner_tid = tid;
            tcb.launch = launch;
            *slot = Some(tcb);
            found = Some(i);
            break;
        }
    }

    match found {
        Some(id) => {
            crate::serial_verbose_println!("TCP: listening on port {} (socket {})", port, id);
            id as u32
        }
        None => {
            crate::serial_verbose_println!("TCP: no free slots for listen");
            u32::MAX
        }
    }
}

/// Inspect the completed passive opens without consuming one or touching
/// the listener's waiting thread. Callers perform network polling separately.
pub(crate) fn listener_readiness(listener_id: u32, ipv6: bool) -> Option<(bool, u32)> {
    let stack = &*namespace::current();
    let lid = listener_id as usize;
    let conns = stack.tcp.lock();
    let table = conns.as_ref()?;
    let listener = table.get(lid)?.as_ref()?;
    if listener.state != TcpState::Listen {
        return None;
    }
    let ready = table.iter().flatten().any(|tcb| tcb.pending_accept(lid, ipv6));
    Some((ready, listener.accept_epoch[ipv6 as usize]))
}

/// Accept a connection from a listening socket.
/// Blocks until a connection is established or timeout.
pub fn accept(listener_id: u32, timeout_ticks: u32) -> (u32, Ipv4Addr, u16) {
    let stack = &*namespace::current();
    let lid = listener_id as usize;
    if lid >= MAX_CONNECTIONS {
        return (u32::MAX, Ipv4Addr([0; 4]), 0);
    }

    let tid = crate::task::scheduler::current_tid();
    let start = crate::arch::hal::timer_current_ticks();

    // Poll once eagerly
    crate::net::poll();

    loop {
        {
            let mut conns = stack.tcp.lock();
            let table = match conns.as_mut() {
                Some(t) => t,
                None => return (u32::MAX, Ipv4Addr([0; 4]), 0),
            };

            // Verify listener is still valid
            let listen_valid = table[lid]
                .as_ref()
                .map(|t| t.state == TcpState::Listen)
                .unwrap_or(false);
            if !listen_valid {
                if let Some(tcb) = table[lid].as_mut() {
                    tcb.waiting_tid = 0;
                }
                return (u32::MAX, Ipv4Addr([0; 4]), 0);
            }

            // Find a ready connection spawned by this listener
            for i in 0..table.len() {
                let ready = table[i].as_ref().is_some_and(|tcb| tcb.pending_accept(lid, false));

                if ready {
                    let tcb = match table[i].as_mut() {
                        Some(t) => t,
                        None => continue,
                    };
                    tcb.accepted = true;
                    tcb.parent_listener = None;
                    tcb.owner_tid = crate::task::scheduler::current_tid();
                    let rip = tcb.remote_ip;
                    let rport = tcb.remote_port;
                    if let Some(listener) = table[lid].as_mut() {
                        listener.waiting_tid = 0;
                    }
                    crate::serial_verbose_println!(
                        "TCP: accepted socket {} from {}:{}",
                        i,
                        rip,
                        rport
                    );
                    stack.passive_opens.fetch_add(1, Ordering::Relaxed);
                    return (i as u32, rip, rport);
                }
            }

            // Check timeout
            let now = crate::arch::hal::timer_current_ticks();
            if age(now, start) >= timeout_ticks {
                if let Some(tcb) = table[lid].as_mut() {
                    tcb.waiting_tid = 0;
                }
                return (u32::MAX, Ipv4Addr([0; 4]), 0);
            }

            if let Some(tcb) = table[lid].as_mut() {
                tcb.waiting_tid = tid;
            }
        }

        let wake_at = crate::arch::hal::timer_current_ticks() + 1;
        crate::task::scheduler::sleep_until(wake_at);
        crate::net::poll();
    }
}

/// Accept an IPv6 connection from a listening socket.
pub fn accept_v6(listener_id: u32, timeout_ticks: u32) -> (u32, Ipv6Addr, u16) {
    let stack = &*namespace::current();
    let lid = listener_id as usize;
    if lid >= MAX_CONNECTIONS {
        return (u32::MAX, Ipv6Addr::UNSPECIFIED, 0);
    }

    let tid = crate::task::scheduler::current_tid();
    let start = crate::arch::hal::timer_current_ticks();

    crate::net::poll();

    loop {
        {
            let mut conns = stack.tcp.lock();
            let table = match conns.as_mut() {
                Some(t) => t,
                None => return (u32::MAX, Ipv6Addr::UNSPECIFIED, 0),
            };

            let listen_valid = table[lid]
                .as_ref()
                .map(|t| t.state == TcpState::Listen)
                .unwrap_or(false);
            if !listen_valid {
                if let Some(tcb) = table[lid].as_mut() {
                    tcb.waiting_tid = 0;
                }
                return (u32::MAX, Ipv6Addr::UNSPECIFIED, 0);
            }

            for i in 0..table.len() {
                let ready = table[i].as_ref().is_some_and(|tcb| tcb.pending_accept(lid, true));

                if ready {
                    let tcb = match table[i].as_mut() {
                        Some(t) => t,
                        None => continue,
                    };
                    tcb.accepted = true;
                    tcb.parent_listener = None;
                    tcb.owner_tid = crate::task::scheduler::current_tid();
                    let rip = tcb.remote_ip6;
                    let rport = tcb.remote_port;
                    if let Some(listener) = table[lid].as_mut() {
                        listener.waiting_tid = 0;
                    }
                    stack.passive_opens.fetch_add(1, Ordering::Relaxed);
                    return (i as u32, rip, rport);
                }
            }

            let now = crate::arch::hal::timer_current_ticks();
            if age(now, start) >= timeout_ticks {
                if let Some(tcb) = table[lid].as_mut() {
                    tcb.waiting_tid = 0;
                }
                return (u32::MAX, Ipv6Addr::UNSPECIFIED, 0);
            }

            if let Some(tcb) = table[lid].as_mut() {
                tcb.waiting_tid = tid;
            }
        }

        let wake_at = crate::arch::hal::timer_current_ticks() + 1;
        crate::task::scheduler::sleep_until(wake_at);
        crate::net::poll();
    }
}

/// Close a listening socket. Also cleans up any pending (unaccepted) connections.
pub fn close_listener(socket_id: u32) -> u32 {
    let stack = &*namespace::current();
    let id = socket_id as usize;
    if id >= MAX_CONNECTIONS {
        return u32::MAX;
    }

    let mut conns = stack.tcp.lock();
    let table = match conns.as_mut() {
        Some(t) => t,
        None => return u32::MAX,
    };

    let is_listener = table[id]
        .as_ref()
        .map(|t| t.state == TcpState::Listen)
        .unwrap_or(false);

    if !is_listener {
        return u32::MAX;
    }

    // Clean up pending connections
    for i in 0..table.len() {
        let is_pending = table[i]
            .as_ref()
            .map(|tcb| tcb.parent_listener == Some(id as u16) && !tcb.accepted)
            .unwrap_or(false);
        if is_pending {
            remove_slot_hash(stack, table, i);
            table[i] = None;
        }
    }

    remove_slot_hash(stack, table, id);
    table[id] = None;
    crate::serial_verbose_println!("TCP: listener socket {} closed", id);
    0
}

/// Close a TCP connection. Sends FIN, waits for ACK.
pub fn close(socket_id: u32) -> u32 {
    let stack = &*namespace::current();
    let id = socket_id as usize;
    if id >= MAX_CONNECTIONS {
        return u32::MAX;
    }

    // Check if it's a listener
    {
        let conns = stack.tcp.lock();
        if let Some(table) = conns.as_ref() {
            if let Some(tcb) = &table[id] {
                if tcb.state == TcpState::Listen {
                    drop(conns);
                    return close_listener(socket_id);
                }
            }
        }
    }

    // Get info and update state
    enum CloseInfo {
        Drain(u64),
        V4(Ipv4Addr, u16, Ipv4Addr, u16, u32, u32, u16),
        V6(Ipv6Addr, u16, Ipv6Addr, u16, u32, u32, u16),
    }
    let send_info: Option<CloseInfo> = {
        let mut conns = stack.tcp.lock();
        let table = match conns.as_mut() {
            Some(t) => t,
            None => return u32::MAX,
        };
        let tcb = match table[id].as_mut() {
            Some(t) => t,
            None => return u32::MAX,
        };

        match tcb.state {
            TcpState::Established | TcpState::CloseWait if tcb.stream.key != 0 => {
                tcb.stream.closing = true;
                Some(CloseInfo::Drain(tcb.stream.key))
            }
            TcpState::FinWait1 | TcpState::LastAck => None,
            // shutdown(SHUT_WR) can already have completed the local
            // half of the handshake. Keep the route for the peer's FIN.
            TcpState::FinWait2 | TcpState::TimeWait => {
                tcb.detach_after_fin_ack(crate::arch::hal::timer_current_ticks());
                return 0;
            }
            TcpState::Established | TcpState::CloseWait => {
                tcb.state = if tcb.state == TcpState::Established {
                    TcpState::FinWait1
                } else {
                    TcpState::LastAck
                };
                let seq = tcb.snd_nxt;
                let ack_num = tcb.rcv_nxt;
                let win = tcb.advertised_window();
                tcb.last_send_tick = crate::arch::hal::timer_current_ticks();
                tcb.retransmit_count = 0;
                tcb.snd_nxt = tcb.snd_nxt.wrapping_add(1);
                if tcb.is_ipv6 {
                    Some(CloseInfo::V6(
                        tcb.local_ip6,
                        tcb.local_port,
                        tcb.remote_ip6,
                        tcb.remote_port,
                        seq,
                        ack_num,
                        win,
                    ))
                } else {
                    Some(CloseInfo::V4(
                        tcb.local_ip,
                        tcb.local_port,
                        tcb.remote_ip,
                        tcb.remote_port,
                        seq,
                        ack_num,
                        win,
                    ))
                }
            }
            TcpState::Closed => {
                remove_slot_hash(stack, table, id);
                table[id] = None;
                return 0;
            }
            _ => {
                remove_slot_hash(stack, table, id);
                table[id] = None;
                return 0;
            }
        }
    };

    match send_info {
        Some(CloseInfo::Drain(key)) => super::stream::pump_in(stack, socket_id, key),
        Some(CloseInfo::V4(lip, lp, rip, rp, seq, ack_num, win)) => {
            send_segment(stack, lip, lp, rip, rp, seq, ack_num, FIN | ACK, win, &[]);
        }
        Some(CloseInfo::V6(lip6, lp, rip6, rp, seq, ack_num, win)) => {
            send_segment_v6(stack, lip6, lp, rip6, rp, seq, ack_num, FIN | ACK, win, &[]);
        }
        None => {}
    }

    // Wait only for our FIN to be acknowledged. Waiting for the peer's
    // application to close would deadlock two sockets on one event loop.
    let start = crate::arch::hal::timer_current_ticks();
    let timeout = 500; // half a second
    loop {
        crate::net::poll();

        {
            let mut conns = stack.tcp.lock();
            let table = match conns.as_mut() {
                Some(t) => t,
                None => return 0,
            };
            let state = table[id].as_ref().map(|tcb| tcb.state);
            match state {
                Some(TcpState::Closed) => {
                    remove_slot_hash(stack, table, id);
                    table[id] = None;
                    return 0;
                }
                Some(TcpState::FinWait2 | TcpState::TimeWait) => {
                    if let Some(tcb) = table[id].as_mut() {
                        tcb.detach_after_fin_ack(crate::arch::hal::timer_current_ticks());
                    }
                    return 0;
                }
                Some(_) => {}
                None => {
                    return 0;
                }
            }
            if let Some(tcb) = &table[id] {
                if tcb.reset_received {
                    remove_slot_hash(stack, table, id);
                    table[id] = None;
                    return 0;
                }
            }
        }

        let now = crate::arch::hal::timer_current_ticks();
        if age(now, start) >= timeout || crate::task::scheduler::user_retirement_requested() {
            // A slow receiver still gets the rest.
            let left = stack.tcp.lock().as_mut()
                .and_then(|table| table[id].as_mut())
                .is_some_and(|tcb| super::stream::leave(tcb, now));
            if left {
                return 0;
            }
            // Force close with RST
            enum RstInfo {
                V4(Ipv4Addr, u16, Ipv4Addr, u16, u32, u32),
                V6(Ipv6Addr, u16, Ipv6Addr, u16, u32, u32),
            }
            let rst_info = {
                let mut conns = stack.tcp.lock();
                let table = match conns.as_mut() {
                    Some(t) => t,
                    None => return 0,
                };
                let info = table[id].as_ref().map(|tcb| {
                    if tcb.is_ipv6 {
                        RstInfo::V6(
                            tcb.local_ip6,
                            tcb.local_port,
                            tcb.remote_ip6,
                            tcb.remote_port,
                            tcb.snd_nxt,
                            tcb.rcv_nxt,
                        )
                    } else {
                        RstInfo::V4(
                            tcb.local_ip,
                            tcb.local_port,
                            tcb.remote_ip,
                            tcb.remote_port,
                            tcb.snd_nxt,
                            tcb.rcv_nxt,
                        )
                    }
                });
                remove_slot_hash(stack, table, id);
                table[id] = None;
                info
            };
            match rst_info {
                Some(RstInfo::V4(lip, lp, rip, rp, sn, rn)) => {
                    send_segment(stack, lip, lp, rip, rp, sn, rn, RST, 0, &[]);
                }
                Some(RstInfo::V6(lip6, lp, rip6, rp, sn, rn)) => {
                    send_segment_v6(stack, lip6, lp, rip6, rp, sn, rn, RST, 0, &[]);
                }
                None => {}
            }
            return 0;
        }

        let wake_at = crate::arch::hal::timer_current_ticks() + 5;
        crate::task::scheduler::sleep_until(wake_at);
    }
}

/// Get connection state. Returns TcpState as u32, or u32::MAX if not found.
pub fn status(socket_id: u32) -> u32 {
    let stack = &*namespace::current();
    let id = socket_id as usize;
    if id >= MAX_CONNECTIONS {
        return u32::MAX;
    }
    let conns = stack.tcp.lock();
    let table = match conns.as_ref() {
        Some(t) => t,
        None => return u32::MAX,
    };
    match &table[id] {
        Some(tcb) => tcb.state as u32,
        None => u32::MAX,
    }
}

/// Half-close (SHUT_WR): send FIN but don't block. Connection can still receive.
pub fn shutdown_write(socket_id: u32) -> u32 {
    let stack = &*namespace::current();
    let id = socket_id as usize;
    if id >= MAX_CONNECTIONS {
        return u32::MAX;
    }

    enum ShutInfo {
        Drain(u64),
        V4(Ipv4Addr, u16, Ipv4Addr, u16, u32, u32, u16),
        V6(Ipv6Addr, u16, Ipv6Addr, u16, u32, u32, u16),
    }
    let send_info: Option<ShutInfo> = {
        let mut conns = stack.tcp.lock();
        let table = match conns.as_mut() {
            Some(t) => t,
            None => return u32::MAX,
        };
        let tcb = match table[id].as_mut() {
            Some(t) => t,
            None => return u32::MAX,
        };

        match tcb.state {
            // The end follows after everything that was accepted.
            TcpState::Established | TcpState::CloseWait if tcb.stream.key != 0 => {
                tcb.stream.closing = true;
                Some(ShutInfo::Drain(tcb.stream.key))
            }
            TcpState::Established => {
                tcb.state = TcpState::FinWait1;
                let seq = tcb.snd_nxt;
                let ack_num = tcb.rcv_nxt;
                let win = tcb.advertised_window();
                tcb.last_send_tick = crate::arch::hal::timer_current_ticks();
                tcb.retransmit_count = 0;
                tcb.snd_nxt = tcb.snd_nxt.wrapping_add(1);
                if tcb.is_ipv6 {
                    Some(ShutInfo::V6(
                        tcb.local_ip6,
                        tcb.local_port,
                        tcb.remote_ip6,
                        tcb.remote_port,
                        seq,
                        ack_num,
                        win,
                    ))
                } else {
                    Some(ShutInfo::V4(
                        tcb.local_ip,
                        tcb.local_port,
                        tcb.remote_ip,
                        tcb.remote_port,
                        seq,
                        ack_num,
                        win,
                    ))
                }
            }
            _ => None,
        }
    };

    match send_info {
        Some(ShutInfo::Drain(key)) => super::stream::pump_in(stack, socket_id, key),
        Some(ShutInfo::V4(lip, lp, rip, rp, seq, ack_num, win)) => {
            send_segment(stack, lip, lp, rip, rp, seq, ack_num, FIN | ACK, win, &[]);
        }
        Some(ShutInfo::V6(lip6, lp, rip6, rp, seq, ack_num, win)) => {
            send_segment_v6(stack, lip6, lp, rip6, rp, seq, ack_num, FIN | ACK, win, &[]);
        }
        None => {}
    }

    0
}

/// KUnit hook: a recycled slot must never be reported as our connection.
/// A peer that sent its data and closed at once is still a connection.
/// Returns `(own_status, foreign_status, slot_untouched, quick_peer_status)`.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_slot_identity() -> Option<(ConnectStatus, ConnectStatus, bool, ConnectStatus)> {
    let stack = &*namespace::current();
    let (ip, rip) = (Ipv4Addr([10, 255, 0, 1]), Ipv4Addr([10, 255, 0, 2]));
    // KUnit runs before the network stack is up: use a temporary table.
    let temp = {
        let mut conns = stack.tcp.lock();
        if conns.is_none() {
            let mut t = alloc::vec::Vec::new();
            t.resize_with(MAX_CONNECTIONS, || None);
            *conns = Some(t);
            true
        } else {
            false
        }
    };
    let slot = {
        let mut conns = stack.tcp.lock();
        let table = conns.as_mut()?;
        let i = table.iter().rposition(|s| s.is_none())?;
        let mut tcb = Tcb::new(ip, 61001, rip, 80);
        tcb.state = TcpState::Established;
        table[i] = Some(tcb);
        i as u32
    };
    let own = connect_status_for(slot, Some(61001));
    // Another caller started its connection on this slot after ours was reset.
    let foreign = connect_status_for(slot, Some(61002));
    if let Some(tcb) = stack.tcp.lock().as_mut().and_then(|t| t[slot as usize].as_mut()) {
        tcb.state = TcpState::CloseWait;
    }
    let quick = connect_status_for(slot, Some(61001));
    let untouched = {
        let mut conns = stack.tcp.lock();
        let table = conns.as_mut()?;
        let ok = table[slot as usize].as_ref().map(|t| t.local_port) == Some(61001);
        table[slot as usize] = None;
        ok
    };
    if temp {
        *stack.tcp.lock() = None;
    }
    Some((own, foreign, untouched, quick))
}
