//! A network stack lives as long as its last task, handle or socket.
//! Network ingress always selects the stack owning the interface. In
//! particular, an IRQ must never inherit the interrupted task's identity.
use super::{
    tcp,
    types::{Ipv4Addr, Ipv6Addr, NetConfig},
    udp,
};
use crate::sync::spinlock::Spinlock;
use alloc::{
    collections::BTreeMap,
    sync::{Arc, Weak},
    vec::Vec,
};
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, Ordering};

static NEXT_ID: AtomicU32 = AtomicU32::new(1);
static STACKS: Spinlock<Vec<Weak<NetworkNamespace>>> = Spinlock::new(Vec::new());
pub(super) static INITIAL: NetworkNamespace = NetworkNamespace::empty(0, 0);

pub struct NetworkNamespace {
    id: u32,
    /// User namespace that created the stack, 0 for the initial one.
    pub(crate) owner: u32,
    /// Never forward transit traffic until enabled by a network administrator.
    forward_ipv4: AtomicBool,
    loopback_up: AtomicBool,
    pub(super) echo_range: AtomicU64,
    pub(super) echoes: Spinlock<Vec<super::icmp::EchoEndpoint>>,
    pub(crate) tcp: Spinlock<Option<Vec<Option<tcp::tcb::Tcb>>>>,
    pub(super) udp: Spinlock<Option<BTreeMap<u16, udp::PortConfig>>>,
    pub(super) ping: Spinlock<Vec<super::icmp::PingReply>>,
    pub(super) ping6: Spinlock<Vec<super::icmpv6::Ping6Reply>>,
    pub(super) next_udp: AtomicU32,
    /// 0 until the first connection.
    pub(super) next_port: Spinlock<u16>,
    pub(super) hints: [AtomicU16; tcp::CONN_HASH_SIZE],
    pub(super) last_check: AtomicU32,
    pub(super) active_opens: AtomicU64,
    pub(super) passive_opens: AtomicU64,
    pub(super) segments_sent: AtomicU64,
    pub(super) segments_recv: AtomicU64,
    pub(super) retransmits: AtomicU64,
    pub(super) resets_sent: AtomicU64,
    pub(super) conn_errors: AtomicU64,
}

impl core::fmt::Debug for NetworkNamespace {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NetworkNamespace")
            .field("id", &self.id)
            .finish()
    }
}

impl NetworkNamespace {
    pub fn loopback_up(&self) -> bool {
        self.loopback_up.load(Ordering::Acquire)
    }

    pub(crate) fn set_loopback_up(&self, up: bool) -> bool {
        if self.id == 0 { return false; }
        self.loopback_up.store(up, Ordering::Release);
        true
    }

    pub fn ipv4_forwarding(&self) -> bool {
        self.forward_ipv4.load(Ordering::Acquire)
    }

    /// Only the initial network stack owns the physical interface.
    pub(crate) fn set_ipv4_forwarding(&self, enable: bool) -> bool {
        if self.id != 0 { return false; }
        self.forward_ipv4.store(enable, Ordering::Release);
        if !enable { super::forward::clear(); }
        true
    }

    const fn empty(id: u32, owner: u32) -> Self {
        Self {
            id,
            owner,
            forward_ipv4: AtomicBool::new(false),
            loopback_up: AtomicBool::new(true),
            echo_range: AtomicU64::new(1 << 32), // empty interval [1,0]
            echoes: Spinlock::new(Vec::new()),
            tcp: Spinlock::new(None),
            udp: Spinlock::new(None),
            ping: Spinlock::new(Vec::new()),
            ping6: Spinlock::new(Vec::new()),
            next_udp: AtomicU32::new(0),
            next_port: Spinlock::new(0),
            hints: [const { AtomicU16::new(u16::MAX) }; tcp::CONN_HASH_SIZE],
            last_check: AtomicU32::new(0),
            active_opens: AtomicU64::new(0),
            passive_opens: AtomicU64::new(0),
            segments_sent: AtomicU64::new(0),
            segments_recv: AtomicU64::new(0),
            retransmits: AtomicU64::new(0),
            resets_sent: AtomicU64::new(0),
            conn_errors: AtomicU64::new(0),
        }
    }

    pub fn create(owner: u32) -> Option<Arc<Self>> {
        let id = NEXT_ID
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .ok()?;
        let ns = Arc::new(Self::empty(id, owner));
        let mut table = Vec::new();
        table.try_reserve_exact(tcp::tcb::MAX_CONNECTIONS).ok()?;
        table.resize_with(tcp::tcb::MAX_CONNECTIONS, || None);
        *ns.tcp.lock() = Some(table);
        *ns.udp.lock() = Some(BTreeMap::new());
        let mut stacks = STACKS.lock();
        // Preserve the indices of other live entries while maintenance
        // walks the registry without holding its lock across callbacks.
        if let Some(slot) = stacks.iter_mut().find(|w| w.strong_count() == 0) {
            *slot = Arc::downgrade(&ns);
            return Some(ns);
        }
        // Keep maintenance bounded even for repeated unshare calls.
        if stacks.len() >= 128 {
            return None;
        }
        stacks.try_reserve(1).ok()?;
        stacks.push(Arc::downgrade(&ns));
        Some(ns)
    }

    pub fn id(&self) -> u32 {
        self.id
    }
    pub fn config(&self) -> NetConfig {
        if self.id == 0 {
            return super::config();
        }
        let mut cfg = NetConfig::new();
        cfg.ip = Ipv4Addr([127, 0, 0, 1]);
        cfg.mask = Ipv4Addr([255, 0, 0, 0]);
        cfg.ipv6_addr = Ipv6Addr::LOOPBACK;
        cfg.ipv6_prefix_len = 128;
        cfg
    }
}

pub struct Current(Option<Arc<NetworkNamespace>>);
impl core::ops::Deref for Current {
    type Target = NetworkNamespace;
    fn deref(&self) -> &NetworkNamespace {
        self.0.as_deref().unwrap_or(&INITIAL)
    }
}

/// Resolve only at a task entry point, before taking any transport locks.
pub fn current() -> Current {
    Current(crate::task::scheduler::current_network_namespace())
}

/// Reaping and periodic work may run on a different thread from the owner.
pub(super) fn for_each(mut visit: impl FnMut(&NetworkNamespace)) {
    visit(&INITIAL);
    let mut index = 0;
    loop {
        let next = {
            let mut stacks = STACKS.lock();
            while stacks.last().is_some_and(|w| w.strong_count() == 0) {
                stacks.pop();
            }
            let Some(entry) = stacks.get(index) else {
                break;
            };
            entry.upgrade()
        };
        if let Some(ns) = next {
            visit(&ns);
        }
        index += 1;
    }
}
