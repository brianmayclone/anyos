//! An in-memory L2 switch for AVM private LANs. No external interface,
//! physical packets, host sockets or connections across user namespaces.
//! The caller owns a different port for each NIC. Port numbers also select
//! a unique guest MAC and DHCP host number for the lifetime of the port.
extern crate alloc;
use alloc::{collections::VecDeque, sync::Arc, vec::Vec};

const MAX_PORTS: usize = 64;
const RX_DEPTH: usize = 32;
const MAX_FRAME: usize = 1518;
#[derive(Clone, Copy, PartialEq, Eq)]
struct Owner {
    tid: u32,
    uid: u16,
    namespace: u32,
}
struct Port {
    id: u8,
    owner: Owner,
    lan: u8,
    rx: VecDeque<Arc<Vec<u8>>>,
}
struct Switch(Vec<Port>);
impl Switch {
    fn open(&mut self, owner: Owner, lan: u32) -> Option<u8> {
        if !(1..=16).contains(&lan)
            || self.0.len() >= MAX_PORTS
            || self.0.iter().filter(|p| p.owner.tid == owner.tid).count() >= 4
        {
            return None;
        }
        let id = (2..=254).find(|id| self.0.iter().all(|p| p.id != *id))?;
        self.0.push(Port {
            id,
            owner,
            lan: lan as u8,
            rx: VecDeque::with_capacity(RX_DEPTH),
        });
        Some(id)
    }
    fn close(&mut self, owner: Owner, id: u32) -> bool {
        let Some(idx) = self
            .0
            .iter()
            .position(|p| p.owner == owner && u32::from(p.id) == id)
        else {
            return false;
        };
        self.0.swap_remove(idx);
        true
    }
    fn exit(&mut self, tid: u32) {
        self.0.retain(|p| p.owner.tid != tid)
    }
    fn send(&mut self, owner: Owner, id: u32, bytes: Arc<Vec<u8>>) -> Option<u32> {
        let lan = self
            .0
            .iter()
            .find(|p| p.owner == owner && u32::from(p.id) == id)?
            .lan;
        if !(14..=MAX_FRAME).contains(&bytes.len()) || bytes[6..12] != mac(lan, id as u8) {
            return None;
        }
        let multicast = bytes[0] & 1 != 0;
        for peer in &mut self.0 {
            if u32::from(peer.id) != id
                && peer.lan == lan
                && peer.owner.uid == owner.uid
                && peer.owner.namespace == owner.namespace
                && peer.rx.len() < RX_DEPTH
                && (multicast || bytes[..6] == mac(lan, peer.id))
            {
                peer.rx.push_back(bytes.clone());
            }
        }
        Some(bytes.len() as u32)
    }
    fn recv(&mut self, owner: Owner, id: u32) -> Option<Option<Arc<Vec<u8>>>> {
        let port = self
            .0
            .iter_mut()
            .find(|p| p.owner == owner && u32::from(p.id) == id)?;
        Some(port.rx.pop_front())
    }
}
fn mac(lan: u8, id: u8) -> [u8; 6] {
    [2, 0x41, 0x56, 0x4d, lan, id]
}

#[cfg(not(test))]
static SWITCH: crate::sync::spinlock::Spinlock<Switch> =
    crate::sync::spinlock::Spinlock::new(Switch(Vec::new()));

#[cfg(not(test))]
pub fn cleanup_for_thread(tid: u32) {
    SWITCH.lock().exit(tid);
}

#[cfg(not(test))]
pub fn syscall(op: u32, id: u32, ptr: u64, len: u64) -> u32 {
    use crate::{
        syscall::handlers::helpers::{copy_to_user_bytes, copy_user_bytes},
        task::scheduler,
    };
    let owner = Owner {
        tid: scheduler::current_tid(),
        uid: scheduler::current_thread_uid(),
        namespace: super::namespace::current().id(),
    };
    // User pointers are accessed only outside the switch lock.
    match op {
        0 => SWITCH
            .lock()
            .open(owner, id)
            .map(u32::from)
            .unwrap_or(u32::MAX),
        1 => {
            if SWITCH.lock().close(owner, id) {
                0
            } else {
                u32::MAX
            }
        }
        2 if (14..=MAX_FRAME as u64).contains(&len) => {
            let Some(frame) = copy_user_bytes(ptr, len as usize, MAX_FRAME) else {
                return u32::MAX;
            };
            let bytes = Arc::new(frame);
            SWITCH.lock().send(owner, id, bytes).unwrap_or(u32::MAX)
        }
        3 if len >= MAX_FRAME as u64 => {
            let frame = SWITCH.lock().recv(owner, id);
            match frame {
                Some(Some(f)) if copy_to_user_bytes(ptr, &f, f.len()) => f.len() as u32,
                Some(None) => 0,
                _ => u32::MAX,
            }
        }
        _ => u32::MAX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Owner = Owner {
        tid: 1,
        uid: 7,
        namespace: 0,
    };
    const B: Owner = Owner { tid: 2, ..A };
    fn frame(src: u8, dst: u8) -> Arc<Vec<u8>> {
        let mut f = vec![0; 60];
        f[..6].copy_from_slice(&if dst == 255 { [255; 6] } else { mac(1, dst) });
        f[6..12].copy_from_slice(&mac(1, src));
        Arc::new(f)
    }
    #[test]
    fn separate_nics_and_segments() {
        let mut s = Switch(Vec::new());
        assert_eq!(s.open(A, 0), None);
        assert_eq!(s.open(A, 17), None);
        for (i, (owner, lan)) in [
            (A, 1),
            (B, 1),
            (B, 1),
            (A, 2),
            (
                Owner {
                    tid: 3,
                    uid: 8,
                    ..A
                },
                1,
            ),
            (
                Owner {
                    tid: 4,
                    namespace: 3,
                    ..A
                },
                1,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(s.open(owner, lan), Some(2 + i as u8))
        }
        assert_eq!(s.send(A, 2, frame(2, 255)), Some(60));
        assert_eq!(s.send(A, 2, frame(2, 4)), Some(60));
        assert_eq!(
            s.0.iter().map(|p| p.rx.len()).collect::<Vec<_>>(),
            [0, 1, 2, 0, 0, 0]
        );
        assert!(s.recv(A, 3).is_none());
        assert!(s.recv(B, 3).unwrap().is_some());
        assert!(s.recv(B, 3).unwrap().is_none());
    }
    #[test]
    fn limits_spoofing_and_exit() {
        let mut s = Switch(Vec::new());
        for _ in 0..4 {
            s.open(A, 1).unwrap();
        }
        assert_eq!(s.open(A, 2), None);
        let id = s.open(B, 1).unwrap();
        assert_eq!(s.send(B, 2, frame(2, id)), None);
        assert_eq!(s.send(A, 2, frame(4, id)), None);
        assert!(!s.close(B, 2));
        for _ in 0..100 {
            s.send(A, 2, frame(2, id)).unwrap();
        }
        assert_eq!(s.0.last().unwrap().rx.len(), RX_DEPTH);
        assert!(s.close(B, id.into()));
        s.exit(A.tid);
        assert!(s.0.is_empty());
    }
}
