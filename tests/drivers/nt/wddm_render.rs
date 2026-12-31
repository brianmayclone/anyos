// SPDX-License-Identifier: MIT
//! D3DKMT calls for 3D against a card that only writes down what it is asked (#3105).
//! rustc --edition 2021 --test tests/drivers/nt/wddm_render.rs -o build/wddm_render && build/wddm_render
extern crate alloc;
#[path = "../../../drivers/nt/wddm/render.rs"]
mod render;
#[path = "../../../drivers/nt/wddm/shares.rs"]
mod shares;
#[path = "../../../drivers/nt/wddm/user.rs"]
#[allow(dead_code)]
mod user;
use render::{serve, Fence, Made, Render, Result, View};
use std::cell::{Cell, RefCell};
use user::{Op, Status, User, ACCESS_VIOLATION, CALLS, INVALID_PARAMETER, NOT_SUPPORTED, SUCCESS};

const BASE: u64 = 0x1000;
/// The structure is at BASE, lists of the program are from LIST on.
const LIST: u64 = 0x1800;
struct Memory(RefCell<Vec<u8>>, Cell<u64>);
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
    fn submit(&self, context: u32, commands: u64, bytes: u32, private: Vec<u8>) -> Result<()> {
        self.note(format!("submit {context} {commands:x} {bytes} {private:?}"))
    }
    fn create_fence(&self, device: u32, value: u64) -> Result<Fence> {
        self.note(format!("fence {device} {value:x}")).map(|_| Fence { handle: 0x51, seen: 0x7100_0000, address: 0x7_0000_0000 })
    }
    fn destroy_fence(&self, fence: u32) -> Result<()> { self.note(format!("no fence {fence:x}")) }
    fn signal(&self, device: u32, list: &[(u32, u64)]) -> Result<()> { self.note(format!("signal {device} {list:?}")) }
    fn wait(&self, device: u32, list: &[(u32, u64)], any: bool) -> Result<()> { self.note(format!("wait {device} {list:?} {any}")) }
    fn queue(&self, context: u32, list: &[(u32, u64)], signal: bool) -> Result<()> { self.note(format!("queue {context} {list:?} {signal}")) }
    fn lock(&self, device: u32, allocation: u32) -> Result<u64> { self.note(format!("lock {device} {allocation}")).map(|_| 0x7200_0000) }
    fn unlock(&self, device: u32, allocation: u32) -> Result<()> { self.note(format!("unlock {device} {allocation}")) }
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
        let shared = [fields, &[(56, 36, 4, 2)]].concat();
        assert_eq!(run(Op::CreateAllocation, narrow, &shared, lists, u64::MAX).status, NOT_SUPPORTED);
        // Memory that the program already has: whole pages, one allocation, no resource
        let place = if narrow { 4 } else { 8 };
        for (at, flags, count, want) in [
            (0x7000, 0, 1, SUCCESS), (0x7000, 32, 1, SUCCESS), (0x7008, 0, 1, INVALID_PARAMETER), (0, 32, 1, INVALID_PARAMETER),
            (0x7000, 1, 1, NOT_SUPPORTED), (0x7000, 0, 2, NOT_SUPPORTED),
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
            ((16, 16, 8, 1), INVALID_PARAMETER), ((24, 24, 8, 1), INVALID_PARAMETER), ((56, 56, 8, 4), NOT_SUPPORTED),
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
fn work_and_fences() {
    for narrow in [false, true] {
        let submit: &[Field] = &[(0, 0, 8, 0x5_0000_0000), (8, 8, 4, 64), (24, 24, 4, 1), (28, 28, 4, 2), (288, 284, P, LIST), (296, 288, 4, 2)];
        assert_eq!(good(Op::SubmitCommand, narrow, submit, &[(LIST, &[7, 8])]).heard, ["submit 2 500000000 64 [7, 8]"]);
        for wrong in [(24, 24, 4, 2), (12, 12, 4, 1), (300, 292, 4, 1), (368, 360, 4, 1)] {
            let r = run(Op::SubmitCommand, narrow, &[submit, &[wrong]].concat(), &[], u64::MAX);
            assert_eq!((r.status, r.heard.len()), (NOT_SUPPORTED, 0));
        }
        let fence: &[Field] = &[(0, 0, 4, 1), (8, 8, 4, 5), (16, 16, 8, 0x1_2345_6789)];
        let r = good(Op::CreateSynchronizationObject2, narrow, fence, &[]);
        assert_eq!(r.heard, ["fence 1 123456789"]);
        let seen = [24, 32, 88].map(|at| r.memory.number(BASE + at, if at == 32 { 8 } else { 4 }));
        assert_eq!(seen, [0x7100_0000, 0x7_0000_0000, 0x51]);
        for wrong in [(8, 8, 4, 3), (12, 12, 4, 1)] {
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
fn others_are_refused() {
    for op in [Op::CreateHwQueue, Op::Present, Op::Lock, Op::OpenResource] {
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
