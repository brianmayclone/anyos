// SPDX-License-Identifier: MIT
//! Bounded history of changes to the primary network interface. Writers
//! hold either NET_CONFIG or the NIC registry; readers never acquire those
//! locks under HISTORY. No allocation or socket access on the producer path.
use super::types::{Ipv4Addr, Ipv6Addr, NetConfig};
use crate::drivers::network::NetworkDriver;
use crate::sync::spinlock::Spinlock;
use core::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Link {
    pub mac: [u8; 6],
    pub enabled: bool,
    pub carrier: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Change {
    Link(Link),
    Ipv4 {
        ip: Ipv4Addr,
        prefix: u8,
        added: bool,
    },
    Ipv6 {
        ip: Ipv6Addr,
        prefix: u8,
        added: bool,
    },
}

#[derive(Clone, Copy)]
pub(crate) enum Topic {
    Link,
    Ipv4,
    Ipv6,
}

impl Change {
    pub fn topic(self) -> Topic {
        match self {
            Self::Link(_) => Topic::Link,
            Self::Ipv4 { .. } => Topic::Ipv4,
            Self::Ipv6 { .. } => Topic::Ipv6,
        }
    }
}

const CAPACITY: usize = 32;
struct History {
    next: u64,
    latest: [u64; 3],
    lost_until: [u64; 3],
    ring: [Option<Change>; CAPACITY],
    link: Option<Link>,
}

static HISTORY: Spinlock<History> = Spinlock::new(History {
    next: 0,
    latest: [0; 3],
    lost_until: [0; 3],
    ring: [None; CAPACITY],
    link: None,
});

impl History {
    fn push(&mut self, change: Change) {
        let slot = self.next as usize % CAPACITY;
        if let Some(old) = self.ring[slot] {
            self.lost_until[old.topic() as usize] = self.next + 1 - CAPACITY as u64;
        }
        self.ring[slot] = Some(change);
        self.next += 1;
        self.latest[change.topic() as usize] = self.next;
    }
}

pub(crate) fn observe(driver: &dyn NetworkDriver) -> Link {
    let link = Link {
        mac: driver.get_mac(),
        enabled: driver.is_enabled(),
        carrier: driver.link_up(),
    };
    let mut history = HISTORY.lock();
    if history.link != Some(link) {
        history.link = Some(link);
        history.push(Change::Link(link));
    }
    link
}

// The NIC registry serializes observations with administrative transitions.
// Some hardware can report carrier state only by polling its status register.
pub(crate) fn sample_link() -> Option<Link> {
    crate::drivers::network::with_net(|driver| observe(driver))
}

/// Avoid repeated NIC register reads when several listeners poll together.
/// Administrative changes publish synchronously, independent of this timer.
pub(crate) fn poll_link() {
    static LAST: AtomicU32 = AtomicU32::new(0);
    let now = crate::arch::hal::timer_current_ticks();
    let last = LAST.load(Ordering::Relaxed);
    let period = (crate::arch::hal::timer_frequency_hz() / 100).max(1) as u32;
    if now.wrapping_sub(last) >= period
        && LAST
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    {
        sample_link();
    }
}

pub(super) fn ipv4(cfg: &NetConfig, ip: Ipv4Addr, mask: Ipv4Addr) {
    let prefix = |m: Ipv4Addr| u32::from_be_bytes(m.0).leading_ones() as u8;
    if cfg.ip == ip && prefix(cfg.mask) == prefix(mask) {
        return;
    }
    let mut history = HISTORY.lock();
    if history.link.is_none() {
        return;
    }
    if cfg.ip != Ipv4Addr::ZERO {
        history.push(Change::Ipv4 {
            ip: cfg.ip,
            prefix: prefix(cfg.mask),
            added: false,
        });
    }
    if ip != Ipv4Addr::ZERO {
        history.push(Change::Ipv4 {
            ip,
            prefix: prefix(mask),
            added: true,
        });
    }
}

pub(super) fn ipv6(cfg: &NetConfig, ip: Ipv6Addr, prefix: u8) {
    if cfg.ipv6_addr == ip && cfg.ipv6_prefix_len == prefix {
        return;
    }
    let mut history = HISTORY.lock();
    if history.link.is_none() {
        return;
    }
    if !cfg.ipv6_addr.is_unspecified() {
        history.push(Change::Ipv6 {
            ip: cfg.ipv6_addr,
            prefix: cfg.ipv6_prefix_len,
            added: false,
        });
    }
    if !ip.is_unspecified() {
        history.push(Change::Ipv6 {
            ip,
            prefix,
            added: true,
        });
    }
}

pub(crate) fn next_sequence() -> u64 {
    HISTORY.lock().next
}

/// Last publication for these topics, including changes evicted from the
/// ring. This also reports readiness for an overrun until acknowledged.
pub(crate) fn latest(interested: impl Fn(Topic) -> bool) -> u64 {
    let h = HISTORY.lock();
    [Topic::Link, Topic::Ipv4, Topic::Ipv6]
        .into_iter()
        .filter(|&t| interested(t))
        .map(|t| h.latest[t as usize])
        .max()
        .unwrap_or(0)
}

/// Return the subscribed change and the next cursor. On overrun, return
/// the first recoverable cursor, only if a subscribed change was lost.
pub(crate) fn read(
    cursor: u64,
    interested: impl Fn(Topic) -> bool,
) -> Result<Option<(Change, u64)>, u64> {
    let h = HISTORY.lock();
    let first = h.next.saturating_sub(CAPACITY as u64);
    if cursor < first {
        for topic in [Topic::Link, Topic::Ipv4, Topic::Ipv6] {
            if interested(topic) && h.lost_until[topic as usize] > cursor {
                return Err(first);
            }
        }
    }
    for i in cursor.max(first)..h.next {
        if let Some(change) = h.ring[i as usize % CAPACITY] {
            if interested(change.topic()) {
                return Ok(Some((change, i + 1)));
            }
        }
    }
    Ok(None)
}
