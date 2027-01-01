// SPDX-License-Identifier: MIT
//! D3DKMT calls of programs against two cards that exist only here (#3105).
//! rustc --edition 2021 --test tests/drivers/nt/wddm_user.rs -o build/wddm_user && build/wddm_user
extern crate alloc;
#[path = "../../../drivers/nt/wddm/user.rs"]
#[allow(dead_code)]
mod user;
#[path = "../../../drivers/nt/wddm/render.rs"]
#[allow(dead_code)]
mod render;
#[path = "../../../drivers/nt/wddm/change.rs"]
mod change;
#[path = "../../../drivers/nt/wddm/ranges.rs"]
mod ranges;
#[path = "../../../drivers/nt/wddm/objects.rs"]
#[allow(dead_code)]
mod objects;
#[path = "../../../drivers/nt/wddm/facts.rs"]
#[allow(dead_code)]
mod facts;
#[path = "../../../drivers/nt/wddm/sharing.rs"]
#[allow(dead_code)]
mod sharing;
#[path = "../../../drivers/nt/wddm/client.rs"]
#[allow(dead_code)]
mod client;
use client::{Card, Drawing, Handles};
use user::*;
use std::cell::RefCell;

/// Memory of a program from address BASE on. Addresses outside are not its own.
const BASE: u64 = 0x1000;
struct Memory(RefCell<Vec<u8>>, Option<std::ops::Range<u64>>);
impl Memory {
    fn new(bytes: &[u8]) -> Self {
        let mut all = vec![0xaa; 0x1000];
        all[..bytes.len()].copy_from_slice(bytes);
        Self(RefCell::new(all), None)
    }
    fn place(&self, at: u64, len: usize) -> Option<usize> {
        let start = at.checked_sub(BASE)? as usize;
        (start.checked_add(len)? <= self.0.borrow().len()).then_some(start)
    }
    fn word(&self, at: u64) -> u32 {
        u32::from_le_bytes(self.read(at, 4).unwrap().try_into().unwrap())
    }
}
impl User for Memory {
    fn read(&self, at: u64, bytes: usize) -> Option<Vec<u8>> {
        self.place(at, bytes).map(|s| self.0.borrow()[s..s + bytes].to_vec())
    }
    fn write(&self, at: u64, data: &[u8]) -> bool {
        // The second field is a part that can only be read.
        if self.1.as_ref().is_some_and(|r| at < r.end && r.start < at + data.len() as u64) {
            return false;
        }
        self.place(at, data.len()).map(|s| self.0.borrow_mut()[s..s + data.len()].copy_from_slice(data)).is_some()
    }
}

#[derive(Default)]
struct Cards {
    open: RefCell<Vec<(u32, Luid)>>,
    next: RefCell<u32>,
    fails: Option<Luid>,
    asked: RefCell<Vec<Escape>>,
}
const FIRST: Luid = [0x11, 0];
const SECOND: Luid = [0x22, 7];
impl Adapters for Cards {
    fn list(&self) -> Vec<Adapter> {
        vec![Adapter { luid: FIRST, sources: 4 }, Adapter { luid: SECOND, sources: 0 }]
    }
    fn open(&self, luid: Luid) -> Result<u32, Status> {
        if self.fails == Some(luid) || !self.list().iter().any(|a| a.luid == luid) {
            return Err(INVALID_PARAMETER);
        }
        *self.next.borrow_mut() += 0x40;
        self.open.borrow_mut().push((*self.next.borrow(), luid));
        Ok(*self.next.borrow())
    }
    fn close(&self, adapter: u32) -> Status {
        let before = self.open.borrow().len();
        self.open.borrow_mut().retain(|o| o.0 != adapter);
        if self.open.borrow().len() < before { SUCCESS } else { INVALID_PARAMETER }
    }
    fn query(&self, adapter: u32, kind: u32, data: &mut [u8]) -> Status {
        if !self.open.borrow().iter().any(|o| o.0 == adapter) {
            return INVALID_PARAMETER;
        }
        data.fill(kind as u8);
        if kind == 99 { NOT_SUPPORTED } else { SUCCESS }
    }
    fn escape(&self, escape: Escape, data: &mut [u8]) -> Status {
        self.asked.borrow_mut().push(escape);
        data.reverse();
        SUCCESS
    }
}

/// The structure of a call, made field by field for one width.
struct Made(Vec<u8>, bool);
impl Made {
    fn word(mut self, word: u32) -> Self {
        self.0.extend(word.to_le_bytes());
        self
    }
    fn pointer(mut self, at: u64) -> Self {
        if self.1 {
            return self.word(at as u32);
        }
        self.0.resize(self.0.len().next_multiple_of(8), 0);
        self.0.extend(at.to_le_bytes());
        self
    }
}
const WIDTHS: [bool; 2] = [false, true];
fn call(op: Op, made: Made, cards: &(impl Adapters + render::Render + facts::Facts + objects::Objects + ranges::Ranges + sharing::Sharing)) -> (Status, Memory) {
    let memory = Memory::new(&made.0);
    (serve(op, BASE, made.1, &memory, cards), memory)
}

#[test]
fn numbers_do_not_change() {
    let names: Vec<_> = CALLS.iter().map(|c| c.name).collect();
    assert_eq!(names[..6], ["D3DKMTOpenAdapterFromLuid", "D3DKMTCloseAdapter", "D3DKMTEnumAdapters", "D3DKMTEnumAdapters2",
                       "D3DKMTQueryAdapterInfo", "D3DKMTEscape"]);
    assert_eq!(Op::new(5), Some(Op::Escape));
    // The library in the program names them in the same order.
    let library = include_str!("../../../libs/libwxecore/win32/display_driver.c");
    let list = library.split_once("#define CALLS(X, OWN)").unwrap().1.split_once("\n\n").unwrap().0;
    let theirs: Vec<_> = list.split(" OWN(").collect::<Vec<_>>().join(" X(").split("X(").skip(1).map(|c| format!("D3DKMT{}", c.split_once(')').unwrap().0)).collect();
    assert_eq!(names, theirs);
    assert_eq!(Op::new(CALLS.len() as u32), None);
}

#[test]
fn opens_and_closes() {
    for narrow in WIDTHS {
        let cards = Cards::default();
        let (status, memory) = call(Op::OpenAdapterFromLuid, Made(vec![], narrow).word(0x22).word(7).word(0), &cards);
        assert_eq!((status, memory.word(BASE + 8)), (SUCCESS, 0x40));
        assert_eq!(*cards.open.borrow(), [(0x40, SECOND)]);
        assert_eq!(call(Op::CloseAdapter, Made(vec![], narrow).word(0x40), &cards).0, SUCCESS);
        assert_eq!(call(Op::CloseAdapter, Made(vec![], narrow).word(0x40), &cards).0, INVALID_PARAMETER);
        assert_eq!(call(Op::OpenAdapterFromLuid, Made(vec![], narrow).word(1).word(1).word(0), &cards).0, INVALID_PARAMETER);
    }
}

#[test]
fn lists_and_opens_each() {
    for narrow in WIDTHS {
        let (cards, to) = (Cards::default(), BASE + 0x100);
        let (status, memory) = call(Op::EnumAdapters2, Made(vec![], narrow).word(3).pointer(to), &cards);
        assert_eq!((status, memory.word(BASE)), (SUCCESS, 2));
        let words: Vec<_> = (0..11).map(|i| memory.word(to + i * 4)).collect();
        assert_eq!(words, [0x40, 0x11, 0, 4, 0, 0x80, 0x22, 7, 0, 0, 0xaaaa_aaaa]);
        assert_eq!(cards.open.borrow().len(), 2);

        // Without a list only the number, and nothing is opened.
        let cards = Cards::default();
        let (status, memory) = call(Op::EnumAdapters2, Made(vec![], narrow).word(0).pointer(0), &cards);
        assert_eq!((status, memory.word(BASE), cards.open.borrow().len()), (SUCCESS, 2, 0));
        assert_eq!(call(Op::EnumAdapters2, Made(vec![], narrow).word(1).pointer(to), &cards).0, BUFFER_TOO_SMALL);

        // The newer call has a filter of 8 bytes first.
        let newer = Cards::default();
        let (status, memory) = call(Op::EnumAdapters3, Made(vec![], narrow).word(3).word(0).word(2).pointer(to), &newer);
        assert_eq!((status, memory.word(BASE), memory.word(BASE + 8), memory.word(to + 20)), (SUCCESS, 3, 2, 0x80));

        let (status, memory) = call(Op::EnumAdapters, Made(vec![], narrow).word(0), &cards);
        assert_eq!((status, memory.word(BASE), memory.word(BASE + 24)), (SUCCESS, 2, 0x80));
    }
}

#[test]
fn a_failed_list_leaves_nothing_open() {
    let cards = Cards { fails: Some(SECOND), ..Default::default() };
    assert_eq!(call(Op::EnumAdapters, Made(vec![], false).word(0), &cards).0, INVALID_PARAMETER);
    assert!(cards.open.borrow().is_empty());
    let cards = Cards::default();
    // The list lies outside of the program.
    assert_eq!(call(Op::EnumAdapters2, Made(vec![], false).word(2).pointer(9 << 32), &cards).0, ACCESS_VIOLATION);
    assert!(cards.open.borrow().is_empty());
    // The structure can only be read.
    for op in [Op::EnumAdapters, Op::OpenAdapterFromLuid] {
        let mut memory = Memory::new(&Made(vec![], false).word(0x11).word(0).0);
        memory.1 = Some(BASE..BASE + 324);
        assert_eq!(serve(op, BASE, false, &memory, &cards), ACCESS_VIOLATION);
        assert!(cards.open.borrow().is_empty());
    }
}

#[test]
fn asks_the_driver() {
    for narrow in WIDTHS {
        let (cards, at) = (Cards::default(), BASE + 0x200);
        cards.open(FIRST).unwrap();
        let ask = |adapter, kind, from, bytes| call(Op::QueryAdapterInfo, Made(vec![], narrow).word(adapter).word(kind).pointer(from).word(bytes), &cards);
        let (status, memory) = ask(0x40, 6, at, 12);
        assert_eq!((status, memory.word(at + 8), memory.word(at + 12)), (SUCCESS, 0x0606_0606, 0xaaaa_aaaa));
        // After an error the program keeps what it had.
        let (status, memory) = ask(0x40, 99, at, 12);
        assert_eq!((status, memory.word(at)), (NOT_SUPPORTED, 0xaaaa_aaaa));
        assert_eq!(ask(0x41, 6, at, 12).0, INVALID_PARAMETER);
        assert_eq!(ask(0x40, 6, 0, 12).0, INVALID_PARAMETER);
        assert_eq!(ask(0x40, 6, at, PRIVATE_LIMIT + 1).0, INVALID_PARAMETER);
        assert_eq!(ask(0x40, 6, at, 0x1000).0, ACCESS_VIOLATION);
    }
}

#[test]
fn carries_private_data() {
    for narrow in WIDTHS {
        let (cards, at) = (Cards::default(), BASE + 0x200);
        let made = |kind, flags, from, bytes| Made(vec![], narrow).word(1).word(2).word(kind).word(flags).pointer(from).word(bytes).word(3);
        let mut memory = Memory::new(&made(0, 1, at, 4).0);
        memory.0.get_mut()[0x200..0x204].copy_from_slice(&[1, 2, 3, 4]);
        assert_eq!(serve(Op::Escape, BASE, narrow, &memory, &cards), SUCCESS);
        assert_eq!(memory.word(at), 0x0102_0304);
        assert_eq!(call(Op::Escape, made(0, 0, 0, 0), &cards).0, SUCCESS);
        assert_eq!(*cards.asked.borrow(), [Escape { adapter: 1, device: 2, context: 3, flags: 1 }, Escape { adapter: 1, device: 2, context: 3, flags: 0 }]);
        // Requests to Windows itself, those of a guest and halves of a buffer never reach a driver.
        assert_eq!(call(Op::Escape, made(25, 0, at, 4), &cards).0, NOT_SUPPORTED);
        for wrong in [made(0, 0x20, at, 4), made(0, 0, 0, 4), made(0, 0, at, 0)] {
            assert_eq!(call(Op::Escape, wrong, &cards).0, INVALID_PARAMETER);
        }
        assert_eq!(cards.asked.borrow().len(), 2);
    }
}

#[test]
fn without_a_driver_there_is_no_card() {
    for (number, _) in CALLS.iter().enumerate() {
        let op = Op::new(number as u32).unwrap();
        assert_eq!(serve(op, 0, false, &Memory::new(&[]), &Nobody), INVALID_PARAMETER);
        assert_eq!(serve(op, 8, false, &Memory::new(&[]), &Nobody), ACCESS_VIOLATION);
    }
    let (status, memory) = call(Op::EnumAdapters, Made(vec![], false).word(5), &Nobody);
    assert_eq!((status, memory.word(BASE)), (SUCCESS, 0));
    assert_eq!(call(Op::OpenAdapterFromLuid, Made(vec![], false).word(1).word(0).word(0), &Nobody).0, NOT_SUPPORTED);
}

/// A computer without a Windows driver
struct Nobody;
impl Adapters for Nobody {
    fn list(&self) -> Vec<Adapter> { Vec::new() }
    fn open(&self, _: Luid) -> Result<u32, Status> { Err(NOT_SUPPORTED) }
    fn close(&self, _: u32) -> Status { INVALID_PARAMETER }
    fn query(&self, _: u32, _: u32, _: &mut [u8]) -> Status { INVALID_PARAMETER }
    fn escape(&self, _: Escape, _: &mut [u8]) -> Status { NOT_SUPPORTED }
}

#[test]
fn handles_belong_to_one_program() {
    let mut all = Handles::new();
    let (a, b) = (all.open(1, FIRST).unwrap(), all.open(2, SECOND).unwrap());
    assert!(a != 0 && b != 0 && a != b);
    assert_eq!((all.card(1, a), all.card(2, a), all.card(1, b), all.card(1, 0)), (Some(FIRST), None, None, None));
    assert_eq!((all.close(2, a), all.close(1, a), all.close(1, a)), (INVALID_PARAMETER, SUCCESS, INVALID_PARAMETER));
    let more: Vec<_> = (0..1024).map(|_| all.open(1, FIRST).unwrap()).collect();
    assert_eq!(all.open(1, FIRST), Err(0xc000_0017));
    assert_eq!(all.card(2, b), Some(SECOND), "another program keeps its handle");
    assert!(all.open(2, FIRST).is_ok(), "and may open more");
    all.forget(1);
    assert!(more.iter().all(|h| all.card(1, *h).is_none()) && all.card(2, b) == Some(SECOND));
}

#[test]
fn answers_from_the_bus() {
    let mut card = Card { draws: None, place: [3, 4, 1], vendor: 0x10de, device: 0x2b85, board: [0x1458, 0x4199], revision: 0xa1 };
    let ask = |card: &Card, kind, words: usize| {
        let mut data = vec![0u8; words * 4];
        let status = card.answer(kind, &mut data);
        let words: Vec<u32> = data.chunks(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect();
        (status, words)
    };
    assert_eq!(ask(&card, 6, 3), (SUCCESS, vec![3, 4, 1]));
    assert_eq!(ask(&card, 15, 1), (SUCCESS, vec![2]));
    assert_eq!(ask(&card, 30, 1), (SUCCESS, vec![1]));
    assert_eq!(ask(&card, 31, 7), (SUCCESS, vec![0, 0x10de, 0x2b85, 0x1458, 0x4199, 0xa1, 5]));
    assert_eq!(ask(&card, 6, 2), (INVALID_PARAMETER, vec![0, 0]));
    assert_eq!(ask(&card, 48, 4).0, NOT_SUPPORTED);
    assert_eq!(card.answer(31, &mut [1, 0, 0, 0].repeat(7)), INVALID_PARAMETER, "there is no second card behind it");
    assert_eq!(card.answer(31, &mut []), INVALID_PARAMETER);
    let drawing = [3, 12, 13, 22, 24, 34, 70];
    assert!(drawing.iter().all(|kind| ask(&card, *kind, 1).0 == NOT_SUPPORTED), "nothing about 3D without 3D");
    card.draws = Some(Drawing { memory: 32 << 30, shared: 3 << 32, tables: 1, address_bits: 40 });
    assert_eq!((ask(&card, 15, 1), ask(&card, 57, 1)), ((SUCCESS, vec![3]), (SUCCESS, vec![3])));
    assert_eq!(ask(&card, 3, 6), (SUCCESS, vec![0, 8, 0, 0, 0, 3]));
    assert_eq!(ask(&card, 13, 1), (SUCCESS, vec![2700]));
    assert_eq!(ask(&card, 34, 3), (SUCCESS, vec![0, 1, 40]));
    assert_eq!((ask(&card, 34, 2).0, card.answer(34, &mut [1, 0, 0, 0].repeat(3))), (INVALID_PARAMETER, INVALID_PARAMETER));
    assert_eq!((ask(&card, 24, 1).1, ask(&card, 70, 1).1, ask(&card, 12, 1).1), (vec![2], vec![0], vec![1]));
    assert_eq!((ask(&card, 3, 2).0, ask(&card, 48, 4).0), (INVALID_PARAMETER, NOT_SUPPORTED));
}

// Calls for 3D have their own test, wddm_render.rs.
macro_rules! refuse {
    ($card:ident $what:path: $($name:ident($($t:ty),*) -> $r:ty;)*) => { impl $what for $card { $(
        #[allow(unused_variables)]
        fn $name(&self, $(_: $t),*) -> render::Result<$r> { Err(NOT_SUPPORTED) }
    )* } };
}
refuse! { Cards objects::Objects:
    create_object(u32, objects::Object) -> u32;
    destroy_object(u32) -> ();
    queue_objects(u32, &[u32], Option<u64>, Option<objects::How>) -> ();
    create_event(u32, u64) -> u32;
    tell(&[u32], u64) -> ();
}
refuse! { Cards sharing::Sharing:
    share(u32, u32, sharing::Shared) -> u32;
    shared(u32, u32) -> std::sync::Arc<sharing::Shared>;
    open_shared(u32, u32) -> (u32, Vec<u32>);
}
refuse! { Nobody sharing::Sharing:
    share(u32, u32, sharing::Shared) -> u32;
    shared(u32, u32) -> std::sync::Arc<sharing::Shared>;
    open_shared(u32, u32) -> (u32, Vec<u32>);
}
refuse! { Cards ranges::Ranges:
    set_aside(u32, render::View, bool) -> u64;
    change(u32, u32, ranges::Turn, Vec<change::Change>) -> ();
    meet(&[u32], &[(u32, u64)], objects::How) -> ();
    seen(u32) -> bool;
}
refuse! { Nobody ranges::Ranges:
    set_aside(u32, render::View, bool) -> u64;
    change(u32, u32, ranges::Turn, Vec<change::Change>) -> ();
    meet(&[u32], &[(u32, u64)], objects::How) -> ();
    seen(u32) -> bool;
}
refuse! { Cards facts::Facts:
    state(u32) -> u32;
    fault(u32) -> Option<facts::Fault>;
    waiting_pictures(u32, Option<u32>) -> u32;
    memory(u32, bool) -> [u64; 3];
    keep(u32, bool, u64) -> ();
    known(u32, &[u32]) -> ();
    known_context(u32) -> ();
}
refuse! { Cards render::Render:
    create_device(u32) -> u32;
    destroy_device(u32) -> ();
    create_context(u32, u32, &mut Vec<u8>) -> u32;
    destroy_context(u32) -> ();
    create_allocations(u32, Vec<u8>, &mut [render::Made], bool) -> u32;
    destroy_resource(u32, u32) -> ();
    destroy_allocations(u32, &[u32]) -> ();
    create_paging_queue(u32) -> (u32, render::Fence);
    destroy_paging_queue(u32) -> ();
    paged(u32) -> u64;
    resident(u32, &[u32]) -> ();
    evict(u32, &[u32]) -> ();
    map(u32, render::View) -> u64;
    reserve(u32, render::View) -> u64;
    free(u32, u64, u64) -> ();
    submit(&[u32], render::Work) -> ();
    create_fence(u32, u64) -> render::Fence;
    destroy_fence(u32) -> ();
    signal(u32, &[(u32, u64)], bool) -> ();
    times(u32, &[(u32, u64)]) -> Vec<u64>;
    wait(u32, &[(u32, u64)], bool, Vec<u64>) -> ();
    queue(u32, &[(u32, u64)], Option<objects::How>) -> ();
    lock(u32, u32) -> u64;
    unlock(u32, u32) -> ();
}
refuse! { Nobody objects::Objects:
    create_object(u32, objects::Object) -> u32;
    destroy_object(u32) -> ();
    queue_objects(u32, &[u32], Option<u64>, Option<objects::How>) -> ();
    create_event(u32, u64) -> u32;
    tell(&[u32], u64) -> ();
}
refuse! { Nobody facts::Facts:
    state(u32) -> u32;
    fault(u32) -> Option<facts::Fault>;
    waiting_pictures(u32, Option<u32>) -> u32;
    memory(u32, bool) -> [u64; 3];
    keep(u32, bool, u64) -> ();
    known(u32, &[u32]) -> ();
    known_context(u32) -> ();
}
refuse! { Nobody render::Render:
    create_device(u32) -> u32;
    destroy_device(u32) -> ();
    create_context(u32, u32, &mut Vec<u8>) -> u32;
    destroy_context(u32) -> ();
    create_allocations(u32, Vec<u8>, &mut [render::Made], bool) -> u32;
    destroy_resource(u32, u32) -> ();
    destroy_allocations(u32, &[u32]) -> ();
    create_paging_queue(u32) -> (u32, render::Fence);
    destroy_paging_queue(u32) -> ();
    paged(u32) -> u64;
    resident(u32, &[u32]) -> ();
    evict(u32, &[u32]) -> ();
    map(u32, render::View) -> u64;
    reserve(u32, render::View) -> u64;
    free(u32, u64, u64) -> ();
    submit(&[u32], render::Work) -> ();
    create_fence(u32, u64) -> render::Fence;
    destroy_fence(u32) -> ();
    signal(u32, &[(u32, u64)], bool) -> ();
    times(u32, &[(u32, u64)]) -> Vec<u64>;
    wait(u32, &[(u32, u64)], bool, Vec<u64>) -> ();
    queue(u32, &[(u32, u64)], Option<objects::How>) -> ();
    lock(u32, u32) -> u64;
    unlock(u32, u32) -> ();
}
