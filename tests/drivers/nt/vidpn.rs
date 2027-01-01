// SPDX-License-Identifier: MIT
//! Host tests of the display networks. A stand-in driver makes the same calls,
//! in the same order, as the open driver viogpudo. No driver runs here.
extern crate alloc;
pub use std::println as serial_println;
mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self {
                Self(std::sync::Mutex::new(value))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}
#[path = "../../../drivers/nt/wddm/planes.rs"]
mod planes;
#[path = "../../../drivers/nt/wddm/present.rs"]
mod present;
#[path = "../../../drivers/nt/wddm/vidpn.rs"]
mod vidpn;
use present::{ddi::{ADDRESS, PLANES, TIMINGS}, Driver, Picture, Plan, Primary, Screen};
use vidpn::{choose, query, VidPn};

const NO_MORE: u32 = 0x401e_034c;
macro_rules! call {
    (@slot $a:expr) => { u64 };
    ($table:expr, $i:expr $(, $a:expr)*) => {{
        let f: unsafe extern "win64" fn($(call!(@slot $a)),*) -> u32 =
            unsafe { std::mem::transmute(($table as *const u64).add($i).read()) };
        unsafe { f($($a as u64),*) }
    }};
}
fn read(at: u64, offset: u64) -> u32 {
    unsafe { ((at + offset) as *const u32).read() }
}
fn write(at: u64, offset: u64, value: u32) {
    unsafe { ((at + offset) as *mut u32).write(value) }
}
fn network(n: u64) -> (u64, u64, u64) {
    let mut table = std::ptr::null();
    assert_eq!(unsafe { query(n, 1, &mut table) }, 0);
    let (mut topology, mut paths) = (0u64, 0u64);
    assert_eq!(call!(table, 1, n, &raw mut topology, &raw mut paths), 0);
    (table as u64, topology, paths)
}

/// Fill the modes that are not pinned, as `DxgkDdiEnumVidPnCofuncModality`
fn enumerate(n: u64, sizes: &[(u32, u32)]) {
    enumerate_as(n, sizes, false)
}
/// A `late` driver tells signals only for a picture that was chosen.
fn enumerate_as(n: u64, sizes: &[(u32, u32)], late: bool) {
    enumerate_signals(n, sizes, late, &[(0, 0, 0)])
}
/// `signals`: for each size pictures in a second as a fraction, and the order of their rows
fn enumerate_signals(n: u64, sizes: &[(u32, u32)], late: bool, signals: &[(u32, u32, u32)]) {
    let mut chosen = false;
    let (table, topology, paths) = network(n);
    let mut path = 0u64;
    assert_eq!(call!(paths, 5, topology, &raw mut path), 0);
    for (acquire, release, create, assign, end) in [(2, 3, 4, 5, 0), (7, 8, 9, 10, 4)] {
        if late && end == 4 && !chosen {
            continue;
        }
        let number = read(path, end);
        let (mut set, mut modes, mut pinned) = (0u64, 0u64, 1u64);
        assert_eq!(call!(table, acquire, n, number, &raw mut set, &raw mut modes), 0);
        assert!((call!(modes, 3, set, &raw mut pinned) as i32) >= 0);
        if pinned != 0 {
            chosen = true;
            assert_eq!(call!(modes, 4, set, pinned), 0);
            assert_eq!(call!(table, release, n, set), 0);
            continue;
        }
        assert_eq!(call!(table, release, n, set), 0);
        assert_eq!(call!(table, create, n, number, &raw mut set, &raw mut modes), 0);
        let every = if end == 0 { &signals[..1] } else { signals };
        for ((width, height), (speed, part, order)) in sizes.iter().flat_map(|s| every.iter().map(move |e| (s, e))) {
            let mut mode = 0u64;
            assert_eq!(call!(modes, 5, set, &raw mut mode), 0);
            if end == 0 {
                for (at, value) in [(4, 1), (8, *width), (12, *height), (16, *width), (20, *height),
                                    (24, width * 4), (28, 21), (32, 3), (36, 1)] {
                    write(mode, at, value);
                }
            } else {
                for (at, value) in [(8, 255), (12, *width), (16, *height), (28, *speed), (32, *part), (56, *order), (64, 2)] {
                    write(mode, at, value);
                }
            }
            match call!(modes, 6, set, mode) {
                0 => {}
                0xc01e_0314 => assert_eq!(call!(modes, 4, set, mode), 0),
                other => panic!("{other:#x}"),
            }
        }
        assert_eq!(call!(table, assign, n, number, set), 0);
        assert_ne!(call!(table, assign, n, number, set), 0, "assigned twice");
    }
    let mut new: [u64; 45] = unsafe { (path as *const [u64; 45]).read() };
    if read(path, 12) == 254 {
        write(new.as_mut_ptr() as u64, 16, 3);
        assert_eq!(call!(paths, 7, topology, new.as_ptr()), 0);
        assert_eq!(read(path, 16), 3);
    }
    let mut next = 1u64;
    assert_eq!(call!(paths, 6, topology, path, &raw mut next), NO_MORE);
    assert_eq!(call!(paths, 8, topology, path), 0);
}
/// Read the pinned picture, as `DxgkDdiCommitVidPn`
fn commit(n: u64, source: u32) -> (u32, u32) {
    let (table, topology, paths) = network(n);
    let (mut count, mut from, mut target, mut path) = (0u64, 0u64, 0u32, 0u64);
    assert_eq!(call!(paths, 0, topology, &raw mut count), 0);
    assert_eq!(call!(paths, 1, topology, source, &raw mut from), 0);
    assert_eq!((count, from), (1, 1));
    assert_eq!(call!(paths, 1, topology, source + 1, &raw mut from), 0xc01e_0339);
    assert_eq!(call!(paths, 2, topology, source, 0, &raw mut target), 0);
    assert_eq!(call!(paths, 4, topology, source, target, &raw mut path), 0);
    assert_eq!((read(path, 12), read(path, 20), read(path, 44), read(path, 336)), (1, 1, 0, 1));
    let (mut set, mut modes, mut pinned) = (0u64, 0u64, 0u64);
    assert_eq!(call!(table, 2, n, source, &raw mut set, &raw mut modes), 0);
    assert_eq!(call!(modes, 3, set, &raw mut pinned), 0);
    assert_eq!((read(pinned, 4), read(pinned, 28), read(pinned, 36)), (1, 21, 1));
    let size = (read(pinned, 8), read(pinned, 12));
    assert_eq!(call!(modes, 4, set, pinned), 0);
    assert_eq!(call!(table, 3, n, set), 0);
    assert_eq!(call!(paths, 8, topology, path), 0);
    size
}

#[test]
fn a_mode_goes_all_the_way() {
    let n = VidPn::new(0, 0);
    assert!(n.pictures().is_empty());
    enumerate(n.handle(), &[(640, 480), (1024, 768), (1024, 768), (1920, 1080)]);
    let all = n.pictures();
    assert_eq!(all.len(), 3, "the same mode counts once");
    let choice = choose(&all, 1280, 800).unwrap();
    assert!(n.signals() && n.pin(choice) && n.pin_signal(choice));
    enumerate(n.handle(), &[(800, 600)]);
    assert_eq!(n.pictures(), all, "pinned modes stay");
    assert_eq!(commit(n.handle(), 0), (1024, 768));
}

#[test]
fn the_closest_picture_is_chosen() {
    let n = VidPn::new(1, 7);
    enumerate(n.handle(), &[(800, 600), (1920, 1080), (1280, 720)]);
    let all = n.pictures();
    let size = |w, h| choose(&all, w, h).map(|c| (c.width, c.height));
    assert_eq!(size(1920, 1080), Some((1920, 1080)));
    assert_eq!(size(1900, 1080), Some((1280, 720)));
    assert_eq!(size(320, 200), Some((800, 600)));
    assert_eq!(choose(&[], 1, 1), None);
}

#[test]
fn of_equal_signals_the_one_near_60_with_whole_pictures_is_taken() {
    let n = VidPn::new(0, 0);
    let all = [(30, 1, 1), (60_000, 1001, 1), (144, 1, 1), (240, 1, 2), (24, 1, 1)];
    enumerate_signals(n.handle(), &[(3840, 2160), (1920, 1080)], false, &all);
    let picture = choose(&n.pictures(), 3840, 2160).unwrap();
    assert!(n.pin(picture) && n.pin_signal(picture));
    assert_eq!(n.refresh(), (60_000, 1001));
    assert!(n.signal().contains("60000/1001 in a second"), "{}", n.signal());
}

#[test]
fn wrong_handles_and_places_are_refused() {
    let n = VidPn::new(0, 0);
    let handle = n.handle();
    let (table, topology, paths) = network(handle);
    let (mut set, mut modes) = (0u64, 0u64);
    assert_eq!(call!(table, 2, handle, 5, &raw mut set, &raw mut modes), 0xc01e_0304);
    assert_eq!(call!(table, 7, handle, 5, &raw mut set, &raw mut modes), 0xc01e_0305);
    assert_eq!(call!(table, 2, handle, 0, 0, 0), 0xc000_000d);
    assert_eq!(call!(paths, 5, topology + 1, &raw mut set), 0xc01e_0303);
    assert_eq!(call!(paths, 7, topology, 0), 0xc000_000d);
    assert_eq!(call!(paths, 10, topology, 0), 0xc000_00bb);
    assert_eq!(call!(table, 4, handle, 0, &raw mut set, &raw mut modes), 0);
    let mut mode = 0u64;
    assert_eq!(call!(modes, 6, set, 0x1234), 0xc000_000d);
    assert_eq!(call!(modes, 7, set, 3), 0xc01e_034a);
    for _ in 0..4096 {
        assert_eq!(call!(modes, 5, set, &raw mut mode), 0);
    }
    assert_eq!(call!(modes, 5, set, &raw mut mode), 0xc000_009a, "a loop without end");
    assert_eq!(call!(table, 3, handle, set), 0);
    assert_eq!(call!(modes, 0, set, &raw mut mode), 0xc01e_0308);
    assert_eq!(unsafe { query(handle, 2, &mut std::ptr::null()) }, 0xc000_00bb);
    drop(n);
    assert_eq!(unsafe { query(handle, 1, &mut std::ptr::null()) }, 0xc01e_0303);
}

/// A card with memory for one picture
#[derive(Default)]
struct Card {
    state: std::cell::RefCell<(bool, (u32, u32), Vec<u32>)>,
    /// Function that fails
    broken: Option<usize>,
    calls: std::cell::RefCell<Vec<usize>>,
    /// It has the function for signals, and tells them only for a chosen picture.
    newer: bool,
    /// It takes pictures as planes, after as many calls.
    planes: Option<u32>,
    /// Memory of the card that the output reads
    primary: Option<Primary>,
}
impl Driver for Card {
    unsafe fn call(&self, function: usize, a: *mut u64) -> Option<u32> {
        let mut state = self.state.borrow_mut();
        let at = a as u64;
        self.calls.borrow_mut().push(function);
        if self.broken == Some(function) {
            return Some(0xc000_0001);
        }
        match function {
            22 => a.add(1).cast::<u8>().write(1),
            24 => {
                assert_eq!(read(at, 8), 5);
                enumerate_as(a.read(), &[(4, 2), (8, 4)], self.newer);
            }
            25 => state.0 = a.cast::<u8>().add(4).read() != 0,
            26 => {
                assert_eq!(a.add(2).read(), self.primary.map_or(0, |p| p.allocation));
                state.1 = commit(a.read(), read(at, 8));
                state.2 = vec![0; (state.1.0 * state.1.1) as usize];
            }
            TIMINGS if self.newer => {
                let path = a.add(4).read();
                assert_eq!((read(at, 24), read(path, 0), read(path, 4), read(path, 8)), (1, 0, 0, 8));
                assert!(!state.0, "the signal changes in the dark");
                match read(path, 12) {
                    5 => state.1 = (8, 4),
                    0 => state.1 = (0, 0),
                    3 => {
                        assert_eq!(state.1, (0, 0), "removed only without a signal");
                        let (table, topology, paths) = network(a.read());
                        let (mut count, mut first) = (9u64, 9u64);
                        assert_eq!((call!(paths, 0, topology, &raw mut count), count), (0, 0), "no path any more");
                        assert_eq!((call!(paths, 5, topology, &raw mut first), first), (0x401e_034b, 0));
                        let _ = table;
                    }
                    other => panic!("flags {other}"),
                }
            }
            31 => {
                assert!(state.0, "a dark screen takes no picture");
                assert_eq!((read(at, 16), read(at, 24), read(at, 28)), (4, 0, 0));
                let (from, pitch) = (a.add(1).read(), read(at, 20) as u64);
                let (count, parts) = (read(at, 40) as usize, a.add(6).read() as *const [i32; 4]);
                assert_ne!(a.add(7).read(), 0);
                for [left, top, right, bottom] in (0..count).map(|i| parts.add(i).read()) {
                    for (y, x) in (top..bottom).flat_map(|y| (left..right).map(move |x| (y, x))) {
                        let width = state.1.0;
                        state.2[(y as u32 * width + x as u32) as usize] = read(from, y as u64 * pitch + x as u64 * 4);
                    }
                }
            }
            PLANES => {
                let wanted = self.planes?;
                let p = self.primary.unwrap();
                assert!(!state.0, "the output is dark until it has its picture");
                let before = self.calls.borrow().iter().filter(|c| **c == PLANES).count() as u32 - 1;
                assert_eq!((read(at, 0), read(at, 4), read(at, 12)), (0, if before == 0 { 0 } else { 8 }, 1));
                if before < wanted {
                    return Some(0xc000_022d);
                }
                let plane = (a.add(2).read() as *const u64).read();
                assert_eq!((read(plane, 0), read(plane, 16), read(plane, 24), read(plane, 28)), (0, 5, u32::MAX, 1));
                for rect in [60, 76, 92] {
                    assert_eq!([0, 4, 8, 12].map(|i| read(plane, rect + i)), [0, 0, 8, 4]);
                }
                assert_eq!((read(plane, 108), read(plane, 120)), (1, 1));
                let from = ((plane as *const u64).add(4).read() as *const u64).read() as *const u64;
                assert_eq!((from.read(), from.add(1).read(), from.add(3).read()), (p.context, p.allocation, p.address));
                assert_eq!(from.add(2).read(), p.segment.into(), "nothing beside the number");
            }
            ADDRESS => {
                let p = self.primary.unwrap();
                assert!(!state.0, "the output is dark until it has its picture");
                assert_eq!((read(at, 0), read(at, 4), a.add(1).read(), a.add(2).read()), (0, p.segment, p.address, p.allocation));
                // No contexts, a change of the mode, the usual time
                assert_eq!((read(at, 24), read(at, 552), read(at, 556)), (0, 1, 0));
            }
            _ => return None,
        }
        Some(0)
    }
}

#[test]
fn memory_of_the_card_becomes_the_picture() {
    let primary = Primary { allocation: 0x1234_5678_9000, segment: 2, address: 0x3_0000_0000, context: 0x77 };
    let card = Card { primary: Some(primary), ..Default::default() };
    let plan = Plan::new(&card, 0, 0, (8, 5)).unwrap();
    assert_eq!((plan.width, plan.height, plan.refresh), (8, 4, (60, 1)));
    assert!(card.calls.borrow().iter().all(|f| [22, 24].contains(f)), "a plan changes nothing");
    card.calls.borrow_mut().clear();
    let screen = plan.start(&card, Some(primary)).unwrap();
    assert_eq!(*card.calls.borrow(), [25, TIMINGS, 26, PLANES, ADDRESS, 25]);
    assert!(card.state.borrow().0);
    assert!(screen.check(&Picture { points: &[0; 32], width: 8, height: 4 }, &[[0, 0, 8, 4]]).is_ok());

    let card = Card { primary: Some(primary), broken: Some(ADDRESS), ..Default::default() };
    let why = Plan::new(&card, 0, 0, (8, 4)).unwrap().start(&card, Some(primary)).err().unwrap();
    assert!(why.starts_with("choosing"), "{why}");
    assert!(!card.state.borrow().0, "it stays dark");
}

#[test]
fn a_newer_driver_gets_its_signal_another_way() {
    let primary = Primary { allocation: 0x1234_5678_9000, segment: 2, address: 0x3_0000_0000, context: 0x77 };
    let card = Card { primary: Some(primary), newer: true, ..Default::default() };
    let plan = Plan::new(&card, 0, 0, (8, 5)).unwrap();
    assert_eq!(*card.calls.borrow(), [22, 24, 24, 24, 22], "asked again for the chosen picture");
    card.calls.borrow_mut().clear();
    let screen = plan.start(&card, Some(primary)).unwrap();
    assert_eq!(*card.calls.borrow(), [25, TIMINGS, PLANES, ADDRESS, 25]);
    assert_eq!(card.state.borrow().1, (8, 4));
    screen.blank(&card).unwrap();
    assert_eq!((card.state.borrow().0, card.state.borrow().1), (false, (8, 4)), "black, and the signal goes on");
    screen.hide(&card).unwrap();
    assert_eq!((card.state.borrow().0, card.state.borrow().1), (false, (0, 0)), "dark and without a signal");
}

#[test]
fn a_driver_with_planes_gets_its_picture_as_one() {
    let primary = Primary { allocation: 0x1234_5678_9000, segment: 2, address: 0x3_0000_0000, context: 0x77 };
    let start = |planes| {
        let card = Card { primary: Some(primary), newer: true, planes: Some(planes), ..Default::default() };
        let plan = Plan::new(&card, 0, 0, (8, 5)).unwrap();
        card.calls.borrow_mut().clear();
        let why = plan.start(&card, Some(primary)).err();
        (card, why)
    };
    let (card, why) = start(2);
    assert_eq!((why, card.state.borrow().0), (None, true));
    assert_eq!(*card.calls.borrow(), [25, TIMINGS, PLANES, PLANES, PLANES, 25], "the old function is never called");
    let (card, why) = start(u32::MAX);
    assert!(why.unwrap().contains("never takes"));
    assert!(!card.state.borrow().0, "it stays dark");
}

#[test]
fn the_size_that_fits_a_monitor_is_its_first_timing() {
    let mut block = [0u8; 128];
    assert_eq!(vidpn::natural(&block), None, "no clock, no timing");
    // 3840x2160: the upper four bits of each are apart from the lower eight.
    (block[54], block[56], block[58], block[59], block[61]) = (1, 0x00, 0xf0, 0x70, 0x80);
    assert_eq!(vidpn::natural(&block), Some((3840, 2160)));
    assert_eq!(vidpn::natural(&block[..60]), None);
    // Half pictures first: the next one counts.
    block[71] = 0x80;
    assert_eq!(vidpn::natural(&block), None);
    (block[72], block[74], block[76], block[77], block[79]) = (1, 0x80, 0x70, 0x38, 0x40);
    assert_eq!(vidpn::natural(&block), Some((1920, 1080)));
}

#[test]
fn pictures_take_turns_with_growing_numbers() {
    let primary = Primary { allocation: 0x1234_5678_9000, segment: 2, address: 0x3_0000_0000, context: 0x77 };
    struct Turning(std::cell::RefCell<Vec<(u64, u64)>>);
    impl Driver for Turning {
        unsafe fn call(&self, function: usize, a: *mut u64) -> Option<u32> {
            match function {
                22 => a.add(1).cast::<u8>().write(1),
                24 => enumerate_as(a.read(), &[(8, 4)], false),
                PLANES => {
                    let plane = (a.add(2).read() as *const *const u64).read();
                    let from = (plane.add(4).read() as *const *const u64).read();
                    self.0.borrow_mut().push((plane.add(1).read(), from.add(3).read()));
                }
                _ => {}
            }
            Some(0)
        }
    }
    let card = Turning(Default::default());
    let screen = Plan::new(&card, 0, 0, (8, 4)).unwrap().start(&card, Some(primary)).unwrap();
    screen.turn(&card, &Primary { address: 0x4_0000_0000, ..primary }, 2).unwrap();
    assert_eq!(*card.0.borrow(), [(1, 0x3_0000_0000), (2, 0x4_0000_0000)]);
}

#[test]
fn abilities_are_read_only_from_a_known_structure() {
    let mut words = [0u64; planes::ABILITIES];
    assert_eq!(planes::Abilities::read(&words), None);
    let mut put = |at: usize, value: u32| words[at / 8] |= u64::from(value) << (at % 8 * 8);
    put(336, 0x3200);
    put(540, 1);
    put(544, 4);
    assert_eq!(planes::Abilities::read(&words), Some(planes::Abilities { version: 0x3200, planes: true, most: 4 }));
    words[540 / 8] = 0;
    assert!(!planes::Abilities::read(&words).unwrap().planes);
}

#[test]
fn a_picture_reaches_the_card() {
    let card = Card::default();
    let screen = Screen::start(&card, 0, 0, (8, 5)).unwrap();
    assert_eq!((screen.width, screen.height), (8, 4));
    let points: Vec<u32> = (1..=32).collect();
    let picture = Picture { points: &points, width: 8, height: 4 };
    screen.show(&card, &picture, &[[2, 1, 4, 3]]).unwrap();
    let shown: Vec<u32> = card.state.borrow().2.iter().copied().filter(|p| *p != 0).collect();
    assert_eq!(shown, [11, 12, 19, 20]);
    screen.show(&card, &picture, &[[0, 0, 8, 4]]).unwrap();
    assert_eq!(card.state.borrow().2, points);
    for bad in [[0, 0, 9, 4], [-1, 0, 8, 4], [3, 0, 3, 4], [0, 3, 8, 2]] {
        assert!(screen.show(&card, &picture, &[bad]).is_err(), "{bad:?}");
    }
    assert!(screen.show(&card, &Picture { points: &points[1..], width: 8, height: 4 }, &[[0, 0, 1, 1]]).is_err());
    screen.hide(&card).unwrap();
    assert!(!card.state.borrow().0);
}

#[test]
fn a_failure_of_the_driver_is_reported() {
    for (function, text) in [(22, "checking"), (24, "listing"), (25, "switching"), (26, "setting")] {
        let card = Card { broken: Some(function), ..Default::default() };
        let why = Screen::start(&card, 0, 0, (8, 4)).err().unwrap();
        assert!(why.starts_with(text) && why.ends_with("0xc0000001"), "{why}");
    }
}
