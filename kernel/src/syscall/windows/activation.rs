//! Local COM activation and running items. Only keys, tickets and HRESULTs
//! cross address spaces. All application callbacks stay on the owner STA.
#[cfg(not(test))]
use super::{current_process_pd, Spinlock};
#[cfg(not(test))]
use crate::task::scheduler::{current_thread_gid, current_thread_uid, current_tid};
#[cfg(not(test))]
use alloc::vec::Vec;

const OFFLINE: u32 = 0x80010108;
const UNREGISTERED: u32 = 0x80040154;
const BUSY: u32 = 0x8007000e;
const PENDING: u32 = 0x8000000a;

#[derive(Clone, Copy, PartialEq)]
struct Peer {
    pd: u64,
    tid: u32,
    uid: u16,
    gid: u16,
}
impl Peer {
    fn same_user(self, other: Self) -> bool {
        self.uid == other.uid && self.gid == other.gid
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Published,
    Claimed,
    Requested,
    Creating,
    Ready(u32),
    Dropped,
}
enum Key {
    Class([u8; 16]),
    Item(Vec<u8>),
    Lookup(u32),
}

struct Slot {
    key: Key,
    ticket: u32,
    server: Peer,
    client: Option<Peer>,
    phase: Phase,
}
impl Slot {
    fn no_owner_reference(&self) -> bool {
        matches!(self.key, Key::Lookup(_))
            && (self.phase == Phase::Requested
                || matches!(self.phase, Phase::Ready(hr) if hr >> 31 != 0))
    }
}
struct Broker {
    seq: u32,
    slots: Vec<Slot>,
}
impl Broker {
    const fn new() -> Self {
        Self {
            seq: 0,
            slots: Vec::new(),
        }
    }
    fn cleanup(&mut self, pd: u64) {
        self.slots.retain_mut(|s| {
            if s.server.pd == pd {
                return false;
            }
            if s.client.map(|c| c.pd) == Some(pd) {
                if s.no_owner_reference() {
                    return false;
                }
                s.phase = Phase::Dropped;
            }
            true
        });
    }
    fn publish(&mut self, p: Peer, cls: [u8; 16]) -> u32 {
        self.insert(p, Key::Class(cls), None)
    }
    fn insert(&mut self, p: Peer, key: Key, client: Option<Peer>) -> u32 {
        if self.seq == 0x7fff_ffff
            || self.slots.len() >= 256
            || self.slots.iter().filter(|s| s.server.pd == p.pd).count() >= 64
        {
            return BUSY;
        }
        self.seq += 1;
        self.slots.push(Slot {
            key,
            ticket: self.seq,
            server: p,
            client,
            phase: if client.is_some() {
                Phase::Requested
            } else {
                Phase::Published
            },
        });
        self.seq
    }
    fn request(&mut self, p: Peer, cls: [u8; 16]) -> u32 {
        for s in &mut self.slots {
            if s.phase == Phase::Published
                && matches!(s.key, Key::Class(id) if id == cls)
                && p.same_user(s.server)
                && p.pd != s.server.pd
            {
                s.client = Some(p);
                s.phase = Phase::Claimed;
                return s.ticket;
            }
        }
        UNREGISTERED
    }
    // 9: register a canonical UTF-16 item, 10: request IUnknown, 11: IsRunning.
    // No raw object pointer or moniker hash is ever used as an identity.
    fn item(&mut self, p: Peer, op: u32, name: Vec<u8>) -> u32 {
        if name.is_empty() || name.len() > 512 || name.len() % 2 != 0 {
            return 0x80070057;
        }
        if op == 9 {
            return self.insert(p, Key::Item(name), None);
        }
        let Some(s) = self
            .slots
            .iter()
            .filter(|s| {
                p.pd != s.server.pd
                    && p.same_user(s.server)
                    && matches!(&s.key, Key::Item(key) if *key == name)
            })
            .min_by_key(|s| s.ticket)
        else {
            return if op == 11 { 1 } else { 0x800401e3 };
        };
        if op == 11 {
            return 0;
        }
        self.insert(s.server, Key::Lookup(s.ticket), Some(p))
    }
    fn command(&mut self, p: Peer, op: u32, ticket: u32, hr: u32) -> u32 {
        let Some(i) = self.slots.iter().position(|s| s.ticket == ticket) else {
            return OFFLINE;
        };
        if matches!(self.slots[i].key, Key::Item(_)) {
            if self.slots[i].server != p {
                return OFFLINE;
            }
            return match op {
                12 => {
                    // Claim once under the broker lock. Revoke cancels queued
                    // requests, but acquired interfaces outlive registration.
                    for lookup in &mut self.slots {
                        if matches!(lookup.key, Key::Lookup(t) if t == ticket)
                            && lookup.phase == Phase::Requested
                        {
                            lookup.phase = Phase::Creating;
                            return lookup.ticket;
                        }
                    }
                    0
                }
                5 => {
                    self.slots.retain(|s| {
                        s.ticket != ticket
                            && !(matches!(s.key, Key::Lookup(t) if t == ticket)
                                && s.phase == Phase::Requested)
                    });
                    0
                }
                _ => OFFLINE,
            };
        }
        let s = &mut self.slots[i];
        if p == s.server {
            match op {
                3 => {
                    return match s.phase {
                        Phase::Requested if matches!(s.key, Key::Class(_)) => {
                            s.phase = Phase::Creating;
                            1
                        }
                        Phase::Dropped => 2,
                        _ => 0,
                    }
                }
                4 if s.phase == Phase::Creating => {
                    s.phase = Phase::Ready(if hr == PENDING { 0x80004005 } else { hr });
                    return 0;
                }
                5 => {
                    self.slots.swap_remove(i);
                    return 0;
                }
                _ => (),
            }
        }
        if s.client.is_some_and(|c| c.pd == p.pd && c.same_user(p)) {
            match op {
                6 => {
                    return match s.phase {
                        Phase::Ready(result) => result,
                        Phase::Requested | Phase::Creating => PENDING,
                        _ => OFFLINE,
                    }
                }
                8 if s.phase == Phase::Claimed => {
                    s.phase = Phase::Requested;
                    return 0;
                }
                7 => {
                    if s.no_owner_reference() {
                        self.slots.swap_remove(i);
                        return 0;
                    }
                    s.phase = Phase::Dropped;
                    return 0;
                }
                _ => (),
            }
        }
        OFFLINE
    }
}
#[cfg(not(test))]
static BUS: Spinlock<Broker> = Spinlock::new(Broker::new());
#[cfg(not(test))]
pub(super) fn cleanup(pd: u64) {
    BUS.lock().cleanup(pd)
}
#[cfg(not(test))]
pub(super) fn dispatch(op: u32, arg: u64, hr: u32) -> u32 {
    let Some(pd) = current_process_pd() else {
        return OFFLINE;
    };
    let p = Peer {
        pd,
        tid: current_tid(),
        uid: current_thread_uid(),
        gid: current_thread_gid(),
    };
    if matches!(op, 9..=11) {
        let Some(name) = crate::syscall::handlers::helpers::copy_user_bytes(arg, hr as usize, 512)
        else {
            return 0x80004003;
        };
        return BUS.lock().item(p, op, name);
    }
    if op == 1 || op == 2 {
        let Some(raw) = crate::syscall::handlers::helpers::copy_user_bytes(arg, 16, 16) else {
            return 0x80004003;
        };
        let Ok(cls) = raw.as_slice().try_into() else {
            return 0x80004003;
        };
        return if op == 1 {
            BUS.lock().publish(p, cls)
        } else {
            BUS.lock().request(p, cls)
        };
    }
    BUS.lock().command(p, op, arg as u32, hr)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SERVER: Peer = Peer {
        pd: 1,
        tid: 10,
        uid: 7,
        gid: 9,
    };
    const CLIENT: Peer = Peer {
        pd: 2,
        tid: 20,
        ..SERVER
    };
    const CLASS: [u8; 16] = [42; 16];

    #[test]
    fn exclusive_claim_and_sta_dispatch() {
        let mut b = Broker::new();
        let k = b.publish(SERVER, CLASS);
        assert_eq!(b.request(SERVER, CLASS), UNREGISTERED);
        assert_eq!(b.request(Peer { uid: 0, ..CLIENT }, CLASS), UNREGISTERED);
        assert_eq!(b.request(Peer { gid: 0, ..CLIENT }, CLASS), UNREGISTERED);
        assert_eq!(b.request(CLIENT, CLASS), k);
        assert_eq!(b.request(CLIENT, CLASS), UNREGISTERED);
        assert_eq!(b.command(SERVER, 3, k, 0), 0);
        assert_eq!(b.command(Peer { pd: 3, ..CLIENT }, 8, k, 0), OFFLINE);
        assert_eq!(b.command(CLIENT, 8, k, 0), 0);
        assert_eq!(b.command(CLIENT, 8, k, 0), OFFLINE);
        assert_eq!(b.command(CLIENT, 6, k, 0), PENDING);
        assert_eq!(b.command(Peer { tid: 17, ..SERVER }, 3, k, 0), OFFLINE);
        assert_eq!(b.command(SERVER, 3, k, 0), 1);
        assert_eq!(b.command(SERVER, 3, k, 0), 0);
        assert_eq!(b.command(CLIENT, 4, k, 0), OFFLINE);
        assert_eq!(b.command(SERVER, 4, k, 0x80004002), 0);
        assert_eq!(b.command(CLIENT, 6, k, 0), 0x80004002);
        assert_eq!(b.command(CLIENT, 7, k, 0), 0);
        assert_eq!(b.command(SERVER, 3, k, 0), 2);
        assert_eq!(b.command(SERVER, 5, k, 0), 0);
        assert!(b.slots.is_empty());
    }
    #[test]
    fn process_exit_invalidates_pending_calls() {
        let mut b = Broker::new();
        let k = b.publish(SERVER, CLASS);
        b.request(CLIENT, CLASS);
        b.command(CLIENT, 8, k, 0);
        b.command(SERVER, 3, k, 0);
        b.cleanup(CLIENT.pd);
        assert_eq!(b.command(SERVER, 4, k, 0), OFFLINE);
        assert_eq!(b.command(SERVER, 3, k, 0), 2);
        b.cleanup(SERVER.pd);
        assert_eq!(b.command(CLIENT, 6, k, 0), OFFLINE);
        assert_ne!(b.publish(SERVER, CLASS), k);
    }
    #[test]
    fn bounded_publication() {
        let mut b = Broker::new();
        for _ in 0..64 {
            assert!(b.publish(SERVER, CLASS) < 0x80000000);
        }
        assert_eq!(b.publish(SERVER, CLASS), BUSY);
        b.cleanup(SERVER.pd);
        b.seq = 0x7fff_ffff;
        assert_eq!(b.publish(SERVER, CLASS), BUSY);
    }
}

#[cfg(test)]
mod running_tests {
    use super::*;
    const STA: Peer = Peer {
        pd: 300,
        tid: 5,
        uid: 12,
        gid: 13,
    };
    const CLIENT: Peer = Peer {
        pd: 301,
        tid: 6,
        ..STA
    };

    #[test]
    fn item_lookup_is_scoped_and_revoke_keeps_acquired_objects() {
        let mut b = Broker::new();
        let name = b"a\0b\0".to_vec();
        let key = b.item(STA, 9, name.clone());
        assert_eq!(b.item(CLIENT, 11, name.clone()), 0);
        for p in [STA, Peer { gid: 0, ..CLIENT }, Peer { uid: 0, ..CLIENT }] {
            assert_eq!(b.item(p, 11, name.clone()), 1);
            assert_eq!(b.item(p, 10, name.clone()), 0x800401e3);
        }
        assert_eq!(b.item(CLIENT, 10, name[..2].to_vec()), 0x800401e3);
        let first = b.item(CLIENT, 10, name.clone());
        let next = b.item(CLIENT, 10, name.clone());
        assert_ne!(first, next);
        assert_eq!(b.command(CLIENT, 6, first, 0), PENDING);
        assert_eq!(b.command(Peer { tid: 9, ..STA }, 12, key, 0), OFFLINE);
        assert_eq!(b.command(STA, 12, key, 0), first);
        assert_eq!(b.command(STA, 4, first, 0), 0);
        assert_eq!(b.command(STA, 5, key, 0), 0);
        assert_eq!(b.item(CLIENT, 11, name), 1);
        assert_eq!(b.command(CLIENT, 6, next, 0), OFFLINE);
        assert_eq!(b.command(CLIENT, 6, first, 0), 0);
        assert_eq!(b.command(CLIENT, 7, first, 0), 0);
        assert_eq!(b.command(STA, 3, first, 0), 2);
        assert_eq!(b.command(STA, 5, first, 0), 0);
        assert!(b.slots.is_empty());
    }

    #[test]
    fn cancelled_and_abandoned_items_are_reaped() {
        let mut b = Broker::new();
        for bad in [vec![], vec![0], vec![0; 514]] {
            assert_eq!(b.item(STA, 9, bad), 0x80070057);
        }
        let key = b.item(STA, 9, vec![1, 0]);
        for _ in 0..300 {
            let item = b.item(CLIENT, 10, vec![1, 0]);
            assert_eq!(b.command(STA, 12, key, 0), item);
            assert_eq!(b.command(STA, 4, item, 0x80004002), 0);
            assert_eq!(b.command(CLIENT, 6, item, 0), 0x80004002);
            assert_eq!(b.command(CLIENT, 7, item, 0), 0);
            let item = b.item(CLIENT, 10, vec![1, 0]);
            assert_eq!(b.command(CLIENT, 7, item, 0), 0);
        }
        assert_eq!(b.command(STA, 12, key, 0), 0);
        let ticket = b.item(CLIENT, 10, vec![1, 0]);
        assert_eq!(b.command(STA, 12, key, 0), ticket);
        b.cleanup(CLIENT.pd);
        assert_eq!(b.command(STA, 4, ticket, 0), OFFLINE);
        b.cleanup(STA.pd);
        assert!(b.slots.is_empty());
    }
}
