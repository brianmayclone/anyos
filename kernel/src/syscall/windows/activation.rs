//! Single-use local COM activation. Only a CLSID, ticket and HRESULT cross
//! address spaces. The server STA owns both the factory and its instance.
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
struct Slot {
    cls: [u8; 16],
    ticket: u32,
    server: Peer,
    client: Option<Peer>,
    phase: Phase,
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
                s.phase = Phase::Dropped;
            }
            true
        });
    }
    fn publish(&mut self, p: Peer, cls: [u8; 16]) -> u32 {
        if self.seq == 0x7fff_ffff
            || self.slots.len() >= 256
            || self.slots.iter().filter(|s| s.server.pd == p.pd).count() >= 64
        {
            return BUSY;
        }
        self.seq += 1;
        self.slots.push(Slot {
            cls,
            ticket: self.seq,
            server: p,
            client: None,
            phase: Phase::Published,
        });
        self.seq
    }
    fn request(&mut self, p: Peer, cls: [u8; 16]) -> u32 {
        for s in &mut self.slots {
            if s.phase == Phase::Published
                && s.cls == cls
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
    fn command(&mut self, p: Peer, op: u32, ticket: u32, hr: u32) -> u32 {
        let Some(i) = self.slots.iter().position(|s| s.ticket == ticket) else {
            return OFFLINE;
        };
        let s = &mut self.slots[i];
        if p == s.server {
            match op {
                3 => {
                    return match s.phase {
                        Phase::Requested => {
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
