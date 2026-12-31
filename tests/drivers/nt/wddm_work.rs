// SPDX-License-Identifier: MIT
//! Paging buffers of Windows display drivers, written by modelled drivers.
//!     rustc --edition 2021 --test tests/drivers/nt/wddm_work.rs -o build/wddm-work && build/wddm-work
extern crate alloc;
#[path = "../../../drivers/nt/wddm/memory/mod.rs"]
#[allow(dead_code)]
mod memory;
#[path = "../../../drivers/nt/wddm/work.rs"]
mod work;

use memory::{abi::*, paging::*, tables::Place, PAGE};
use work::*;

struct Books(u32);
impl Names for Books {
    fn allocation(&self, id: u32) -> Option<u64> {
        (id < 100).then_some(0xa000 + u64::from(id))
    }
    fn process(&self, space: Option<u32>) -> Option<u64> {
        Some(space.map_or(0xb000, |s| 0xb001 + u64::from(s)))
    }
    fn root(&self, space: Option<u32>) -> Option<Physical> {
        Physical::card(Place { segment: 0, offset: space.map_or(0, |s| u64::from(s) + 1) * PAGE })
    }
    fn mode(&self) -> u32 {
        self.0
    }
    fn can(&self) -> u32 {
        !0
    }
    fn table(&self, table: Physical, mode: u32) -> Option<Physical> {
        Some(if mode == mode::CARD_PHYSICAL { table } else { Physical::address(0xffff_9000_0000_0000 + table.offset()) })
    }
    fn list(&self, allocation: u32) -> Option<u64> {
        Some(0xd000 + u64::from(allocation))
    }
    fn dummy(&self) -> u64 {
        0xe000
    }
    fn context(&self) -> u64 {
        0xc000
    }
}

/// One line of 16 bytes for the card, for each page or entry
type Line = [u64; 2];

#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Good,
    Busy,
    Outside,
    Back,
    Stuck,
    Asleep,
    Angry,
    /// Writes a head each time, and never more
    Heads,
    /// Its progress jumps to and fro.
    Circles,
    /// Refuses the first copy
    NoCopy,
}

struct Driver {
    lines: usize,
    mood: Mood,
    /// What the card has got, in order
    card: Vec<Line>,
    memory: Vec<Box<[Line]>>,
    submits: usize,
    idles: usize,
    calls: usize,
    back: usize,
}

impl Driver {
    fn new(lines: usize, mood: Mood) -> Self {
        Self { lines, mood, card: vec![], memory: vec![], submits: 0, idles: 0, calls: 0, back: 0 }
    }

    fn lines(p: &Paging) -> Vec<Line> {
        let kind = u64::from(p.operation) << 56;
        unsafe {
            match p.operation {
                operation::UPDATE_TABLE => {
                    let u = p.work.update;
                    let entries = u.entries as *const Entry;
                    (0..u.count)
                        .map(|i| {
                            let e = *entries.add(if u.flags & REPEAT != 0 { 0 } else { i as usize });
                            [kind | e.flags << 40 | u64::from(u.first + i) << 20 | u.table.offset() / PAGE, e.address]
                        })
                        .collect()
                }
                operation::TRANSFER => {
                    let t = p.work.transfer;
                    (0..t.bytes / PAGE).map(|i| [kind | t.source / PAGE + i, t.target / PAGE + i]).collect()
                }
                operation::FILL => {
                    let f = p.work.fill;
                    assert_eq!(f.pattern, 0);
                    (0..f.bytes / PAGE).map(|i| [kind, f.target / PAGE + i]).collect()
                }
                operation::FLUSH => vec![[kind | p.work.flush.start, p.work.flush.end]],
                operation::MAP_APERTURE => vec![[kind | p.work.map.first_page, p.work.map.list]],
                operation::UNMAP_APERTURE => vec![[kind | p.work.unmap.first_page, p.work.unmap.dummy]],
                other => panic!("operation {other}"),
            }
        }
    }
}

impl Queue for Driver {
    fn build(&mut self, p: &mut Paging) -> u32 {
        self.calls += 1;
        assert_eq!(p.context, 0xc000);
        match self.mood {
            Mood::Busy if self.calls % 5 == 1 && self.idles * 5 < self.calls => return 0xc01e_0102,
            Mood::Outside => p.buffer += u64::from(p.bytes) + 1,
            Mood::Back => p.buffer -= 1,
            Mood::Stuck => return 0xc01e_0001,
            Mood::Asleep => return 0xc01e_0102,
            Mood::Heads | Mood::Circles => {
                (p.buffer, p.private) = (p.buffer + 16, p.private + 1);
                p.progress ^= u32::from(self.mood == Mood::Circles);
                return 0xc01e_0001;
            }
            Mood::NoCopy if p.operation == operation::TRANSFER => return 0xc000_000d,
            Mood::Angry => return 0xc000_000d,
            _ => {}
        }
        if matches!(self.mood, Mood::Outside | Mood::Back) {
            return 0;
        }
        let lines = Self::lines(p);
        while (p.progress as usize) < lines.len() {
            if p.bytes < 16 {
                return 0xc01e_0001;
            }
            unsafe { (p.buffer as *mut Line).write(lines[p.progress as usize]) };
            p.buffer += 16;
            p.bytes -= 16;
            p.private += 1;
            p.progress += 1;
        }
        0
    }
    fn buffer(&mut self) -> Option<Buffer> {
        self.memory.push(vec![[0; 2]; self.lines].into_boxed_slice());
        let memory = self.memory.last().unwrap().as_ptr() as u64;
        Some(Buffer { memory, bytes: self.lines as u32 * 16, address: 0x4000, private: 0x7000, private_bytes: 4096 })
    }
    fn submit(&mut self, buffer: Buffer, bytes: u32, private_bytes: u32) -> Result<(), Error> {
        assert!(bytes > 0 && bytes % 16 == 0 && private_bytes == bytes / 16);
        let lines = self.memory.last().unwrap();
        assert_eq!(buffer.memory, lines.as_ptr() as u64);
        self.card.extend_from_slice(&lines[..bytes as usize / 16]);
        self.submits += 1;
        Ok(())
    }
    fn give_back(&mut self, buffer: Buffer) {
        assert_eq!(buffer.memory, self.memory.last().unwrap().as_ptr() as u64);
        self.back += 1;
    }
    fn idle(&mut self) -> Result<(), Error> {
        self.idles += 1;
        Ok(())
    }
}

fn operations() -> Vec<Operation> {
    let table = Physical::card(Place { segment: 0, offset: 7 * PAGE }).unwrap();
    let page = |i| Entry::page(Physical::card(Place { segment: 0, offset: i * PAGE }).unwrap(), true, false).unwrap();
    let at = Place { segment: 1, offset: 3 * PAGE };
    let update = |entries, count| Operation::Update {
        space: Some(1), level: 0, table, address: 5 * PAGE, first: 5, count, entries, of: Some((3, 0)), protection: 9,
    };
    vec![
        update(Entries::Same(Entry::INVALID), 20),
        Operation::Flush { space: Some(1), start: 5 * PAGE, end: 25 * PAGE },
        Operation::Copy { allocation: 3, offset: 0, bytes: 13 * PAGE, source: 1 << 30, target: 1 << 31, to_card: false },
        Operation::Clear { allocation: 4, offset: 0, bytes: 9 * PAGE, target: 1 << 30 },
        Operation::Attach { allocation: 5, at, bytes: 2 * PAGE },
        update(Entries::Rising(page(40)), 11),
        update(Entries::Each(vec![page(9), page(2), page(6)]), 3),
        Operation::Detach { allocation: 5, at, bytes: 2 * PAGE },
    ]
}

#[test]
fn small_buffers_give_the_card_the_same_work() {
    let books = Books(mode::CARD_PHYSICAL);
    let mut large = Driver::new(1_000, Mood::Good);
    run(&operations(), &books, &mut large).unwrap();
    assert_eq!((large.submits, large.card.len()), (1, 20 + 1 + 13 + 9 + 1 + 11 + 3 + 1));
    for lines in 1..70 {
        for mood in [Mood::Good, Mood::Busy] {
            let mut small = Driver::new(lines, mood);
            run(&operations(), &books, &mut small).unwrap();
            assert_eq!(small.card, large.card, "{lines} lines");
            assert_eq!(small.idles > 0, mood == Mood::Busy);
        }
    }
}

#[test]
fn drivers_that_misbehave_are_stopped() {
    let books = Books(mode::CARD_PHYSICAL);
    let run = |mood| {
        let mut driver = Driver::new(8, mood);
        let result = run(&operations(), &books, &mut driver);
        assert!(driver.card.is_empty(), "nothing of it gets to the card");
        assert_eq!(driver.back, 1, "the open buffer comes back");
        result
    };
    assert_eq!(run(Mood::Outside), Err(Error::Broken));
    assert_eq!(run(Mood::Back), Err(Error::Broken));
    assert_eq!(run(Mood::Stuck), Err(Error::Broken));
    assert_eq!(run(Mood::Asleep), Err(Error::Failed(0xc01e_0102)), "busy, although the card rests");
    assert_eq!(run(Mood::Angry), Err(Error::Failed(0xc000_000d)));
}

#[test]
fn drivers_that_never_finish_are_stopped() {
    let books = Books(mode::CARD_PHYSICAL);
    let mut driver = Driver::new(8, Mood::Heads);
    assert_eq!(run(&operations(), &books, &mut driver), Err(Error::Broken));
    assert_eq!((driver.submits, driver.back), (0, 1));
    let mut driver = Driver::new(8, Mood::Circles);
    assert_eq!(run(&operations(), &books, &mut driver), Err(Error::Broken));
    assert!(driver.submits <= 5_000);
    assert_eq!(driver.memory.len(), driver.submits + driver.back, "every buffer has one end");
}

/// The order to hide memory may be lost with the open buffer. Whoever calls it
/// has to treat all of its steps as open.
#[test]
fn an_error_in_the_middle_leaves_earlier_work_undone() {
    let books = Books(mode::CARD_PHYSICAL);
    let mut driver = Driver::new(1_000, Mood::NoCopy);
    assert_eq!(run(&operations(), &books, &mut driver), Err(Error::Failed(0xc000_000d)));
    assert!(driver.card.is_empty(), "the first two operations did not get to the card");
    assert_eq!((driver.submits, driver.back), (0, 1));
}

#[test]
fn structures_say_what_was_meant() {
    struct Look(Vec<Paging>, Vec<Entry>);
    impl Queue for Look {
        fn build(&mut self, p: &mut Paging) -> u32 {
            if p.operation == operation::UPDATE_TABLE {
                self.1.push(unsafe { *(p.work.update.entries as *const Entry) });
            }
            self.0.push(*p);
            0
        }
        fn buffer(&mut self) -> Option<Buffer> {
            Some(Buffer { memory: 0x1000, bytes: 64, address: 0x4000, private: 0, private_bytes: 0 })
        }
        fn submit(&mut self, _: Buffer, _: u32, _: u32) -> Result<(), Error> {
            Ok(())
        }
        fn give_back(&mut self, _: Buffer) {}
        fn idle(&mut self) -> Result<(), Error> {
            Ok(())
        }
    }
    let mut look = Look(vec![], vec![]);
    work::run(&operations(), &Books(mode::CARD_PHYSICAL), &mut look).unwrap();
    unsafe {
        let u = look.0[0].work.update;
        assert_eq!((u.allocation, u.process, u.first, u.count, u.flags, u.protection), (0xa003, 0xb002, 5, 20, REPEAT, 9));
        assert_eq!((u.table.segment().index(), u.table.offset(), u.first_address), (Some(0), 7 * PAGE, 5 * PAGE));
        assert_eq!(look.1[0], Entry::INVALID);
        assert_eq!(look.0[2].work.transfer.direction, 0, "to the computer");
        assert_eq!((look.0[4].work.map.segment.index(), look.0[4].work.map.pages), (Some(1), 2));
        assert_eq!(look.0[7].work.unmap.dummy, 0xe000);
    }
    // The first tables of the system: no buffer, and through the processor
    let mut look = Look(vec![], vec![]);
    now(&operations()[..1], &Books(mode::CARD_PHYSICAL), &mut look, 0).unwrap();
    let p = &look.0[0];
    assert_eq!((p.buffer, p.bytes), (0, 0));
    let u = unsafe { p.work.update };
    assert_eq!(u.mode, mode::PROCESSOR);
    assert_eq!(unsafe { *(&raw const u.table as *const u64) }, 0xffff_9000_0000_7000);
    assert_eq!(now(&operations(), &Books(0), &mut look, 0), Err(Error::Unknown), "a copy needs the card");
}
