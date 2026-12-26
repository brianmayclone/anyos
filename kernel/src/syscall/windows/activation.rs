//! Local COM activation and running items. Only keys, tickets, status and bounded messages
//! cross address spaces. All application callbacks stay on the owner STA.
#[cfg(not(test))]
use super::{current_process_pd, Spinlock};
#[cfg(not(test))]
use crate::task::scheduler::{current_thread_gid, current_thread_uid, current_tid};
#[cfg(not(test))]
use alloc::{sync::Arc, vec::Vec};
#[cfg(test)]
use std::sync::Arc;

const MAX_PAYLOAD: usize = 16 * 1024;
const INVALID_ARG: u32 = 0x80070057;
const TOO_SMALL: u32 = 0x8007007a;

// One request/reply per acquired item at a time. No address or kernel
// handle interpretation. At most 256 slots hold a 16 KiB payload each.
enum Exchange {
    Idle,
    Queued(Arc<[u8]>),
    Processing,
    Replied(Arc<[u8]>),
}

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
    Offered,
    Claimed,
    Requested,
    Creating,
    Ready(u32),
    Dropped,
}
enum Key {
    Class([u8; 16]),
    Factory([u8; 16]),
    Item(Vec<u8>),
    Lookup(u32),
    Reverse { parent: u32, call: u64 },
}

struct Slot {
    key: Key,
    ticket: u32,
    server: Peer,
    client: Option<Peer>,
    phase: Phase,
    exchange: Exchange,
    call: u64,
}
impl Slot {
    fn no_owner_reference(&self) -> bool {
        matches!(self.key, Key::Lookup(_))
            && (matches!(self.phase, Phase::Claimed | Phase::Requested)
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
    /// The thread at the other end of a ticket.
    fn partner(&self, p: Peer, ticket: u32) -> Option<u32> {
        let slot = self.slots.iter().find(|s| s.ticket == ticket)?;
        if slot.server == p {
            slot.client.map(|c| c.tid)
        } else if slot.client.is_some_and(|c| c.pd == p.pd && c.same_user(p)) {
            Some(slot.server.tid)
        } else {
            None
        }
    }
    /// Returns the threads of other programs that dealt with this one.
    fn cleanup(&mut self, pd: u64) -> Vec<u32> {
        let left = self.slots.iter().filter_map(|s| match s.client {
            Some(client) if s.server.pd == pd => Some(client.tid),
            Some(client) if client.pd == pd => Some(s.server.tid),
            _ => None,
        }).collect();
        self.slots.retain_mut(|s| {
            if s.server.pd == pd {
                return false;
            }
            if s.client.map(|c| c.pd) == Some(pd) {
                if s.no_owner_reference() {
                    return false;
                }
                s.phase = Phase::Dropped;
                s.exchange = Exchange::Idle;
            }
            true
        });
        left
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
            exchange: Exchange::Idle,
            call: 0,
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
        // A reusable factory stays published. Each client owns a distinct
        // claim which the server sees only after CreateInstance (op 8).
        if let Some(factory) = self.slots.iter().find(|s| {
            matches!(s.key, Key::Factory(id) if id == cls)
                && p.same_user(s.server) && p.pd != s.server.pd
        }) {
            let k = self.insert(factory.server, Key::Lookup(factory.ticket), Some(p));
            if k != BUSY {
                self.slots.last_mut().unwrap().phase = Phase::Claimed;
            }
            return k;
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
    fn channel(&mut self, p: Peer, op: u32, ticket: u32) -> Result<&mut Slot, u32> {
        self.slots
            .iter_mut()
            .find(|s| {
                s.ticket == ticket
                    && matches!(s.key, Key::Lookup(_) | Key::Class(_) | Key::Reverse { .. })
                    // An owner pumping its STA before acceptance sees an
                    // idle offer, never a disconnected callback channel.
                    && (s.phase == Phase::Ready(0) || (op == 14 && s.phase == Phase::Offered))
                    && match op {
                        13 | 16 => s.client == Some(p),
                        14 | 15 => s.server == p,
                        _ => false,
                    }
            })
            .ok_or(OFFLINE)
    }

    fn send(&mut self, p: Peer, op: u32, ticket: u32, packet: Arc<[u8]>) -> u32 {
        if packet.len() <= 4
            || packet.len() > MAX_PAYLOAD + 4
            || packet[..4] != ((packet.len() - 4) as u32).to_le_bytes()
        {
            return INVALID_ARG;
        }
        let Ok(channel) = self.channel(p, op, ticket) else {
            return OFFLINE;
        };
        channel.exchange = match (op, &channel.exchange) {
            (13, Exchange::Idle) => {
                let Some(next) = channel.call.checked_add(1) else {
                    return BUSY;
                };
                channel.call = next;
                Exchange::Queued(packet)
            }
            (15, Exchange::Processing) => Exchange::Replied(packet),
            _ => return 0x80010001, // RPC_E_CALL_REJECTED
        };
        0
    }

    // Pin the packet across a fallible copyout. Failed reads leave the
    // packet available to retry. Never touch userspace under the BUS lock.
    fn peek(&mut self, p: Peer, op: u32, ticket: u32, capacity: usize) -> Result<Arc<[u8]>, u32> {
        match (op, &self.channel(p, op, ticket)?.exchange) {
            (14, Exchange::Queued(packet)) | (16, Exchange::Replied(packet)) => {
                if packet.len() - 4 > capacity {
                    Err(TOO_SMALL)
                } else {
                    Ok(packet.clone())
                }
            }
            _ => Err(PENDING),
        }
    }

    fn consume(&mut self, p: Peer, op: u32, ticket: u32, packet: &Arc<[u8]>) -> u32 {
        let Ok(channel) = self.channel(p, op, ticket) else {
            return OFFLINE;
        };
        channel.exchange = match (op, &channel.exchange) {
            (14, Exchange::Queued(current)) if Arc::ptr_eq(current, packet) => Exchange::Processing,
            (16, Exchange::Replied(current)) if Arc::ptr_eq(current, packet) => Exchange::Idle,
            _ => return OFFLINE,
        };
        0
    }

    fn command(&mut self, p: Peer, op: u32, ticket: u32, hr: u32) -> u32 {
        // A synchronous client can distinguish an unanswered queue from
        // a method already dispatched to its server, without consuming data.
        if op == 17 {
            return match self.channel(p, 16, ticket) {
                Ok(s) if matches!(s.exchange, Exchange::Processing | Exchange::Replied(_)) => 0,
                Ok(s) if matches!(s.exchange, Exchange::Queued(_)) => PENDING,
                _ => OFFLINE,
            };
        }
        let Some(i) = self.slots.iter().position(|s| s.ticket == ticket) else {
            return OFFLINE;
        };
        if op == 20 && hr == 0 {
            // Reserve a callback for exactly the next request, even on a
            // reusable channel. The exporting STA becomes the new server.
            let Ok(parent) = self.channel(p, 13, ticket) else {
                return OFFLINE;
            };
            if !matches!(parent.exchange, Exchange::Idle) {
                return OFFLINE;
            }
            let Some(call) = parent.call.checked_add(1) else {
                return BUSY;
            };
            let remote = parent.server;
            let export = self.insert(
                p,
                Key::Reverse {
                    parent: ticket,
                    call,
                },
                Some(remote),
            );
            if export != BUSY {
                self.slots.last_mut().unwrap().phase = Phase::Offered;
            }
            return export;
        }
        let slot = &self.slots[i];
        if let Key::Reverse { parent, call } = slot.key {
            if op == 21 && hr == parent && slot.client == Some(p) && slot.phase == Phase::Offered {
                // Check and accept under the same lock as parent reply,
                // cancellation, process teardown and owner-side discard.
                if !self.slots.iter().any(|s| {
                    s.ticket == parent
                        && s.call == call
                        && s.server == p
                        && s.client == Some(slot.server)
                        && s.phase == Phase::Ready(0)
                        && matches!(s.exchange, Exchange::Processing)
                }) {
                    return OFFLINE;
                }
                self.slots[i].phase = Phase::Ready(0);
                return 0;
            }
            if op == 22 && hr == 0 && slot.server == p {
                if slot.phase == Phase::Ready(0) {
                    return 1;
                }
                self.slots.swap_remove(i);
                return 0;
            }
            if op == 3 && slot.server == p && slot.phase == Phase::Offered {
                return 0;
            }
            // Only the designated callback STA can release the proxy.
            if (slot.phase == Phase::Offered && !(op == 5 && slot.server == p))
                || (slot.server != p && slot.client != Some(p))
            {
                return OFFLINE;
            }
        }
        if matches!(self.slots[i].key, Key::Item(_) | Key::Factory(_)) {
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
                                && matches!(s.phase, Phase::Claimed | Phase::Requested))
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
                // The registering STA can use its own factory directly. Consume
                // a single-use ticket under the same lock as external claims.
                19 if s.phase == Phase::Published && matches!(s.key, Key::Class(_)) => {
                    self.slots.swap_remove(i);
                    return 0;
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
                    s.exchange = Exchange::Idle;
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
    let left = BUS.lock().cleanup(pd);
    left.into_iter().for_each(super::waits::tell_thread);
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
    // 13 submit, 14 fetch request, 15 reply, 16 fetch reply. The third
    // argument is the ticket. arg points at a LE u32 byte count (capacity
    // on fetch) followed by the payload. On timeout, drop via 7 and acquire
    // a new lease so a late reply cannot reach a subsequent call.
    if matches!(op, 13..=16) {
        use crate::syscall::handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
        const BAD_PTR: u32 = 0x80004003;
        let Some(header) = copy_user_bytes(arg, 4, 4) else {
            return BAD_PTR;
        };
        let count = u32::from_le_bytes([header[0], header[1], header[2], header[3]]) as usize;
        if count == 0 || count > MAX_PAYLOAD {
            return INVALID_ARG;
        }
        if op == 13 || op == 15 {
            let Some(data) = copy_user_bytes(arg, count + 4, MAX_PAYLOAD + 4) else {
                return BAD_PTR;
            };
            let packet = Arc::from(data);
            let (status, other) = {
                let mut bus = BUS.lock();
                (bus.send(p, op, hr, packet), bus.partner(p, hr))
            };
            tell(status, other);
            return status;
        }
        let packet = match BUS.lock().peek(p, op, hr, count) {
            Ok(packet) => packet,
            Err(status) => return status,
        };
        if !copy_to_user_bytes(arg, &packet, count + 4) {
            return BAD_PTR;
        }
        return BUS.lock().consume(p, op, hr, &packet);
    }
    if matches!(op, 9..=11) {
        let Some(name) = crate::syscall::handlers::helpers::copy_user_bytes(arg, hr as usize, 512)
        else {
            return 0x80004003;
        };
        let (status, other) = {
            let mut bus = BUS.lock();
            let status = bus.item(p, op, name);
            (status, if op == 10 { bus.partner(p, status) } else { None })
        };
        tell(0, other);
        return status;
    }
    if matches!(op, 1 | 2 | 18) {
        let Some(raw) = crate::syscall::handlers::helpers::copy_user_bytes(arg, 16, 16) else {
            return 0x80004003;
        };
        let Ok(cls) = raw.as_slice().try_into() else {
            return 0x80004003;
        };
        return if op == 1 {
            BUS.lock().publish(p, cls)
        } else if op == 18 {
            BUS.lock().insert(p, Key::Factory(cls), None)
        } else {
            BUS.lock().request(p, cls)
        };
    }
    if matches!(op, 20..=22) && arg > u32::MAX as u64 {
        return OFFLINE;
    }
    // 4 made, 5 withdrawn, 7 released, 8 wanted. The slot can be gone afterwards.
    let (status, other) = {
        let mut bus = BUS.lock();
        let other = if matches!(op, 4 | 5 | 7 | 8) { bus.partner(p, arg as u32) } else { None };
        (bus.command(p, op, arg as u32, hr), other)
    };
    tell(status, other);
    status
}
/// The other side sleeps until it hears of what it waits for.
#[cfg(not(test))]
fn tell(status: u32, other: Option<u32>) {
    if let (0, Some(tid)) = (status, other) {
        super::waits::tell_thread(tid);
    }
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
        assert_eq!(b.partner(CLIENT, k), Some(SERVER.tid));
        assert_eq!(b.partner(SERVER, k), Some(CLIENT.tid));
        assert_eq!(b.partner(Peer { pd: 3, ..CLIENT }, k), None);
        assert_eq!(b.command(CLIENT, 6, k, 0), 0x80004002);
        assert_eq!(b.command(CLIENT, 7, k, 0), 0);
        assert_eq!(b.command(SERVER, 3, k, 0), 2);
        assert_eq!(b.command(SERVER, 5, k, 0), 0);
        assert!(b.slots.is_empty());
    }
    #[test]
    fn owner_claim_competes_with_external_single_use_claims() {
        let mut b = Broker::new();
        let k = b.publish(SERVER, CLASS);
        for peer in [CLIENT, Peer { tid: 99, ..SERVER }, Peer { uid: 8, ..SERVER }] {
            assert_eq!(b.command(peer, 19, k, 0), OFFLINE);
        }
        assert_eq!(b.command(SERVER, 19, k, 0), 0);
        assert_eq!(b.command(SERVER, 19, k, 0), OFFLINE);
        assert_eq!(b.request(CLIENT, CLASS), UNREGISTERED);
        assert!(b.slots.is_empty());

        let k = b.publish(SERVER, CLASS);
        assert_eq!(b.request(CLIENT, CLASS), k);
        assert_eq!(b.command(SERVER, 19, k, 0), OFFLINE);
        assert_eq!(b.command(CLIENT, 8, k, 0), 0);
        assert_eq!(b.command(SERVER, 19, k, 0), OFFLINE);
        assert_eq!(b.command(SERVER, 3, k, 0), 1);
        assert_eq!(b.command(SERVER, 4, k, 0), 0);
        assert_eq!(b.command(CLIENT, 6, k, 0), 0);
        let factory = b.insert(SERVER, Key::Factory(CLASS), None);
        assert_eq!(b.command(SERVER, 19, factory, 0), OFFLINE);
        assert_ne!(b.request(CLIENT, CLASS), UNREGISTERED);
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
    fn class_channel_requires_a_ready_instance_and_both_owner_threads() {
        let mut b = Broker::new();
        let k = b.publish(SERVER, CLASS);
        let packet = || Arc::from([1u8, 0, 0, 0, 42]);
        assert_eq!(b.request(CLIENT, CLASS), k);
        assert_eq!(b.send(CLIENT, 13, k, packet()), OFFLINE);
        assert_eq!(b.command(CLIENT, 8, k, 0), 0);
        assert_eq!(b.command(SERVER, 3, k, 0), 1);
        assert_eq!(b.send(CLIENT, 13, k, packet()), OFFLINE);
        assert_eq!(b.command(SERVER, 4, k, 0), 0);
        assert_eq!(b.send(Peer { tid: 99, ..CLIENT }, 13, k, packet()), OFFLINE);
        assert_eq!(b.send(CLIENT, 13, k, packet()), 0);
        assert_eq!(b.peek(Peer { tid: 99, ..SERVER }, 14, k, 1), Err(OFFLINE));
        let req = b.peek(SERVER, 14, k, 1).unwrap();
        assert_eq!(b.consume(SERVER, 14, k, &req), 0);
        assert_eq!(b.send(SERVER, 15, k, packet()), 0);
        let reply = b.peek(CLIENT, 16, k, 1).unwrap();
        assert_eq!(b.consume(CLIENT, 16, k, &reply), 0);
        assert_eq!(b.command(CLIENT, 7, k, 0), 0);
        assert_eq!(b.send(CLIENT, 13, k, packet()), OFFLINE);
    }
    #[test]
    fn callback_requires_successful_class_activation_and_survives_reply() {
        let mut b = Broker::new();
        let k = b.publish(SERVER, CLASS);
        assert_eq!(b.request(CLIENT, CLASS), k);
        assert_eq!(b.command(CLIENT, 20, k, 0), OFFLINE);
        assert_eq!(b.command(CLIENT, 8, k, 0), 0);
        assert_eq!(b.command(SERVER, 3, k, 0), 1);
        assert_eq!(b.command(CLIENT, 20, k, 0), OFFLINE);
        assert_eq!(b.command(SERVER, 4, k, 0), 0);
        let cb = b.command(CLIENT, 20, k, 0);
        let packet = || Arc::from([1u8, 0, 0, 0, 42]);
        assert_eq!(b.send(CLIENT, 13, k, packet()), 0);
        let msg = b.peek(SERVER, 14, k, 1).unwrap();
        assert_eq!(b.consume(SERVER, 14, k, &msg), 0);
        assert_eq!(b.command(SERVER, 21, cb, k), 0);
        assert_eq!(b.send(SERVER, 15, k, packet()), 0);
        let reply = b.peek(CLIENT, 16, k, 1).unwrap();
        assert_eq!(b.consume(CLIENT, 16, k, &reply), 0);
        assert_eq!(b.command(CLIENT, 22, cb, 0), 1);
        assert_eq!(b.command(SERVER, 7, cb, 0), 0);
        assert_eq!(b.command(CLIENT, 3, cb, 0), 2);
        assert_eq!(b.command(CLIENT, 5, cb, 0), 0);
    }

    #[test]
    fn reusable_factory_owns_separate_claims_and_revoke_keeps_live_instances() {
        let mut b = Broker::new();
        let k = b.insert(SERVER, Key::Factory(CLASS), None);
        assert_eq!(b.request(SERVER, CLASS), UNREGISTERED);
        assert_eq!(b.request(Peer { uid: 0, ..CLIENT }, CLASS), UNREGISTERED);
        let a = b.request(CLIENT, CLASS);
        let c = b.request(CLIENT, CLASS);
        assert_ne!(a, c);
        assert_eq!(b.command(SERVER, 12, k, 0), 0);
        assert_eq!(b.command(CLIENT, 8, a, 0), 0);
        assert_eq!(b.command(SERVER, 12, k, 0), a);
        assert_eq!(b.command(SERVER, 4, a, 0), 0);
        let unused = b.request(CLIENT, CLASS);
        assert_eq!(b.command(CLIENT, 7, unused, 0), 0);
        assert_eq!(b.slots.len(), 3);
        assert_eq!(b.command(SERVER, 5, k, 0), 0);
        assert_eq!(b.command(CLIENT, 8, c, 0), OFFLINE);
        assert_eq!(b.command(CLIENT, 6, a, 0), 0);
        assert_eq!(b.request(CLIENT, CLASS), UNREGISTERED);
        assert_eq!(b.command(CLIENT, 7, a, 0), 0);
        assert_eq!(b.command(SERVER, 3, a, 0), 2);
        assert_eq!(b.command(SERVER, 5, a, 0), 0);
        assert!(b.slots.is_empty());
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

    fn lease(b: &mut Broker) -> u32 {
        let key = b.item(STA, 9, vec![1, 0]);
        let ticket = b.item(CLIENT, 10, vec![1, 0]);
        assert_eq!(b.command(STA, 12, key, 0), ticket);
        assert_eq!(b.command(STA, 4, ticket, 0), 0);
        assert_eq!(b.command(STA, 5, key, 0), 0);
        ticket
    }
    fn packet(len: usize) -> Arc<[u8]> {
        let mut bytes = vec![37; len + 4];
        bytes[..4].copy_from_slice(&(len as u32).to_le_bytes());
        bytes.into()
    }

    fn process(b: &mut Broker, ticket: u32) {
        assert_eq!(b.send(CLIENT, 13, ticket, packet(8)), 0);
        let packet = b.peek(STA, 14, ticket, 8).unwrap();
        assert_eq!(b.consume(STA, 14, ticket, &packet), 0);
    }

    #[test]
    fn apartment_shutdown_can_withdraw_an_unaccepted_callback() {
        let mut b = Broker::new();
        let parent = lease(&mut b);
        let t = b.command(CLIENT, 20, parent, 0);
        assert_eq!(b.command(STA, 5, t, 0), OFFLINE);
        assert_eq!(b.command(CLIENT, 5, t, 0), 0);
        assert_eq!(b.command(STA, 21, t, parent), OFFLINE);
        assert_eq!(b.command(CLIENT, 22, t, 0), OFFLINE);
    }

    #[test]
    fn reverse_requires_exact_stas_and_dispatch_of_the_matching_call() {
        let mut b = Broker::new();
        let parent = lease(&mut b);
        let other = lease(&mut b);
        let sibling = Peer { tid: 8, ..STA };
        let wrong = Peer { tid: 7, ..CLIENT };
        assert_eq!(b.command(wrong, 20, parent, 0), OFFLINE);
        assert_eq!(b.command(STA, 20, parent, 0), OFFLINE);
        assert_eq!(b.command(CLIENT, 20, parent, 1), OFFLINE);
        let reverse = b.command(CLIENT, 20, parent, 0);
        assert!(reverse > 0 && reverse < 0x80000000 && reverse != parent);
        assert_eq!(b.command(CLIENT, 3, reverse, 0), 0);
        assert_eq!(b.peek(CLIENT, 14, reverse, 8), Err(PENDING));
        assert_eq!(b.peek(wrong, 14, reverse, 8), Err(OFFLINE));
        assert_eq!(b.send(STA, 13, reverse, packet(1)), OFFLINE);
        assert_eq!(b.command(STA, 7, reverse, 0), OFFLINE);
        assert_eq!(b.command(STA, 21, reverse, parent), OFFLINE);
        process(&mut b, other);
        assert_eq!(b.command(STA, 21, reverse, other), OFFLINE);
        assert_eq!(b.send(CLIENT, 13, parent, packet(8)), 0);
        assert_eq!(b.command(CLIENT, 20, parent, 0), OFFLINE);
        let msg = b.peek(STA, 14, parent, 8).unwrap();
        assert_eq!(b.command(STA, 21, reverse, parent), OFFLINE);
        assert_eq!(b.consume(STA, 14, parent, &msg), 0);
        assert_eq!(b.command(CLIENT, 20, parent, 0), OFFLINE);
        for imposter in [
            sibling,
            Peer { uid: 3, ..STA },
            Peer { gid: 4, ..STA },
            Peer { pd: 222, ..STA },
            CLIENT,
        ] {
            assert_eq!(b.command(imposter, 21, reverse, parent), OFFLINE);
        }
        assert_eq!(b.command(STA, 21, reverse, parent), 0);
        assert_eq!(b.command(STA, 21, reverse, parent), OFFLINE);
        assert_eq!(b.command(wrong, 22, reverse, 0), OFFLINE);
        assert_eq!(b.command(CLIENT, 22, reverse, 0), 1);
        assert_eq!(b.command(sibling, 7, reverse, 0), OFFLINE);
        assert_eq!(b.command(CLIENT, 7, parent, 0), 0);
        assert_eq!(b.command(STA, 5, parent, 0), 0);

        // Independent, reversed channel after the parent has gone away.
        assert_eq!(b.send(sibling, 13, reverse, packet(4)), OFFLINE);
        assert_eq!(b.send(STA, 13, reverse, packet(4)), 0);
        let msg = b.peek(CLIENT, 14, reverse, 4).unwrap();
        assert_eq!(b.consume(CLIENT, 14, reverse, &msg), 0);
        assert_eq!(b.send(CLIENT, 15, reverse, packet(12)), 0);
        let msg = b.peek(STA, 16, reverse, 12).unwrap();
        assert_eq!(b.consume(STA, 16, reverse, &msg), 0);
        assert_eq!(b.command(STA, 7, reverse, 0), 0);
        assert_eq!(b.command(CLIENT, 3, reverse, 0), 2);
        assert_eq!(b.command(CLIENT, 22, reverse, 0), 0);
        assert_eq!(b.command(CLIENT, 22, reverse, 0), OFFLINE);
    }

    #[test]
    fn expired_export_never_transfers_to_the_next_method() {
        let mut b = Broker::new();
        let parent = lease(&mut b);
        let stale = b.command(CLIENT, 20, parent, 0);
        process(&mut b, parent);
        assert_eq!(b.send(STA, 15, parent, packet(4)), 0);
        assert_eq!(b.command(STA, 21, stale, parent), OFFLINE);
        let msg = b.peek(CLIENT, 16, parent, 4).unwrap();
        assert_eq!(b.consume(CLIENT, 16, parent, &msg), 0);
        let next = b.command(CLIENT, 20, parent, 0);
        process(&mut b, parent);
        assert_eq!(b.command(STA, 21, stale, parent), OFFLINE);
        assert_eq!(b.command(CLIENT, 22, stale, 0), 0);
        assert_eq!(b.command(CLIENT, 7, parent, 0), 0);
        assert_eq!(b.command(STA, 21, next, parent), OFFLINE);
        assert_eq!(b.command(CLIENT, 22, next, 0), 0);
        assert_eq!(b.command(STA, 5, parent, 0), 0);
        assert!(b.slots.is_empty());
    }

    #[test]
    fn reverse_discard_and_accept_race_has_one_winner() {
        use std::sync::{Barrier, Mutex};
        let mut b = Broker::new();
        let parent = lease(&mut b);
        let ticket = b.command(CLIENT, 20, parent, 0);
        process(&mut b, parent);
        let gate = Barrier::new(2);
        let broker = Mutex::new(b);
        std::thread::scope(|scope| {
            let accept = scope.spawn(|| {
                gate.wait();
                broker.lock().unwrap().command(STA, 21, ticket, parent)
            });
            gate.wait();
            let discard = broker.lock().unwrap().command(CLIENT, 22, ticket, 0);
            let accepted = accept.join().unwrap();
            assert!(matches!((accepted, discard), (0, 1) | (OFFLINE, 0)));
        });
    }

    #[test]
    fn reverse_process_teardown_and_export_quota() {
        for exit in [STA.pd, CLIENT.pd] {
            let mut b = Broker::new();
            let parent = lease(&mut b);
            let live = b.command(CLIENT, 20, parent, 0);
            let offered = b.command(CLIENT, 20, parent, 0);
            for _ in 2..64 {
                assert!(b.command(CLIENT, 20, parent, 0) < 0x80000000);
            }
            assert_eq!(b.command(CLIENT, 20, parent, 0), BUSY);
            process(&mut b, parent);
            assert_eq!(b.command(STA, 21, live, parent), 0);
            b.cleanup(exit);
            assert_eq!(b.command(STA, 21, offered, parent), OFFLINE);
            assert_eq!(b.send(STA, 13, live, packet(4)), OFFLINE);
            if exit == STA.pd {
                assert_eq!(b.command(CLIENT, 3, live, 0), 2);
                assert_eq!(b.command(CLIENT, 5, live, 0), 0);
                assert_eq!(b.command(CLIENT, 22, offered, 0), 0);
            } else {
                assert_eq!(b.command(CLIENT, 22, live, 0), OFFLINE);
                assert_eq!(b.command(STA, 3, parent, 0), 2);
            }
            b.cleanup(if exit == STA.pd { CLIENT.pd } else { STA.pd });
            assert!(b.slots.is_empty());
        }
    }

    #[test]
    fn only_client_can_check_dispatch_without_consuming_reply() {
        let mut b = Broker::new();
        let ticket = lease(&mut b);
        assert_eq!(b.command(CLIENT, 17, ticket, 0), OFFLINE);
        assert_eq!(b.send(CLIENT, 13, ticket, packet(8)), 0);
        assert_eq!(b.command(CLIENT, 17, ticket, 0), PENDING);
        let request = b.peek(STA, 14, ticket, 8).unwrap();
        assert_eq!(b.consume(STA, 14, ticket, &request), 0);
        assert_eq!(b.command(STA, 17, ticket, 0), OFFLINE);
        assert_eq!(b.command(CLIENT, 17, ticket, 0), 0);
        assert_eq!(b.send(STA, 15, ticket, packet(4)), 0);
        assert_eq!(b.command(CLIENT, 17, ticket, 0), 0);
        let reply = b.peek(CLIENT, 16, ticket, 4).unwrap();
        assert_eq!(b.consume(CLIENT, 16, ticket, &reply), 0);
        assert_eq!(b.command(CLIENT, 17, ticket, 0), OFFLINE);
    }

    #[test]
    fn bounded_single_call_and_retry_after_failed_copyout() {
        let mut b = Broker::new();
        let ticket = lease(&mut b);
        for bad in [
            packet(0),
            packet(MAX_PAYLOAD + 1),
            Arc::from(vec![2, 0, 0, 0, 1]),
        ] {
            assert_eq!(b.send(CLIENT, 13, ticket, bad), INVALID_ARG);
        }
        let call = packet(MAX_PAYLOAD);
        let reply = packet(7);
        assert_eq!(b.peek(STA, 14, ticket, 4), Err(PENDING));
        assert_eq!(b.send(CLIENT, 13, ticket, call.clone()), 0);
        assert_eq!(b.peek(STA, 14, ticket, 8), Err(TOO_SMALL));
        assert_ne!(b.send(STA, 15, ticket, reply.clone()), 0);
        let held = b.peek(STA, 14, ticket, MAX_PAYLOAD).unwrap();
        assert_eq!(held, call);
        assert_eq!(b.peek(STA, 14, ticket, MAX_PAYLOAD).unwrap(), held);
        assert_eq!(b.consume(STA, 14, ticket, &held), 0);
        assert_eq!(b.consume(STA, 14, ticket, &held), OFFLINE);
        assert_eq!(b.peek(CLIENT, 16, ticket, 8), Err(PENDING));
        assert_ne!(b.send(CLIENT, 13, ticket, call.clone()), 0);
        assert_eq!(b.send(STA, 15, ticket, reply.clone()), 0);
        assert_ne!(b.send(STA, 15, ticket, reply.clone()), 0);
        assert_ne!(b.send(CLIENT, 13, ticket, call.clone()), 0);
        let got = b.peek(CLIENT, 16, ticket, 7).unwrap();
        assert_eq!(got, reply);
        assert_eq!(b.consume(CLIENT, 16, ticket, &got), 0);
        assert_eq!(b.send(CLIENT, 13, ticket, packet(MAX_PAYLOAD)), 0);
        assert_eq!(b.consume(STA, 14, ticket, &held), OFFLINE);
    }

    #[test]
    fn exchange_requires_active_rot_lease_and_exact_sta_peers() {
        let mut b = Broker::new();
        let ticket = lease(&mut b);
        let other = b.publish(STA, [5; 16]);
        assert_eq!(b.send(CLIENT, 13, other, packet(4)), OFFLINE);
        let pending = b.item(STA, 9, vec![2, 0]);
        let waiting = b.item(CLIENT, 10, vec![2, 0]);
        assert_eq!(b.send(CLIENT, 13, waiting, packet(4)), OFFLINE);
        assert_eq!(b.command(STA, 12, pending, 0), waiting);
        assert_eq!(b.command(STA, 4, waiting, 0x80004002), 0);
        assert_eq!(b.send(CLIENT, 13, waiting, packet(4)), OFFLINE);
        for wrong in [
            STA,
            Peer { pd: 0, ..CLIENT },
            Peer { tid: 0, ..CLIENT },
            Peer { uid: 0, ..CLIENT },
            Peer { gid: 0, ..CLIENT },
        ] {
            assert_eq!(b.send(wrong, 13, ticket, packet(4)), OFFLINE);
            assert_eq!(b.peek(wrong, 16, ticket, 4), Err(OFFLINE));
        }
        assert_eq!(b.send(CLIENT, 13, ticket, packet(4)), 0);
        for wrong in [
            CLIENT,
            Peer { pd: 0, ..STA },
            Peer { tid: 0, ..STA },
            Peer { uid: 0, ..STA },
            Peer { gid: 0, ..STA },
        ] {
            assert_eq!(b.send(wrong, 15, ticket, packet(4)), OFFLINE);
            assert_eq!(b.peek(wrong, 14, ticket, 4), Err(OFFLINE));
        }
    }

    #[test]
    fn timed_out_lease_cannot_deliver_a_late_reply() {
        for exited in [false, true] {
            let mut b = Broker::new();
            let ticket = lease(&mut b);
            assert_eq!(b.send(CLIENT, 13, ticket, packet(4)), 0);
            let held = b.peek(STA, 14, ticket, 4).unwrap();
            assert_eq!(b.consume(STA, 14, ticket, &held), 0);
            if exited {
                b.cleanup(CLIENT.pd);
            } else {
                assert_eq!(b.command(CLIENT, 7, ticket, 0), 0);
            }
            let next = lease(&mut b);
            assert_ne!(next, ticket);
            assert_eq!(b.send(STA, 15, ticket, packet(4)), OFFLINE);
            assert_eq!(b.peek(CLIENT, 16, next, 4), Err(PENDING));
            assert_eq!(b.command(STA, 3, ticket, 0), 2);
            assert_eq!(b.command(STA, 5, ticket, 0), 0);
        }
    }

    #[test]
    fn server_exit_invalidates_requests_and_inflight_fetches() {
        for stage in 0..3 {
            let mut b = Broker::new();
            let ticket = lease(&mut b);
            assert_eq!(b.send(CLIENT, 13, ticket, packet(4)), 0);
            let held = b.peek(STA, 14, ticket, 4).unwrap();
            if stage > 0 {
                assert_eq!(b.consume(STA, 14, ticket, &held), 0);
            }
            if stage > 1 {
                assert_eq!(b.send(STA, 15, ticket, packet(8)), 0);
            }
            b.cleanup(STA.pd);
            assert!(b.slots.is_empty());
            assert_eq!(b.consume(STA, 14, ticket, &held), OFFLINE);
            assert_eq!(b.peek(CLIENT, 16, ticket, 8), Err(OFFLINE));
        }
    }
}
