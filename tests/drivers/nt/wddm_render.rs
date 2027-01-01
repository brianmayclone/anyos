// SPDX-License-Identifier: MIT
//! D3DKMT calls for 3D against a card that only writes down what it is asked (#3105).
//! rustc --edition 2021 --test tests/drivers/nt/wddm_render.rs -o build/wddm_render && build/wddm_render
extern crate alloc;
#[path = "../../../drivers/nt/wddm/render.rs"]
mod render;
#[path = "../../../drivers/nt/wddm/facts.rs"]
mod facts;
#[path = "../../../drivers/nt/wddm/change.rs"]
mod change;
#[path = "../../../drivers/nt/wddm/ranges.rs"]
mod ranges;
#[path = "../../../drivers/nt/wddm/objects.rs"]
mod objects;
#[path = "../../../drivers/nt/wddm/sharing.rs"]
mod sharing;
#[path = "../../../drivers/nt/wddm/shares.rs"]
mod shares;
#[path = "../../../drivers/nt/wddm/user.rs"]
#[allow(dead_code)]
mod user;
use change::Change;
use render::{serve, Fence, Made, Render, Result, View, Work};
use sharing::{Names, Shared};
use std::sync::Arc;
use std::cell::{Cell, RefCell};
use user::{Op, Status, User, ACCESS_VIOLATION, CALLS, INVALID_PARAMETER, NOT_SUPPORTED, SUCCESS};

const BASE: u64 = 0x1000;
/// The structure is at BASE, lists of the program are from LIST on.
const LIST: u64 = 0x1800;
struct Memory(RefCell<Vec<u8>>, Cell<u64>);
use objects::How;
/// Waits are false, signals true and what the program wants of them.
fn how(signal: Option<How>) -> String {
    let Some(How { early, back }) = signal else { return "false".into() };
    format!("true{}{}", if early { " early" } else { "" }, if back { " back" } else { "" })
}
impl User for Memory {
    fn read(&self, at: u64, bytes: usize) -> Option<Vec<u8>> {
        let start = at.checked_sub(BASE)? as usize;
        self.0.borrow().get(start..start.checked_add(bytes)?).map(<[u8]>::to_vec)
    }
    fn write(&self, at: u64, data: &[u8]) -> bool {
        // From this address on nothing can be written.
        if at + data.len() as u64 > self.1.get() || self.read(at, data.len()).is_none() {
            return false;
        }
        let start = (at - BASE) as usize;
        self.0.borrow_mut()[start..start + data.len()].copy_from_slice(data);
        true
    }
}
impl Memory {
    fn number(&self, at: u64, bytes: usize) -> u64 {
        self.read(at, bytes).unwrap().iter().rev().fold(0, |sum, b| sum << 8 | *b as u64)
    }
}

#[derive(Default)]
struct Card(RefCell<Vec<String>>);
impl Card {
    fn note(&self, what: String) -> Result<()> {
        self.0.borrow_mut().push(what);
        Ok(())
    }
    fn heard(&self) -> Vec<String> {
        self.0.take()
    }
}
impl Render for Card {
    fn create_device(&self, adapter: u32) -> Result<u32> { self.note(format!("device {adapter}")).map(|_| 0x11) }
    fn destroy_device(&self, device: u32) -> Result<()> { self.note(format!("no device {device:x}")) }
    fn create_context(&self, device: u32, node: u32, private: &mut Vec<u8>) -> Result<u32> {
        self.note(format!("context {device} {node} {private:?}"))?;
        private.reverse();
        Ok(0x22)
    }
    fn destroy_context(&self, context: u32) -> Result<()> { self.note(format!("no context {context:x}")) }
    fn create_allocations(&self, device: u32, common: Vec<u8>, list: &mut [Made], resource: bool) -> Result<u32> {
        for (i, m) in list.iter_mut().enumerate() {
            let place = if m.memory == 0 { String::new() } else { format!(" at {:x}", m.memory) };
            self.note(format!("allocation {device} {common:?} {:?}{place}", m.private))?;
            m.handle = 0x30 + i as u32;
            m.private.iter_mut().for_each(|b| *b += 1);
        }
        Ok(if resource { 0x60 } else { 0 })
    }
    fn destroy_allocations(&self, device: u32, list: &[u32]) -> Result<()> { self.note(format!("no allocations {device} {list:x?}")) }
    fn destroy_resource(&self, device: u32, resource: u32) -> Result<()> { self.note(format!("no resource {device} {resource:x}")) }
    fn create_paging_queue(&self, device: u32) -> Result<(u32, Fence)> {
        self.note(format!("queue {device}")).map(|_| (0x40, Fence { handle: 0x41, seen: 0x7000_0000, address: 0 }))
    }
    fn destroy_paging_queue(&self, queue: u32) -> Result<()> { self.note(format!("no queue {queue:x}")) }
    fn paged(&self, _: u32) -> Result<u64> { Ok(0x99) }
    fn resident(&self, queue: u32, list: &[u32]) -> Result<()> { self.note(format!("resident {queue} {list:?}")) }
    fn evict(&self, device: u32, list: &[u32]) -> Result<()> { self.note(format!("evict {device} {list:?}")) }
    fn map(&self, queue: u32, v: View) -> Result<u64> {
        self.note(format!("map {queue} {} {:x}+{:x} at {:x} {:x}..{:x} {} {} {:x}", v.allocation, v.offset, v.bytes, v.at, v.low, v.high, v.write, v.execute, v.protection))?;
        Ok(0x5_0000_0000)
    }
    fn reserve(&self, owner: u32, v: View) -> Result<u64> { self.note(format!("reserve {owner} {:x}", v.bytes)).map(|_| 0x6_0000_0000) }
    fn free(&self, adapter: u32, at: u64, bytes: u64) -> Result<()> { self.note(format!("free {adapter} {at:x} {bytes:x}")) }
    fn submit(&self, contexts: &[u32], w: Work) -> Result<()> {
        self.note(format!("submit {contexts:?} {:x} {} {:?} {} {:?}", w.commands, w.bytes, w.private, w.idle, w.pictures))
    }
    fn create_fence(&self, device: u32, value: u64) -> Result<Fence> {
        self.note(format!("fence {device} {value:x}")).map(|_| Fence { handle: 0x51, seen: 0x7100_0000, address: 0x7_0000_0000 })
    }
    fn destroy_fence(&self, fence: u32) -> Result<()> { self.note(format!("no fence {fence:x}")) }
    fn signal(&self, device: u32, list: &[(u32, u64)], back: bool) -> Result<()> { self.note(format!("signal {device} {list:?}{}", if back { " back" } else { "" })) }
    fn times(&self, device: u32, list: &[(u32, u64)]) -> Result<Vec<u64>> {
        self.note(format!("times {device} {list:?}")).map(|_| vec![0x1_0000_0003, 4])
    }
    fn wait(&self, device: u32, list: &[(u32, u64)], any: bool, since: Vec<u64>) -> Result<()> {
        self.note(format!("wait {device} {list:?} {any}{}", if since.is_empty() { String::new() } else { format!(" since {since:?}") }))
    }
    fn queue(&self, context: u32, list: &[(u32, u64)], signal: Option<How>) -> Result<()> { self.note(format!("queue {context} {list:?} {}", how(signal))) }
    fn lock(&self, device: u32, allocation: u32) -> Result<u64> { self.note(format!("lock {device} {allocation}")).map(|_| 0x7200_0000) }
    fn unlock(&self, device: u32, allocation: u32) -> Result<()> { self.note(format!("unlock {device} {allocation}")) }
}

impl objects::Objects for Card {
    fn create_object(&self, device: u32, object: objects::Object) -> Result<u32> { self.note(format!("{object:?} {device}")).map(|_| 0x52) }
    fn destroy_object(&self, object: u32) -> Result<()> { self.note(format!("no object {object:x}")) }
    fn queue_objects(&self, context: u32, list: &[u32], value: Option<u64>, signal: Option<How>) -> Result<()> {
        self.note(format!("objects {context} {list:?} {value:?} {}", how(signal)))
    }
    fn create_event(&self, device: u32, event: u64) -> Result<u32> { self.note(format!("event {device} {event:x}")).map(|_| 0x53) }
    fn tell(&self, contexts: &[u32], event: u64) -> Result<()> { self.note(format!("tell {contexts:?} {event:x}")) }
}
impl ranges::Ranges for Card {
    fn set_aside(&self, queue: u32, v: View, zero: bool) -> Result<u64> {
        self.note(format!("aside {queue} {:x} at {:x} {zero} {:x}", v.bytes, v.at, v.protection)).map(|_| 0x5_0000_0000)
    }
    fn change(&self, device: u32, context: u32, turn: ranges::Turn, list: Vec<Change>) -> Result<()> {
        self.note(format!("change {device} {context} {turn:?}"))?;
        list.iter().try_for_each(|c| self.note(format!("{c:x?}")))
    }
    fn meet(&self, contexts: &[u32], list: &[(u32, u64)], h: How) -> Result<()> {
        self.note(format!("meet {contexts:?} {list:?}{}", how(Some(h)).trim_start_matches("true")))
    }
    // Numbers from 0x50 on are older ones.
    fn seen(&self, fence: u32) -> Result<bool> { Ok(fence < 0x50) }
}
impl sharing::Sharing for Card {
    fn share(&self, device: u32, resource: u32, what: Shared) -> Result<u32> {
        self.note(format!("share {device} {resource:x} {what:?}")).map(|_| 0x70)
    }
    // Name 0x71 has no private data at all.
    fn shared(&self, device: u32, name: u32) -> Result<Arc<Shared>> {
        self.note(format!("shared {device} {name:x}"))?;
        match name {
            0x70 => Ok(Arc::new(Shared { runtime: vec![1, 2, 3], common: vec![4], private: vec![vec![5, 6], vec![], vec![7]] })),
            0x71 => Ok(Arc::new(Shared { runtime: vec![], common: vec![], private: vec![vec![]] })),
            _ => Err(INVALID_PARAMETER),
        }
    }
    fn open_shared(&self, device: u32, name: u32) -> Result<(u32, Vec<u32>)> {
        self.note(format!("open {device} {name:x}"))?;
        Ok((0x61, if name == 0x70 { vec![0x33, 0x34, 0x35] } else { vec![0x36] }))
    }
}
impl facts::Facts for Card {
    fn state(&self, device: u32) -> Result<u32> { self.note(format!("state {device}")).map(|_| 1) }
    fn fault(&self, device: u32) -> Result<Option<facts::Fault>> {
        let fault = facts::Fault { draw: 0x1_0000_0005, stage: 6, slot: 8, flags: 9, address: 0x2_0000_1000 };
        Ok((device == 2).then_some(fault))
    }
    fn waiting_pictures(&self, device: u32, limit: Option<u32>) -> Result<u32> {
        self.note(format!("pictures {device} {limit:?}")).map(|_| 3)
    }
    fn memory(&self, adapter: u32, shared: bool) -> Result<[u64; 3]> {
        self.note(format!("memory {adapter} {shared}")).map(|_| [0x8_0000_0000, 0x1000, 0x77])
    }
    fn keep(&self, adapter: u32, shared: bool, bytes: u64) -> Result<()> { self.note(format!("keep {adapter} {shared} {bytes:x}")) }
    fn known(&self, device: u32, list: &[u32]) -> Result<()> { self.note(format!("known {device} {list:?}")) }
    fn known_context(&self, context: u32) -> Result<()> { self.note(format!("known context {context}")) }
}

/// Fields as (place in 64 bits, in 32 bits, bytes, value). `P` is a pointer.
const P: usize = 0;
type Field = (usize, usize, usize, u64);
struct Run {
    status: Status,
    heard: Vec<String>,
    memory: Memory,
}
fn run(op: Op, narrow: bool, fields: &[Field], lists: &[(u64, &[u8])], writable: u64) -> Run {
    let call = &CALLS[op as usize];
    let bytes = if narrow { call.narrow } else { call.wide } as usize;
    let mut all = vec![0; 0x2000];
    for &(wide, small, size, value) in fields {
        let at = if narrow { small } else { wide };
        let size = if size == P { if narrow { 4 } else { 8 } } else { size };
        assert!(at + size <= bytes, "{} has no field at {at}", call.name);
        all[at..at + size].copy_from_slice(&value.to_le_bytes()[..size]);
    }
    for (at, data) in lists {
        let at = (at - BASE) as usize;
        all[at..at + data.len()].copy_from_slice(data);
    }
    let memory = Memory(RefCell::new(all), Cell::new(writable));
    let (data, card) = (memory.read(BASE, bytes).unwrap(), Card::default());
    let status = serve(op, &data, BASE, narrow, &memory, &card);
    Run { status, heard: card.heard(), memory }
}
fn good(op: Op, narrow: bool, fields: &[Field], lists: &[(u64, &[u8])]) -> Run {
    let run = run(op, narrow, fields, lists, u64::MAX);
    assert_eq!(run.status, SUCCESS, "{op:?} {narrow}");
    run
}
fn words(list: &[u32]) -> Vec<u8> { list.iter().flat_map(|w| w.to_le_bytes()).collect() }
fn longs(list: &[u64]) -> Vec<u8> { list.iter().flat_map(|w| w.to_le_bytes()).collect() }

#[test]
fn devices_and_contexts() {
    for narrow in [false, true] {
        let at = |wide, small| BASE + if narrow { small } else { wide };
        let r = good(Op::CreateDevice, narrow, &[(0, 0, 4, 7)], &[]);
        assert_eq!((r.memory.number(at(12, 8), 4), &r.heard[..]), (0x11, &["device 7".to_string()][..]));
        assert_eq!(run(Op::CreateDevice, narrow, &[(8, 4, 4, 1)], &[], u64::MAX).status, NOT_SUPPORTED);
        // The program cannot take the handle, so the device goes again.
        let r = run(Op::CreateDevice, narrow, &[(0, 0, 4, 7)], &[], BASE);
        assert_eq!((r.status, &r.heard[1][..]), (ACCESS_VIOLATION, "no device 11"));

        let context: &[Field] = &[(0, 0, 4, 1), (4, 4, 4, 2), (16, 16, P, LIST), (24, 20, 4, 3)];
        let r = good(Op::CreateContextVirtual, narrow, context, &[(LIST, &[1, 2, 3])]);
        assert_eq!(r.heard, ["context 1 2 [1, 2, 3]"]);
        assert_eq!((r.memory.number(at(32, 28), 4), r.memory.read(LIST, 3).unwrap()), (0x22, vec![3, 2, 1]));
        let hardware = [context, &[(12, 12, 4, 16)]].concat();
        assert_eq!(run(Op::CreateContextVirtual, narrow, &hardware, &[], u64::MAX).status, NOT_SUPPORTED);
    }
}

#[test]
fn allocations() {
    for narrow in [false, true] {
        let (stride, data, size) = if narrow { (24, 8, 12) } else { (40, 16, 24) };
        let mut list = vec![0; 2 * stride];
        for i in 0..2 {
            list[i * stride + data..][..4].copy_from_slice(&(LIST as u32 + 0x200 + i as u32 * 16).to_le_bytes());
            list[i * stride + size] = 2;
        }
        let fields: &[Field] = &[(0, 0, 4, 1), (32, 20, P, LIST + 0x100), (40, 24, 4, 1), (44, 28, 4, 2), (48, 32, P, LIST), (56, 36, 4, 1)];
        let lists: &[(u64, &[u8])] = &[(LIST, &list), (LIST + 0x100, &[9]), (LIST + 0x200, &[1, 2]), (LIST + 0x210, &[3, 4])];
        let r = good(Op::CreateAllocation, narrow, fields, lists);
        assert_eq!(r.heard, ["allocation 1 [9] [1, 2]", "allocation 1 [9] [3, 4]"]);
        assert_eq!((r.memory.number(LIST, 4), r.memory.number(LIST + stride as u64, 4)), (0x30, 0x31));
        assert_eq!((r.memory.read(LIST + 0x200, 2), r.memory.read(LIST + 0x210, 2)), (Some(vec![2, 3]), Some(vec![4, 5])));
        assert_eq!(r.memory.number(BASE + 4, 4), 0x60);
        let r = good(Op::DestroyAllocation2, narrow, &[(0, 0, 4, 1), (4, 4, 4, 0x60)], &[]);
        assert_eq!(r.heard, ["no resource 1 60"]);
        // More allocations for a resource
        let more = [fields, &[(4, 4, 4, 0x60), (56, 36, 4, 0)]].concat();
        assert_eq!(run(Op::CreateAllocation, narrow, &more, lists, u64::MAX).status, NOT_SUPPORTED);
        // The second entry cannot be written.
        let r = run(Op::CreateAllocation, narrow, fields, lists, LIST + 0x202);
        assert_eq!((r.status, &r.heard[2][..]), (ACCESS_VIOLATION, "no allocations 1 [30, 31]"));
        // With a name for other devices, and only for D3DKMTShareObjects
        let shared = [fields, &[(16, 12, P, LIST + 0x300), (24, 16, 4, 2), (8, 8, 4, 0xff)]].concat();
        let lists_too = [lists, &[(LIST + 0x300, &[8, 8][..])]].concat();
        let r = good(Op::CreateAllocation, narrow, &[&shared[..], &[(56, 36, 4, 3)]].concat(), &lists_too);
        assert_eq!(r.heard[2], "share 1 60 Shared { runtime: [8, 8], common: [9], private: [[2, 3], [4, 5]] }");
        assert_eq!(r.memory.number(BASE + 8, 4), 0x70);
        let r = good(Op::CreateAllocation, narrow, &[&shared[..], &[(56, 36, 4, 0x43)]].concat(), &lists_too);
        assert_eq!((r.heard.len(), r.memory.number(BASE + 8, 4)), (2, 0));
        for (flags, want) in [(2, INVALID_PARAMETER), (0x41, INVALID_PARAMETER), (0x42, INVALID_PARAMETER), (0x13, NOT_SUPPORTED), (0x803, NOT_SUPPORTED)] {
            let r = run(Op::CreateAllocation, narrow, &[&shared[..], &[(56, 36, 4, flags)]].concat(), &lists_too, u64::MAX);
            assert_eq!((r.status, r.heard.len()), (want, 0), "{flags:x}");
        }
        // Memory that the program already has: whole pages, one allocation, nothing for others
        let place = if narrow { 4 } else { 8 };
        for (at, flags, count, want) in [
            (0x7000, 0, 1, SUCCESS), (0x7000, 32, 1, SUCCESS), (0x7008, 0, 1, INVALID_PARAMETER), (0, 32, 1, INVALID_PARAMETER),
            (0x7000, 1, 1, SUCCESS), (0x7000, 33, 1, SUCCESS), (0x7000, 3, 1, NOT_SUPPORTED), (0x7000, 0, 2, NOT_SUPPORTED), (0x7000, 1, 2, NOT_SUPPORTED),
        ] {
            let mut list = list.clone();
            list[place..][..4].copy_from_slice(&(at as u32).to_le_bytes());
            let own = [fields, &[(44, 28, 4, count), (56, 36, 4, flags)]].concat();
            let r = run(Op::CreateAllocation, narrow, &own, &[(LIST, &list), lists[1], lists[2], lists[3]], u64::MAX);
            assert_eq!(r.status, want, "{at:x} {flags} {count}");
            assert_eq!(r.heard, if want == SUCCESS { vec!["allocation 1 [9] [1, 2] at 7000"] } else { vec![] });
        }
        for count in [0, 1025, u32::MAX as u64] {
            let many = [fields, &[(44, 28, 4, count)]].concat();
            let r = run(Op::CreateAllocation, narrow, &many, lists, u64::MAX);
            assert_eq!((r.status, r.heard.len()), (INVALID_PARAMETER, 0));
        }
        let r = good(Op::DestroyAllocation2, narrow, &[(0, 0, 4, 1), (8, 8, P, LIST), (16, 12, 4, 2)], &[(LIST, &words(&[5, 6]))]);
        assert_eq!(r.heard, ["no allocations 1 [5, 6]"]);
    }
}

#[test]
fn addresses() {
    for narrow in [false, true] {
        let at = |wide, small| BASE + if narrow { small } else { wide };
        let r = good(Op::CreatePagingQueue, narrow, &[(0, 0, 4, 1)], &[]);
        assert_eq!((r.memory.number(BASE + 8, 4), r.memory.number(BASE + 12, 4), r.memory.number(BASE + 16, 4)), (0x40, 0x41, 0x7000_0000));
        let list = &[(0, 0, 4, 4), (4, 4, 4, 2), (8, 8, P, LIST)];
        let r = good(Op::MakeResident, narrow, list, &[(LIST, &words(&[5, 6]))]);
        assert_eq!((&r.heard[0][..], r.memory.number(at(32, 24), 8), r.memory.number(at(40, 32), 8)), ("resident 4 [5, 6]", 0x99, 0));
        assert_eq!(good(Op::Evict, narrow, list, &[(LIST, &words(&[5, 6]))]).heard, ["evict 4 [5, 6]"]);

        let map: &[Field] = &[(0, 0, 4, 4), (16, 16, 8, 0x1_0000), (24, 24, 8, 0x9_0000_0000), (32, 32, 4, 5), (40, 40, 8, 2), (48, 48, 8, 3), (56, 56, 8, 3), (64, 64, 8, 0x77)];
        let r = good(Op::MapGpuVirtualAddress, narrow, map, &[]);
        assert_eq!(r.heard, ["map 4 5 2000+3000 at 0 10000..900000000 true true 77"]);
        assert_eq!((r.memory.number(BASE + 88, 8), r.memory.number(BASE + 96, 8)), (0x5_0000_0000, 0x99));
        for (wrong, status) in [
            ((48, 48, 8, 1 << 52), INVALID_PARAMETER), ((40, 40, 8, u64::MAX), INVALID_PARAMETER), ((48, 48, 8, 0), INVALID_PARAMETER),
            ((16, 16, 8, 1), INVALID_PARAMETER), ((24, 24, 8, 1), INVALID_PARAMETER), ((56, 56, 8, 4), INVALID_PARAMETER), ((56, 56, 8, 16), NOT_SUPPORTED),
        ] {
            let r = run(Op::MapGpuVirtualAddress, narrow, &[map, &[wrong]].concat(), &[], u64::MAX);
            assert_eq!((r.status, r.heard.len()), (status, 0), "{wrong:?}");
        }
        let r = good(Op::ReserveGpuVirtualAddress, narrow, &[(0, 0, 4, 4), (32, 32, 8, 0x1_0000)], &[]);
        assert_eq!((&r.heard[0][..], r.memory.number(BASE + 56, 8)), ("reserve 4 10000", 0x6_0000_0000));
        let r = good(Op::FreeGpuVirtualAddress, narrow, &[(0, 0, 4, 4), (8, 8, 8, 0x1000), (16, 16, 8, 0x2000)], &[]);
        assert_eq!(r.heard, ["free 4 1000 2000"]);
        let wrap = [(8, 8, 8, u64::MAX - 0xfff), (16, 16, 8, 0x2000)];
        assert_eq!(run(Op::FreeGpuVirtualAddress, narrow, &wrap, &[], u64::MAX).status, INVALID_PARAMETER);
        let r = good(Op::Lock2, narrow, &[(0, 0, 4, 1), (4, 4, 4, 5)], &[]);
        assert_eq!((&r.heard[0][..], r.memory.number(at(16, 12), 4)), ("lock 1 5", 0x7200_0000));
        let r = run(Op::Lock2, narrow, &[(0, 0, 4, 1), (4, 4, 4, 5)], &[], BASE);
        assert_eq!((r.status, &r.heard[1][..]), (ACCESS_VIOLATION, "unlock 1 5"));
    }
}

#[test]
fn addresses_without_memory() {
    for narrow in [false, true] {
        let map: &[Field] = &[(0, 0, 4, 4), (8, 8, 8, 0x1_0000), (48, 48, 8, 2), (56, 56, 8, 8), (64, 64, 8, 0x1000_0001)];
        assert_eq!(good(Op::MapGpuVirtualAddress, narrow, map, &[]).heard, ["aside 4 2000 at 10000 false 10000001"]);
        let r = good(Op::MapGpuVirtualAddress, narrow, &[map, &[(56, 56, 8, 4)]].concat(), &[]);
        assert_eq!((&r.heard[0][..], r.memory.number(BASE + 88, 8), r.memory.number(BASE + 96, 8)), ("aside 4 2000 at 10000 true 10000001", 0x5_0000_0000, 0x99));
        // With the right to write, as a vendor's library asks for it on a real card
        assert_eq!(good(Op::MapGpuVirtualAddress, narrow, &[map, &[(56, 56, 8, 5)]].concat(), &[]).heard, ["aside 4 2000 at 10000 true 10000001"]);
        // Both at once, no access with a right, code, and with memory
        for wrong in [(56, 56, 8, 12), (56, 56, 8, 9), (56, 56, 8, 6), (32, 32, 4, 5)] {
            let r = run(Op::MapGpuVirtualAddress, narrow, &[map, &[wrong]].concat(), &[], u64::MAX);
            assert_eq!((r.status, r.heard.len()), (INVALID_PARAMETER, 0), "{wrong:?}");
        }
    }
}

#[test]
fn changes_of_addresses() {
    let entry = |kind: u64, rest: &[u64]| { let mut e = [&[kind][..], rest].concat(); e.resize(8, 0); longs(&e) };
    for narrow in [false, true] {
        let call: &[Field] = &[(0, 0, 4, 1), (4, 4, 4, 2), (8, 8, 4, 3), (12, 12, 4, 4), (16, 16, P, LIST), (40, 32, 8, 7)];
        let list = [
            entry(0, &[0x10000, 0x4000, 5, 0x1000, 0x2000, 0xbad, 0xbad]), entry(1, &[0x20000, 0x1000, 8]),
            entry(2, &[0x30000, 0x1000, 0x40000]), entry(3, &[0x50000, 0x1000, 6, 0, 0, 2, 0x77]),
        ].concat();
        let r = good(Op::UpdateGpuVirtualAddress, narrow, call, &[(LIST, &list)]);
        assert_eq!(r.heard, [
            "change 1 2 Turn { fence: 3, value: 7, wait: true }",
            "Map { at: 10000, bytes: 4000, allocation: 5, offset: 1000, size: 2000, write: true, execute: false, protection: 0 }",
            "Clear { at: 20000, bytes: 1000, zero: false }", "Copy { from: 30000, at: 40000, bytes: 1000 }",
            "Map { at: 50000, bytes: 1000, allocation: 6, offset: 0, size: 1000, write: false, execute: true, protection: 77 }",
        ]);
        for (protection, zero) in [(0, false), (4, true), (5, true), (8, false), (12, false), (0x1000_0001, false)] {
            let list = entry(1, &[0x20000, 0x1000, protection]);
            let r = good(Op::UpdateGpuVirtualAddress, narrow, &[call, &[(12, 12, 4, 1)]].concat(), &[(LIST, &list)]);
            assert_eq!(r.heard[1..], [format!("Clear {{ at: 20000, bytes: 1000, zero: {zero} }}")], "{protection:x}");
        }
        let r = good(Op::UpdateGpuVirtualAddress, narrow, &[call, &[(48, 40, 4, 1)]].concat(), &[(LIST, &list)]);
        assert_eq!(r.heard[0], "change 1 2 Turn { fence: 3, value: 7, wait: false }");
        for wrong in [(48, 40, 4, 2), (24, 20, 4, 1), (32, 24, 8, 1), (12, 12, 4, 0), (12, 12, 4, 1025)] {
            let r = run(Op::UpdateGpuVirtualAddress, narrow, &[call, &[wrong]].concat(), &[(LIST, &list)], u64::MAX);
            assert_eq!((r.status, r.heard.len()), (INVALID_PARAMETER, 0), "{wrong:?}");
        }
        for (wrong, status) in [
            (entry(0, &[0x10001, 0x1000, 5]), INVALID_PARAMETER), (entry(0, &[0x10000, 0, 5]), INVALID_PARAMETER),
            (entry(0, &[u64::MAX - 0xfff, 0x1000, 5]), INVALID_PARAMETER), (entry(0, &[0x10000, 0x1000, 5, 1]), INVALID_PARAMETER),
            (entry(0, &[0x10000, 0x3000, 5, 0, 0x2000]), INVALID_PARAMETER), (entry(0, &[0x10000, 0x1000, 5, 0, 0x2000]), INVALID_PARAMETER),
            (entry(1, &[0x10001, 0x1000, 0]), INVALID_PARAMETER), (entry(1, &[0x10000, 0, 0]), INVALID_PARAMETER),
            (entry(2, &[0x10000, 0x1000, 0x20001]), INVALID_PARAMETER), (entry(2, &[0x10000, 0x2000, u64::MAX - 0xfff]), INVALID_PARAMETER),
            (entry(3, &[0x10000, 0x1000, 5, 0, 0, 12]), NOT_SUPPORTED), (entry(3, &[0x10000, 0x1000, 5, 0, 0, 6]), NOT_SUPPORTED),
            (entry(4, &[0x10000, 0x1000, 5]), INVALID_PARAMETER),
        ] {
            let r = run(Op::UpdateGpuVirtualAddress, narrow, &[call, &[(12, 12, 4, 1)]].concat(), &[(LIST, &wrong)], u64::MAX);
            assert_eq!((r.status, r.heard.len()), (status, 0), "{wrong:?}");
        }
    }
}

#[test]
fn signals_in_line_of_a_context() {
    for narrow in [false, true] {
        let lists: &[(u64, &[u8])] = &[(LIST, &words(&[5, 6])), (LIST + 0x100, &words(&[2])), (LIST + 0x200, &longs(&[1, 9]))];
        let call: &[Field] = &[(0, 0, 4, 2), (8, 4, P, LIST), (20, 12, 4, 1), (24, 16, P, LIST + 0x100), (32, 24, P, LIST + 0x200)];
        let op = Op::SignalSynchronizationObjectFromGpu2;
        assert_eq!(good(op, narrow, call, lists).heard, [good(Op::SignalSynchronizationObjectFromGpu, narrow,
            &[(0, 0, 4, 2), (4, 4, 4, 2), (8, 8, P, LIST), (16, 16, P, LIST + 0x200)], lists).heard.concat()]);
        // Older ones have one value for all.
        let old: &[(u64, &[u8])] = &[(LIST, &words(&[0x50, 0x51])), lists[1]];
        assert_eq!(good(op, narrow, &[call, &[(32, 24, 8, 3)]].concat(), old).heard, ["objects 2 [80, 81] Some(3) true"]);
        let two: &[(u64, &[u8])] = &[lists[0], (LIST + 0x100, &words(&[2, 3])), lists[2]];
        let call2 = [call, &[(20, 12, 4, 2)]].concat();
        assert_eq!(good(op, narrow, &call2, two).heard, ["meet [2, 3] [(5, 1), (6, 9)]"]);
        let r = good(op, narrow, &[&call2[..], &[(32, 24, 8, 3)]].concat(), &[old[0], two[1]]);
        assert_eq!(r.heard, ["meet [2, 3] [(80, 3), (81, 3)]"]);
        for (flags, word) in [(1, " early"), (4, " back"), (5, " early back")] {
            let with = |call: &[Field]| [call, &[(16, 8, 4, flags)]].concat();
            assert_eq!(good(op, narrow, &with(call), lists).heard, [format!("queue 2 [(5, 1), (6, 9)] true{word}")]);
            assert_eq!(good(op, narrow, &with(&call2), two).heard, [format!("meet [2, 3] [(5, 1), (6, 9)]{word}")]);
            let one = [&with(call)[..], &[(32, 24, 8, 3)]].concat();
            assert_eq!(good(op, narrow, &one, old).heard, [format!("objects 2 [80, 81] Some(3) true{word}")]);
        }
        let mixed: &[(u64, &[u8])] = &[(LIST, &words(&[5, 0x51])), lists[1], lists[2]];
        assert_eq!(run(op, narrow, call, mixed, u64::MAX).status, INVALID_PARAMETER);
        for (wrong, status) in [
            ((16, 8, 4, 8), NOT_SUPPORTED), ((16, 8, 4, 1 << 31), NOT_SUPPORTED), ((20, 12, 4, 65), INVALID_PARAMETER),
            ((20, 12, 4, 0), INVALID_PARAMETER), ((0, 0, 4, 0), INVALID_PARAMETER), ((0, 0, 4, u32::MAX as u64), INVALID_PARAMETER),
        ] {
            let r = run(op, narrow, &[call, &[wrong]].concat(), lists, u64::MAX);
            assert_eq!((r.status, r.heard.len()), (status, 0), "{wrong:?}");
        }
    }
}

#[test]
fn work_and_fences() {
    for narrow in [false, true] {
        let submit: &[Field] = &[(0, 0, 8, 0x5_0000_0000), (8, 8, 4, 64), (24, 24, 4, 1), (28, 28, 4, 2), (288, 284, P, LIST), (296, 288, 4, 2)];
        assert_eq!(good(Op::SubmitCommand, narrow, submit, &[(LIST, &[7, 8])]).heard, ["submit [2] 500000000 64 [7, 8] false []"]);
        let more: &[Field] = &[(24, 24, 4, 2), (32, 32, 4, 9), (12, 12, 4, 1), (300, 292, 4, 2), (304, 296, 4, 5), (308, 300, 4, 6)];
        let r = good(Op::SubmitCommand, narrow, &[submit, more].concat(), &[(LIST, &[7, 8])]);
        assert_eq!(r.heard, ["submit [2, 9] 500000000 64 [7, 8] true [5, 6]"]);
        // The last place of both lists
        let most: &[Field] = &[(24, 24, 4, 64), (280, 280, 4, 9), (300, 292, 4, 16), (364, 356, 4, 6)];
        let r = good(Op::SubmitCommand, narrow, &[submit, most].concat(), &[(LIST, &[7, 8])]);
        assert!(r.heard[0].contains(", 9] 5") && r.heard[0].ends_with(", 6]"), "{:?}", r.heard);
        for (wrong, status) in [
            ((12, 12, 4, 2), NOT_SUPPORTED), ((12, 12, 4, 5), NOT_SUPPORTED), ((12, 12, 4, 8), NOT_SUPPORTED), ((368, 360, 4, 1), NOT_SUPPORTED),
            ((24, 24, 4, 0), INVALID_PARAMETER), ((24, 24, 4, 65), INVALID_PARAMETER), ((24, 24, 4, u32::MAX as u64), INVALID_PARAMETER),
            ((300, 292, 4, 17), INVALID_PARAMETER),
        ] {
            let r = run(Op::SubmitCommand, narrow, &[submit, &[wrong]].concat(), &[], u64::MAX);
            assert_eq!((r.status, r.heard.len()), (status, 0), "{wrong:?}");
        }
        let fence: &[Field] = &[(0, 0, 4, 1), (8, 8, 4, 5), (16, 16, 8, 0x1_2345_6789)];
        let r = good(Op::CreateSynchronizationObject2, narrow, fence, &[]);
        assert_eq!(r.heard, ["fence 1 123456789"]);
        let seen = [24, 32, 88].map(|at| r.memory.number(BASE + at, if at == 32 { 8 } else { 4 }));
        assert_eq!(seen, [0x7100_0000, 0x7_0000_0000, 0x51]);
        for wrong in [(8, 8, 4, 6), (12, 12, 4, 1)] {
            let r = run(Op::CreateSynchronizationObject2, narrow, &[fence, &[wrong]].concat(), &[], u64::MAX);
            assert_eq!((r.status, r.heard.len()), (NOT_SUPPORTED, 0));
        }
        let lists: &[(u64, &[u8])] = &[(LIST, &words(&[5, 6])), (LIST + 0x100, &longs(&[1, u64::MAX]))];
        let list: &[Field] = &[(0, 0, 4, 1), (4, 4, 4, 2), (8, 8, P, LIST), (16, 12, P, LIST + 0x100)];
        let both = "[(5, 1), (6, 18446744073709551615)]";
        assert_eq!(good(Op::SignalSynchronizationObjectFromCpu, narrow, list, lists).heard, [format!("signal 1 {both}")]);
        assert_eq!(good(Op::WaitForSynchronizationObjectFromCpu, narrow, list, lists).heard, [format!("wait 1 {both} false")]);
        let any = [list, &[(32, 20, 4, 1)]].concat();
        assert_eq!(good(Op::WaitForSynchronizationObjectFromCpu, narrow, &any, lists).heard, [format!("wait 1 {both} true")]);
        // Our library: first how often they went back, then the wait with these numbers
        let look = good(Op::WaitForSynchronizationObjectFromCpu, narrow, &[list, &[(32, 20, 4, 1 << 30)]].concat(), lists);
        assert_eq!((look.memory.number(LIST + 0x100, 8), look.memory.number(LIST + 0x108, 8)), (0x1_0000_0003, 4));
        assert_eq!(look.heard, [format!("times 1 {both}")]);
        let two = [lists[1].1, &longs(&[0x1_0000_0003, 4])[..]].concat();
        let since = good(Op::WaitForSynchronizationObjectFromCpu, narrow, &[list, &[(32, 20, 4, 1 << 31 | 1)]].concat(), &[lists[0], (LIST + 0x100, &two)]);
        assert_eq!(since.heard, [format!("wait 1 {both} true since [4294967299, 4]")]);
        let event = [list, &[(24, 16, P, 0x44)]].concat();
        assert_eq!(run(Op::WaitForSynchronizationObjectFromCpu, narrow, &event, lists, u64::MAX).status, NOT_SUPPORTED);
        let card: &[Field] = &[(0, 0, 4, 2), (4, 4, 4, 2), (8, 8, P, LIST), (16, 16, P, LIST + 0x100)];
        assert_eq!(good(Op::SignalSynchronizationObjectFromGpu, narrow, card, lists).heard, [format!("queue 2 {both} true")]);
        assert_eq!(good(Op::WaitForSynchronizationObjectFromGpu, narrow, card, lists).heard, [format!("queue 2 {both} false")]);
        // A list outside the memory of the program
        let outside = [card, &[(8, 8, P, 0x10)]].concat();
        assert_eq!(run(Op::SignalSynchronizationObjectFromGpu, narrow, &outside, lists, u64::MAX).status, ACCESS_VIOLATION);
    }
}

#[test]
fn events() {
    const EVENT: u64 = 0x5200_4004;
    for narrow in [false, true] {
        let made: &[Field] = &[(0, 0, 4, 1), (8, 8, 4, 4), (16, 16, P, EVENT)];
        let r = good(Op::CreateSynchronizationObject2, narrow, made, &[]);
        assert_eq!((r.memory.number(BASE + 88, 4), &r.heard[..]), (0x53, &["event 1 52004004".to_string()][..]));
        // The first form has no place for it.
        let r = run(Op::CreateSynchronizationObject, narrow, &[(0, 0, 4, 1), (4, 4, 4, 4), (8, 8, P, EVENT)], &[], u64::MAX);
        assert_eq!((r.status, r.heard.len()), (NOT_SUPPORTED, 0));
        // The program cannot take the handle, so it goes again.
        let r = run(Op::CreateSynchronizationObject2, narrow, made, &[], BASE);
        assert_eq!((r.status, &r.heard[1][..]), (ACCESS_VIOLATION, "no object 53"));

        let second: &[Field] = &[(0, 0, 4, 2), (136, 136, 4, 2), (400, 400, P, EVENT)];
        assert_eq!(good(Op::SignalSynchronizationObject2, narrow, second, &[]).heard, ["tell [2] 52004004"]);
        let more = [second, &[(140, 140, 4, 2), (144, 144, 4, 3), (148, 148, 4, 9)]].concat();
        assert_eq!(good(Op::SignalSynchronizationObject2, narrow, &more, &[]).heard, ["tell [2, 3, 9] 52004004"]);
        // Objects for more contexts than one
        let objects = [(0, 0, 4, 2), (4, 4, 4, 1), (8, 8, 4, 0x50), (140, 140, 4, 1), (144, 144, 4, 3), (400, 400, 8, 6)];
        assert_eq!(good(Op::SignalSynchronizationObject2, narrow, &objects, &[]).heard, ["meet [2, 3] [(80, 6)]"]);
        let lists: &[(u64, &[u8])] = &[(LIST, &words(&[2, 3]))];
        let gpu: &[Field] = &[(16, 8, 4, 2), (20, 12, 4, 2), (24, 16, P, LIST), (32, 24, P, EVENT)];
        assert_eq!(good(Op::SignalSynchronizationObjectFromGpu2, narrow, gpu, lists).heard, ["tell [2, 3] 52004004"]);
        for (op, call, wrong, status) in [
            (Op::SignalSynchronizationObject2, second, (4, 4, 4, 1), INVALID_PARAMETER),
            (Op::SignalSynchronizationObject2, second, (140, 140, 4, 65), INVALID_PARAMETER),
            (Op::SignalSynchronizationObject2, second, (136, 136, 4, 3), NOT_SUPPORTED),
            (Op::SignalSynchronizationObjectFromGpu2, gpu, (0, 0, 4, 1), INVALID_PARAMETER),
            (Op::SignalSynchronizationObjectFromGpu2, gpu, (20, 12, 4, 0), INVALID_PARAMETER),
            (Op::SignalSynchronizationObjectFromGpu2, gpu, (16, 8, 4, 6), NOT_SUPPORTED),
        ] {
            let r = run(op, narrow, &[call, &[wrong]].concat(), lists, u64::MAX);
            assert_eq!((r.status, r.heard.len()), (status, 0), "{wrong:?}");
        }
    }
}

#[test]
fn older_objects() {
    for narrow in [false, true] {
        for (kind, a, b, heard) in [
            (1, 0, 0, "Mutex { owned: false } 1"), (1, 1, 0, "Mutex { owned: true } 1"),
            (2, 5, 3, "Semaphore { most: 5, free: 3 } 1"),
        ] {
            let first: &[Field] = &[(0, 0, 4, 1), (4, 4, 4, kind), (8, 8, 4, a), (12, 12, 4, b)];
            let r = good(Op::CreateSynchronizationObject, narrow, first, &[]);
            assert_eq!((r.memory.number(BASE + 72, 4), &r.heard[..]), (0x52, &[heard.to_string()][..]));
            let second: &[Field] = &[(0, 0, 4, 1), (8, 8, 4, kind), (16, 16, 4, a), (20, 20, 4, b)];
            let r = good(Op::CreateSynchronizationObject2, narrow, second, &[]);
            assert_eq!((r.memory.number(BASE + 88, 4), &r.heard[..]), (0x52, &[heard.to_string()][..]));
        }
        let fence: &[Field] = &[(0, 0, 4, 1), (8, 8, 4, 3), (16, 16, 8, 0x1_2345_6789)];
        assert_eq!(good(Op::CreateSynchronizationObject2, narrow, fence, &[]).heard, ["Fence { value: 4886718345 } 1"]);
        // No fence and no unknown kind in the first form, no empty semaphore, and no more than it holds
        for (wrong, status) in [([3, 0, 0], NOT_SUPPORTED), ([0, 0, 0], NOT_SUPPORTED), ([6, 0, 0], NOT_SUPPORTED),
            ([2, 0, 0], INVALID_PARAMETER), ([2, 3, 4], INVALID_PARAMETER)] {
            let [kind, a, b] = wrong;
            let r = run(Op::CreateSynchronizationObject, narrow, &[(4, 4, 4, kind), (8, 8, 4, a), (12, 12, 4, b)], &[], u64::MAX);
            assert_eq!((r.status, r.heard.len()), (status, 0), "{wrong:?}");
        }
        // The program cannot take the handle, so it goes again.
        let r = run(Op::CreateSynchronizationObject, narrow, &[(0, 0, 4, 1), (4, 4, 4, 1)], &[], BASE);
        assert_eq!((r.status, &r.heard[1][..]), (ACCESS_VIOLATION, "no object 52"));
        assert_eq!(good(Op::DestroySynchronizationObject, narrow, &[(0, 0, 4, 5)], &[]).heard, ["no object 5"]);

        let two: &[Field] = &[(0, 0, 4, 2), (4, 4, 4, 2), (8, 8, 4, 5), (12, 12, 4, 6)];
        assert_eq!(good(Op::WaitForSynchronizationObject, narrow, two, &[]).heard, ["objects 2 [5, 6] None false"]);
        assert_eq!(good(Op::SignalSynchronizationObject, narrow, two, &[]).heard, ["objects 2 [5, 6] None true"]);
        let wait = [two, &[(136, 136, 8, 0x1_0000_0007)]].concat();
        assert_eq!(good(Op::WaitForSynchronizationObject2, narrow, &wait, &[]).heard, ["objects 2 [5, 6] Some(4294967303) false"]);
        let signal = [two, &[(400, 400, 8, 9)]].concat();
        assert_eq!(good(Op::SignalSynchronizationObject2, narrow, &signal, &[]).heard, ["objects 2 [5, 6] Some(9) true"]);
        for (flags, word) in [(1, " early"), (4, " back")] {
            let with = |call: &[Field]| [call, &[(136, 136, 4, flags)]].concat();
            assert_eq!(good(Op::SignalSynchronizationObject, narrow, &with(two), &[]).heard, [format!("objects 2 [5, 6] None true{word}")]);
            assert_eq!(good(Op::SignalSynchronizationObject2, narrow, &with(&signal), &[]).heard, [format!("objects 2 [5, 6] Some(9) true{word}")]);
        }
        for (op, wrong, status) in [
            (Op::WaitForSynchronizationObject, (4, 4, 4, 0), INVALID_PARAMETER),
            (Op::WaitForSynchronizationObject, (4, 4, 4, 33), INVALID_PARAMETER),
            (Op::SignalSynchronizationObject, (136, 136, 4, 8), NOT_SUPPORTED),
            (Op::SignalSynchronizationObject2, (136, 136, 4, 8), NOT_SUPPORTED),
        ] {
            let r = run(op, narrow, &[two, &[wrong]].concat(), &[], u64::MAX);
            assert_eq!((r.status, r.heard.len()), (status, 0), "{op:?} {wrong:?}");
        }
    }
}

#[test]
fn facts_and_hints() {
    for narrow in [false, true] {
        let state = good(Op::GetDeviceState, narrow, &[(0, 0, 4, 1), (4, 4, 4, 1)], &[]);
        assert_eq!((state.memory.number(BASE + 8, 4), state.heard), (1, vec!["state 1".into()]));
        let ask = |device: u64, kind: u64, screen: u64| {
            let r = run(Op::GetDeviceState, narrow, &[(0, 0, 4, device), (4, 4, 4, kind), (8, 8, 4, screen), (12, 12, 4, 0xaaaa_aaaa), (48, 48, 8, u64::MAX)], &[], u64::MAX);
            (r.status, [8, 16, 24, 32, 40, 48].map(|at| r.memory.number(BASE + at, 8)))
        };
        // Pictures: none yet. What is behind the answer stays.
        assert_eq!(ask(1, 2, 1), (SUCCESS, [0xaaaa_aaaa_0000_0001, 0, 0, 0, 0, u64::MAX]));
        assert_eq!(ask(1, 4, 15), (SUCCESS, [0xaaaa_aaaa_0000_000f, 0, 0, 0, 0, 0]));
        assert_eq!(ask(1, 6, 0), (SUCCESS, [0xaaaa_aa00_0000_0000, 0, 0, 0, 0, u64::MAX]));
        for kind in [2, 4, 6] {
            assert_eq!(ask(1, kind, 16).0, INVALID_PARAMETER);
        }
        // Without and with a wrong address
        assert_eq!(ask(1, 5, 0), (SUCCESS, [u64::MAX, 0xffff_ffff_0000_0000, 0, 0, 0, u64::MAX]));
        assert_eq!(ask(2, 5, 0), (SUCCESS, [0x1_0000_0005, 0x8_0000_0006, 9, 0x2_0000_1000, 0, u64::MAX]));
        assert_eq!((ask(1, 0, 0).0, ask(1, 7, 0).0), (NOT_SUPPORTED, NOT_SUPPORTED));
        let set = good(Op::SetQueuedLimit, narrow, &[(0, 0, 4, 1), (4, 4, 4, 1), (8, 8, 4, 2)], &[]);
        assert_eq!(set.heard, ["pictures 1 Some(2)"]);
        let get = good(Op::SetQueuedLimit, narrow, &[(0, 0, 4, 1), (4, 4, 4, 2)], &[]);
        assert_eq!((get.memory.number(BASE + 8, 4), get.heard), (3, vec!["pictures 1 None".into()]));
        let trim: &[Field] = &[(8, 8, 4, 9), (16, 12, P, 0x1234)];
        let r = good(Op::RegisterTrimNotification, narrow, trim, &[]);
        let (at, size) = if narrow { (20, 4) } else { (32, 8) };
        assert_eq!((r.memory.number(BASE + at, size), r.heard), (9, vec!["known 9 []".into()]));
        assert_eq!(run(Op::RegisterTrimNotification, narrow, &trim[..1], &[], u64::MAX).status, INVALID_PARAMETER);
        good(Op::UnregisterTrimNotification, narrow, &[(0, 0, P, 9)], &[]);
        let ask: &[Field] = &[(8, 4, 4, 7), (12, 8, 4, 1)];
        let r = good(Op::QueryVideoMemoryInfo, narrow, ask, &[]);
        let all: Vec<u64> = (0..4).map(|i| r.memory.number(BASE + 16 + i * 8, 8)).collect();
        assert_eq!((all, r.heard), (vec![0x8_0000_0000, 0x1000, 0x77, 0x4_0000_0000], vec!["memory 7 true".into()]));
        let other = [ask, &[(0, 0, P, 4)]].concat();
        assert_eq!(run(Op::QueryVideoMemoryInfo, narrow, &other, &[], u64::MAX).status, NOT_SUPPORTED);
        let itself = [ask, &[(0, 0, P, if narrow { u32::MAX.into() } else { u64::MAX })]].concat();
        assert_eq!(good(Op::QueryVideoMemoryInfo, narrow, &itself, &[]).heard, ["memory 7 true"]);
        let wish = |n| [ask, &[(16, 16, 8, n)]].concat();
        let heard = good(Op::ChangeVideoMemoryReservation, narrow, &wish(0x4_0000_0000), &[]).heard;
        assert_eq!(heard, ["memory 7 true", "keep 7 true 400000000"]);
        assert_eq!(run(Op::ChangeVideoMemoryReservation, narrow, &wish(0x4_0000_0001), &[], u64::MAX).status, INVALID_PARAMETER);
        assert_eq!(good(Op::InvalidateCache, narrow, &[(0, 0, 4, 1), (4, 4, 4, 5)], &[]).heard, ["known 1 [5]"]);
        let list: &[Field] = &[(0, 0, 4, 1), (8, 8, P, LIST), (16, 12, 4, 2)];
        assert_eq!(good(Op::SetAllocationPriority, narrow, list, &[(LIST, &words(&[5, 6]))]).heard, ["known 1 [5, 6]"]);
        assert_eq!(good(Op::SetContextSchedulingPriority, narrow, &[(0, 0, 4, 2)], &[]).heard, ["known context 2"]);
        for (op, highest) in [(Op::SetContextSchedulingPriority, 31), (Op::SetContextInProcessSchedulingPriority, 7)] {
            for (wish, status) in [(1, SUCCESS), (-7, SUCCESS), (highest, SUCCESS), (-8, INVALID_PARAMETER), (highest + 1, INVALID_PARAMETER)] {
                let r = run(op, narrow, &[(0, 0, 4, 2), (4, 4, 4, u64::from(wish as u32))], &[], u64::MAX);
                assert_eq!((r.status, r.heard.len()), (status, usize::from(status == SUCCESS)), "{op:?} {wish}");
            }
        }
    }
}

#[test]
fn others_are_refused() {
    for op in [Op::CreateHwQueue, Op::Present, Op::Lock, Op::OpenResourceFromNtHandle] {
        let r = run(op, false, &[], &[], u64::MAX);
        assert_eq!((r.status, r.heard.len()), (NOT_SUPPORTED, 0));
    }
}

#[test]
fn a_program_only_lends_a_part_of_the_memory() {
    let mut s = shares::Shares::new();
    assert!(s.take(1, 60, 100) && !s.take(1, 41, 100) && s.take(1, 40, 100), "all calls of a program together");
    assert!(s.take(2, 100, 100) && !s.take(3, 101, 100), "each has its own");
    s.give_back(1, 30);
    assert!(!s.take(1, 31, 100) && s.take(1, 30, 100) && !s.take(1, usize::MAX, 100));
    s.give_back(1, 100);
    s.give_back(1, 5);
    assert!(s.take(1, 100, 100), "what is done with counts no more");
}

#[test]
fn resources_of_other_devices() {
    for narrow in [false, true] {
        let to = LIST + 0x100;
        let ask: &[Field] = &[(0, 0, 4, 1), (4, 4, 4, 0x70)];
        let sizes = |r: &Run| { let at = BASE + if narrow { 12 } else { 16 }; [0, 4, 8, 12].map(|i| r.memory.number(at + i, 4)) };
        assert_eq!(sizes(&good(Op::QueryResourceInfo, narrow, ask, &[])), [3, 3, 1, 3]);
        let copy = [ask, &[(8, 8, P, to), (16, 12, 4, 9)]].concat();
        let r = good(Op::QueryResourceInfo, narrow, &copy, &[(to, &[0xee; 5])]);
        assert_eq!((sizes(&r), r.memory.read(to, 5)), ([3, 3, 1, 3], Some(vec![1, 2, 3, 0xee, 0xee])));
        let short = [&copy[..], &[(16, 12, 4, 2)]].concat();
        assert_eq!(run(Op::QueryResourceInfo, narrow, &short, &[], u64::MAX).status, INVALID_PARAMETER);

        let all: &[Field] = &[
            (0, 0, 4, 1), (4, 4, 4, 0x70), (8, 8, 4, 3), (16, 12, P, LIST), (24, 16, P, to), (32, 20, 4, 3),
            (40, 24, P, to + 0x10), (48, 28, 4, 1), (56, 32, P, to + 0x20), (64, 36, 4, 8),
        ];
        let r = good(Op::OpenResource, narrow, all, &[(to + 0x20, &[0xee; 4])]);
        assert_eq!(r.heard, ["shared 1 70", "open 1 70"]);
        assert_eq!([(to, 3), (to + 0x10, 1), (to + 0x20, 4)].map(|(at, n)| r.memory.read(at, n).unwrap()), [vec![1, 2, 3], vec![4], vec![5, 6, 7, 0xee]]);
        let (stride, size) = if narrow { (12, 4) } else { (24, 8) };
        let info = |i: u64| [0, 1, 2].map(|f| r.memory.number(LIST + i * stride + f * size, size as usize));
        assert_eq!([0, 1, 2].map(info), [[0x33, to + 0x20, 2], [0x34, 0, 0], [0x35, to + 0x22, 1]]);
        let end = BASE + if narrow { 36 } else { 64 };
        assert_eq!((r.memory.number(end, 4), r.memory.number(end + 4, 4)), (3, 0x61));
        // Nothing is opened if something does not fit.
        for wrong in [(8, 8, 4, 2), (8, 8, 4, 4), (16, 12, P, 0), (32, 20, 4, 2), (40, 24, P, 0), (48, 28, 4, 0), (56, 32, P, 0), (64, 36, 4, 2), (4, 4, 4, 0x72)] {
            let r = run(Op::OpenResource, narrow, &[all, &[wrong]].concat(), &[], u64::MAX);
            assert_eq!((r.status, r.heard.len()), (INVALID_PARAMETER, 1), "{wrong:?}");
        }
        // The last part cannot be written, so the handles go again.
        let r = run(Op::OpenResource, narrow, all, &[], to + 0x22);
        assert_eq!((r.status, &r.heard[2][..]), (ACCESS_VIOLATION, "no resource 1 61"));
        let bare: &[Field] = &[(0, 0, 4, 1), (4, 4, 4, 0x71), (8, 8, 4, 1), (16, 12, P, LIST)];
        assert_eq!(good(Op::OpenResource, narrow, bare, &[]).memory.number(LIST, 4), 0x36);
    }
}

#[test]
fn names_of_resources() {
    let what = |bytes: usize| Shared { runtime: vec![0; bytes], common: vec![], private: vec![] };
    let (a, b, card, other) = (1, 2, [1, 0], [2, 0]);
    let mut n = Names::new();
    assert!(n.add(0x70, a, card, what(1), &[5, 6]));
    assert!(n.has(0x70) && !n.has(0x71));
    assert_eq!(n.get(0x70, a, card).unwrap().1, [5, 6]);
    assert!(n.get(0x70, b, card).is_none() && n.get(0x70, a, other).is_none(), "not for others");
    n.opened(0x70);
    // The same numbers of others, and of nobody, are not held back.
    assert!(n.release(b, card, 5) && n.release(a, other, 5) && n.release(a, card, 9));
    assert!(!n.release(a, card, 5), "the other device still has it");
    assert!(n.get(0x70, a, card).is_some());
    assert!(n.release(a, card, 5));
    assert!(n.get(0x70, a, card).is_none(), "a part of it has gone");
    assert!(!n.release(a, card, 6) && n.release(a, card, 6) && !n.has(0x70));

    // A limit for each program, which comes back
    assert!(n.add(1, a, card, what(3 << 20), &[1]) && !n.add(2, a, card, what(2 << 20), &[2]));
    assert!(n.add(2, b, card, what(2 << 20), &[2]) && n.add(3, a, other, what(1 << 20), &[3]));
    n.end(a, Some(card));
    assert!(!n.has(1) && n.has(2) && n.has(3));
    n.end(a, None);
    assert!(!n.has(3) && n.has(2));
}
