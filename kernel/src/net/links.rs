// SPDX-License-Identifier: MIT
//! Network adapters beside the preferred one. Each has its own address,
//! neighbours and identity, so several work at the same time.
//!
//! The preferred adapter lives in `NET_CONFIG` and serves everything without
//! a better route. A generation names one adapter for as long as it keeps its
//! role; whoever waits for an answer notices when it changes.
use super::types::{Ipv4Addr, MacAddr, NetConfig};
use crate::sync::spinlock::Spinlock;
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub(super) type Neighbors = BTreeMap<u32, (MacAddr, u32)>;

struct Link {
    generation: u64,
    /// Name in the interface settings, such as `eth1`
    name: String,
    mac: MacAddr,
    ip: Ipv4Addr,
    mask: Ipv4Addr,
    gateway: Ipv4Addr,
    dns: Ipv4Addr,
    neighbors: Neighbors,
}
impl Link {
    fn new(mac: MacAddr, name: &str) -> Self {
        Self {
            generation: next_generation(),
            name: name.into(),
            mac,
            ip: Ipv4Addr::ZERO,
            mask: Ipv4Addr::ZERO,
            gateway: Ipv4Addr::ZERO,
            dns: Ipv4Addr::ZERO,
            neighbors: BTreeMap::new(),
        }
    }
    fn config(&self) -> NetConfig {
        let mut cfg = NetConfig::new();
        cfg.mac = self.mac;
        cfg.ip = self.ip;
        cfg.mask = self.mask;
        cfg.gateway = self.gateway;
        cfg.dns = self.dns;
        cfg
    }
}

/// Take it after `NET_CONFIG` and after the adapter registry.
static LINKS: Spinlock<Vec<Link>> = Spinlock::new(Vec::new());
/// Spares the usual computer with one adapter the lock.
static COUNT: AtomicUsize = AtomicUsize::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub(super) fn next_generation() -> u64 {
    GENERATION.fetch_add(1, Ordering::Relaxed) + 1
}
fn find<T>(pick: impl Fn(&Link) -> bool, f: impl FnOnce(&mut Link) -> T) -> Option<T> {
    if COUNT.load(Ordering::Acquire) == 0 {
        return None;
    }
    LINKS.lock().iter_mut().find(|l| pick(l)).map(f)
}

/// Follow the registry: adapters come and go.
pub(crate) fn sync(present: &[([u8; 6], String)]) {
    let mut links = LINKS.lock();
    links.retain(|l| present.iter().any(|(mac, _)| *mac == l.mac.0));
    for (mac, name) in present {
        match links.iter_mut().find(|l| l.mac.0 == *mac) {
            Some(link) => link.name.clone_from(name),
            None => links.push(Link::new(MacAddr(*mac), name)),
        }
    }
    COUNT.store(links.len(), Ordering::Release);
}
/// The preferred adapter steps back and keeps its address.
pub(super) fn demote(cfg: &NetConfig, neighbors: Neighbors) {
    if cfg.mac == MacAddr::ZERO {
        return;
    }
    let mut link = Link::new(cfg.mac, "");
    link.ip = cfg.ip;
    link.mask = cfg.mask;
    link.gateway = cfg.gateway;
    link.dns = cfg.dns;
    link.neighbors = neighbors;
    let mut links = LINKS.lock();
    links.retain(|l| l.mac != cfg.mac);
    links.push(link);
    COUNT.store(links.len(), Ordering::Release);
}
/// An adapter becomes the preferred one and brings its address along.
pub(super) fn promote(mac: [u8; 6]) -> Option<(NetConfig, Neighbors)> {
    let mut links = LINKS.lock();
    let index = links.iter().position(|l| l.mac.0 == mac)?;
    let link = links.swap_remove(index);
    COUNT.store(links.len(), Ordering::Release);
    Some((link.config(), link.neighbors))
}

/// Configuration of an adapter, unless its role changed.
pub(super) fn config(generation: u64) -> Option<NetConfig> {
    let (cfg, _, current) = super::physical_config_identity();
    if current == generation {
        return Some(cfg);
    }
    find(|l| l.generation == generation, |l| l.config())
}
pub(super) fn alive(generation: u64) -> bool {
    super::physical_generation() == generation
        || find(|l| l.generation == generation, |_| ()).is_some()
}
pub(super) fn neighbor(generation: u64, ip: Ipv4Addr) -> Option<MacAddr> {
    if super::physical_generation() == generation {
        return super::arp::lookup(ip);
    }
    find(|l| l.generation == generation, |l| l.neighbors.get(&ip.to_u32()).map(|n| n.0)).flatten()
}
/// Note who sent an ARP packet to this adapter. Returns its configuration.
pub(super) fn learn(at: [u8; 6], ip: Ipv4Addr, mac: MacAddr) -> Option<(NetConfig, u64)> {
    let now = crate::arch::hal::timer_current_ticks();
    find(|l| l.mac.0 == at, |l| {
        l.neighbors.insert(ip.to_u32(), (mac, now));
        (l.config(), l.generation)
    })
}
pub(super) fn of(mac: [u8; 6]) -> Option<NetConfig> {
    find(|l| l.mac.0 == mac, |l| l.config())
}
/// Configuration and identity by hardware address, for the system.
pub(crate) fn state(mac: [u8; 6]) -> Option<(NetConfig, u64)> {
    find(|l| l.mac.0 == mac, |l| (l.config(), l.generation))
}
/// Give an adapter a fixed address.
pub(super) fn apply(generation: u64, ip: Ipv4Addr, mask: Ipv4Addr, gateway: Ipv4Addr, dns: Ipv4Addr) -> bool {
    find(|l| l.generation == generation, |l| {
        super::lease::forget(l.mac);
        (l.ip, l.mask, l.gateway, l.dns) = (ip, mask, gateway, dns);
    })
    .is_some()
}
/// See `change_ipv4`.
pub(super) fn change<T>(
    generation: u64,
    decide: impl FnOnce(MacAddr, super::Settings) -> (Option<super::Settings>, T),
) -> Option<T> {
    find(|l| l.generation == generation, |l| {
        let (new, result) = decide(l.mac, [l.ip, l.mask, l.gateway, l.dns]);
        if let Some(new) = new {
            [l.ip, l.mask, l.gateway, l.dns] = new;
        }
        result
    })
}
pub(super) fn names() -> Vec<String> {
    LINKS.lock().iter().map(|l| l.name.clone()).collect()
}
/// Give an adapter its fixed address, or take it away.
pub(super) fn configure(name: &str, fixed: Option<&super::interfaces::IfaceConfig>) -> bool {
    let none = Ipv4Addr::ZERO;
    let values = fixed.map_or((none, none, none, none), |p| {
        (p.address, p.netmask, p.gateway, p.dns)
    });
    find(|l| l.name == name, |l| {
        super::lease::forget(l.mac);
        (l.ip, l.mask, l.gateway, l.dns) = values;
    }).is_some()
}
pub(super) fn name(generation: u64) -> Option<String> {
    find(|l| l.generation == generation, |l| l.name.clone())
}
/// An adapter other than the preferred one has this address.
pub(crate) fn own(ip: Ipv4Addr) -> bool {
    ip != Ipv4Addr::ZERO && find(|l| l.ip == ip, |_| ()).is_some()
}

/// Way of a packet: the adapter that owns the sender's address, then the one
/// in the network of the target, then the one with a router.
pub(crate) fn route(dst: Ipv4Addr, src: Option<Ipv4Addr>) -> (NetConfig, u64) {
    let (cfg, _, generation) = super::physical_config_identity();
    if COUNT.load(Ordering::Acquire) == 0 {
        return (cfg, generation);
    }
    let links = LINKS.lock();
    let others = links.iter().map(|l| (l.ip, l.mask, l.gateway));
    match choose((cfg.ip, cfg.mask, cfg.gateway), others, dst, src) {
        Some(index) => (links[index].config(), links[index].generation),
        None => (cfg, generation),
    }
}
type Net = (Ipv4Addr, Ipv4Addr, Ipv4Addr);
/// Index among the others, or none for the preferred adapter
fn choose(
    main: Net,
    others: impl Iterator<Item = Net> + Clone,
    dst: Ipv4Addr,
    src: Option<Ipv4Addr>,
) -> Option<usize> {
    let ready = |n: &Net| n.0 != Ipv4Addr::ZERO;
    let inside = |n: &Net| ready(n) && (n.0.to_u32() ^ dst.to_u32()) & n.1.to_u32() == 0;
    if let Some(src) = src.filter(|s| *s != Ipv4Addr::ZERO) {
        if src == main.0 {
            return None;
        }
        if let Some(index) = others.clone().position(|n| n.0 == src) {
            return Some(index);
        }
    }
    if inside(&main) || dst == Ipv4Addr::BROADCAST || dst.is_multicast() {
        return None;
    }
    // The narrowest network that holds the target
    let near = others.clone().enumerate().filter(|(_, n)| inside(n));
    if let Some((index, _)) = near.max_by_key(|(_, n)| n.1.to_u32()) {
        return Some(index);
    }
    if ready(&main) && main.2 != Ipv4Addr::ZERO {
        return None;
    }
    others.clone().position(|n| ready(&n) && n.2 != Ipv4Addr::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;
    const NONE: Ipv4Addr = Ipv4Addr::ZERO;
    const M24: Ipv4Addr = Ipv4Addr([255, 255, 255, 0]);
    fn ip(a: u8, b: u8, c: u8, d: u8) -> Ipv4Addr {
        Ipv4Addr([a, b, c, d])
    }
    fn go(main: Net, others: &[Net], dst: Ipv4Addr, src: Option<Ipv4Addr>) -> Option<usize> {
        choose(main, others.iter().copied(), dst, src)
    }
    #[test]
    fn picks_the_adapter() {
        let main = (ip(10, 0, 2, 15), M24, ip(10, 0, 2, 2));
        let others = [
            (NONE, NONE, NONE),
            (ip(10, 1, 0, 5), ip(255, 0, 0, 0), NONE),
            (ip(192, 168, 7, 9), M24, ip(192, 168, 7, 1)),
            (ip(10, 1, 3, 5), M24, NONE),
        ];
        let to = |dst, src| go(main, &others, dst, src);
        assert_eq!(to(ip(10, 0, 2, 2), None), None);
        assert_eq!(to(ip(192, 168, 7, 1), None), Some(2));
        assert_eq!(to(ip(10, 9, 9, 9), None), Some(1));
        assert_eq!(to(ip(10, 1, 3, 77), None), Some(3), "narrowest network");
        assert_eq!(to(ip(1, 1, 1, 1), None), None, "router of the preferred one");
        assert_eq!(to(Ipv4Addr::BROADCAST, None), None);
        assert_eq!(to(ip(224, 0, 0, 251), None), None);
        // An answer leaves where the question came in.
        assert_eq!(to(ip(1, 1, 1, 1), Some(ip(192, 168, 7, 9))), Some(2));
        assert_eq!(to(ip(192, 168, 7, 1), Some(main.0)), None);
        assert_eq!(to(ip(192, 168, 7, 1), Some(ip(9, 9, 9, 9))), Some(2));
    }
    #[test]
    fn same_network_stays_with_the_preferred_adapter() {
        let main = (ip(192, 168, 1, 10), M24, ip(192, 168, 1, 1));
        let other = [(ip(192, 168, 1, 11), M24, ip(192, 168, 1, 1))];
        assert_eq!(go(main, &other, ip(192, 168, 1, 50), None), None);
        assert_eq!(go(main, &other, ip(192, 168, 1, 50), Some(other[0].0)), Some(0));
    }
    #[test]
    fn uses_another_router_if_the_preferred_adapter_has_none() {
        let other = [(ip(192, 168, 7, 9), M24, ip(192, 168, 7, 1))];
        assert_eq!(go((NONE, NONE, NONE), &other, ip(1, 1, 1, 1), None), Some(0));
        assert_eq!(go((ip(10, 0, 0, 1), M24, NONE), &other, ip(1, 1, 1, 1), None), Some(0));
        assert_eq!(go((NONE, NONE, NONE), &[], ip(1, 1, 1, 1), None), None);
    }
}
