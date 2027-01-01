// SPDX-License-Identifier: MIT
//! Graphics memory of Windows display drivers, against simple models.
//!     rustc --edition 2021 --test tests/drivers/nt/wddm_memory.rs -o build/wddm-memory && build/wddm-memory
extern crate alloc;
#[path = "../../../drivers/nt/wddm/memory/mod.rs"]
mod memory;

use memory::{heap::Heap, residency::{Memory, Segment, Step}, space::*, tables::*, Error, PAGE};
use std::collections::{HashMap, HashSet};

struct Random(u64);
impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % limit
    }
}

#[test]
fn heap_against_a_page_map() {
    const PAGES: u64 = 256;
    let mut random = Random(0x1234_5678_9abc);
    let mut heap = Heap::new(PAGES * PAGE + 7);
    let mut taken = vec![false; PAGES as usize];
    let mut held: Vec<(u64, u64)> = Vec::new();
    for _ in 0..40_000 {
        if random.below(2) == 0 {
            let (pages, align) = (1 + random.below(24), 1u64 << random.below(5));
            let fits = (0..PAGES)
                .step_by(align as usize)
                .any(|p| p + pages <= PAGES && (p..p + pages).all(|q| !taken[q as usize]));
            match heap.take(pages * PAGE - random.below(PAGE), align * PAGE) {
                Ok(at) => {
                    assert_eq!(at % (align * PAGE), 0);
                    for p in at / PAGE..at / PAGE + pages {
                        assert!(!std::mem::replace(&mut taken[p as usize], true));
                    }
                    held.push((at, pages));
                }
                Err(e) => assert!(e == Error::NoSpace && !fits),
            }
        } else if !held.is_empty() {
            let (at, pages) = held.swap_remove(random.below(held.len() as u64) as usize);
            heap.give(at, pages * PAGE).unwrap();
            assert_eq!(heap.give(at, PAGE), Err(Error::Conflict), "given back twice");
            taken[(at / PAGE) as usize..(at / PAGE + pages) as usize].fill(false);
        }
        assert_eq!(heap.available(), taken.iter().filter(|t| !**t).count() as u64 * PAGE);
    }
    for (at, pages) in held {
        heap.give(at, pages * PAGE).unwrap();
    }
    assert_eq!(heap.take(heap.size(), PAGE), Ok(0), "the gaps have joined");
}

#[test]
fn heap_refuses_nonsense() {
    let mut heap = Heap::new(16 * PAGE);
    assert_eq!(heap.take(0, PAGE), Err(Error::Invalid));
    assert_eq!(heap.take(PAGE, 3), Err(Error::Invalid));
    assert_eq!(heap.take(u64::MAX, PAGE), Err(Error::Invalid));
    assert_eq!(heap.take(PAGE, 1 << 63), Ok(0));
    assert_eq!(heap.claim(15 * PAGE, 2 * PAGE), Err(Error::Invalid));
    assert_eq!(heap.claim(1, PAGE), Err(Error::Invalid));
    heap.claim(4 * PAGE, 2 * PAGE).unwrap();
    assert_eq!(heap.claim(3 * PAGE, 2 * PAGE), Err(Error::Conflict));
    assert_eq!(heap.give(3 * PAGE, 2 * PAGE), Err(Error::Conflict));
    assert_eq!(heap.give(u64::MAX - PAGE + 1, PAGE), Err(Error::Invalid));
    assert_eq!(Heap::new(0).take(1, 1), Err(Error::NoSpace));
}

#[test]
fn space_against_a_page_map() {
    const PAGES: u64 = 512; // 2 MiB
    let mut random = Random(0xfeed_beef);
    let mut space = Space::new(21).unwrap();
    let mut model: Vec<Option<What>> = vec![None; PAGES as usize];
    let page = |what: What, by: u64| match what {
        What::Memory { allocation, offset, write, execute, protection } => {
            What::Memory { allocation, offset: offset + by * PAGE, write, execute, protection }
        }
        other => other,
    };
    for _ in 0..40_000 {
        let first = 16 + random.below(PAGES - 16);
        let count = (1 + random.below(40)).min(PAGES - first);
        let (at, size) = (first * PAGE, count * PAGE);
        let old: Vec<_> = model[first as usize..(first + count) as usize].to_vec();
        let given = match random.below(4) {
            0 => {
                let done = space.reserve(at, size);
                assert_eq!(done.is_ok(), old.iter().all(Option::is_none));
                if done.is_ok() {
                    model[first as usize..(first + count) as usize].fill(Some(What::Reserved));
                }
                continue;
            }
            1 => {
                let done = space.free(at, size);
                assert_eq!(done.is_ok(), old.iter().any(Option::is_some));
                model[first as usize..(first + count) as usize].fill(None);
                done.unwrap_or_default()
            }
            kind => {
                let offset = random.below(100) * PAGE;
                let what = match kind {
                    2 => What::Zero { protection: 7 },
                    _ => What::Memory { allocation: 5, offset, write: true, execute: false, protection: 0 },
                };
                let done = space.set(at, size, what, 200 * PAGE);
                assert_eq!(done.is_ok(), old.iter().all(Option::is_some));
                let Ok(given) = done else { continue };
                for i in 0..count {
                    model[(first + i) as usize] = Some(page(what, i));
                }
                given
            }
        };
        // What came back is exactly what was there.
        let mut seen = vec![None; count as usize];
        for range in given {
            for i in 0..range.size / PAGE {
                let slot = &mut seen[((range.start - at) / PAGE + i) as usize];
                assert!(slot.replace(page(range.what, i)).is_none());
            }
        }
        assert_eq!(seen, old);
        for (i, wanted) in model.iter().enumerate() {
            let address = i as u64 * PAGE;
            let found = space.at(address + 9).map(|r| page(r.what, (address - r.start) / PAGE));
            assert_eq!(found, *wanted, "page {i}");
        }
        let probe = random.below(PAGES) as usize;
        let gap = model[probe].is_none().then(|| {
            let low = model[..probe].iter().rposition(Option::is_some).map_or(0, |p| p + 1);
            let high = model[probe..].iter().position(Option::is_some).map_or(PAGES as usize, |p| probe + p);
            (low as u64 * PAGE, high as u64 * PAGE)
        });
        assert_eq!(space.gap(probe as u64 * PAGE), gap);
        let used: u64 = space.uses(5).map(|r| r.size / PAGE).sum();
        assert_eq!(used as usize, model.iter().filter(|w| matches!(w, Some(What::Memory { .. }))).count());
    }
}

#[test]
fn space_finds_the_lowest_place() {
    let mut space = Space::new(40).unwrap();
    assert_eq!(space.find(PAGE, PAGE, 0, 0), Ok(STEP));
    space.reserve(STEP, STEP).unwrap();
    space.reserve(3 * STEP, PAGE).unwrap();
    assert_eq!(space.find(STEP, 1, 0, 0), Ok(2 * STEP));
    assert_eq!(space.find(2 * STEP, 1, 0, 0), Ok(4 * STEP));
    assert_eq!(space.find(STEP, 1 << 21, 0, 0), Ok(1 << 21));
    assert_eq!(space.find(STEP, 1, 3 * STEP + 1, 0), Ok(4 * STEP));
    assert_eq!(space.find(STEP, 1, 0, 2 * STEP), Err(Error::NoSpace));
    assert_eq!(space.find(1 << 40, 1, 0, 0), Err(Error::NoSpace));
    assert_eq!(space.find(PAGE, PAGE, 0, 1 << 41), Err(Error::Invalid));
    assert_eq!(space.find(u64::MAX, PAGE, 0, 0), Err(Error::Invalid));
    assert_eq!(space.reserve(0, PAGE), Err(Error::Invalid), "an address of zero");
    assert_eq!(space.reserve((1 << 40) - PAGE, 2 * PAGE), Err(Error::Invalid));
    let beyond = What::Memory { allocation: 1, offset: u64::MAX - PAGE + 1, write: false, execute: false, protection: 0 };
    assert_eq!(space.set(STEP, STEP, beyond, u64::MAX), Err(Error::Invalid));
    let part = |offset| What::Memory { allocation: 1, offset, write: false, execute: false, protection: 0 };
    assert_eq!(space.set(STEP, STEP, part(PAGE), STEP), Err(Error::Invalid), "memory of others");
    assert!(space.set(STEP, STEP, part(PAGE), STEP + 1).is_ok(), "the last page is only partly used");
}

/// A card that only knows what the updates have told it.
#[derive(Default)]
struct Card {
    entries: HashMap<(u64, u32), Place>,
    leaves: HashSet<(u64, u32)>,
}

impl Card {
    fn apply(&mut self, updates: &[Update], valid: bool) {
        for u in updates {
            for i in u.first..u.first + u.count {
                match (u.level, u.below) {
                    (0, _) if valid => assert!(self.leaves.insert((u.table.offset, i))),
                    (0, _) => assert!(self.leaves.remove(&(u.table.offset, i))),
                    (_, Some(below)) => assert!(self.entries.insert((u.table.offset, i), below).is_none()),
                    (_, None) => assert!(self.entries.remove(&(u.table.offset, i)).is_some()),
                }
            }
        }
    }

    fn sees(&self, root: Place, levels: &[Level], address: u64) -> bool {
        let mut table = root;
        for level in (0..levels.len()).rev() {
            let shift = 12 + levels[..level].iter().map(|l| l.index_bits).sum::<u32>();
            let index = (address >> shift) as u32 & ((1 << levels[level].index_bits) - 1);
            if level == 0 {
                return self.leaves.contains(&(table.offset, index));
            }
            let Some(next) = self.entries.get(&(table.offset, index)) else { return false };
            table = *next;
        }
        false
    }
}

#[test]
fn tables_lead_the_card_to_every_page() {
    let levels = [3, 2, 2, 3].map(|index_bits| Level { index_bits, bytes: PAGE });
    let pages = 1u64 << 10;
    let root = Place { segment: 1, offset: 0 };
    let mut tables = Tables::new(&levels, 22, root).unwrap();
    let mut heap = Heap::new(4096 * PAGE);
    heap.claim(0, PAGE).unwrap();
    let mut card = Card::default();
    let mut mapped = vec![false; pages as usize];
    let mut random = Random(77);
    for _ in 0..4_000 {
        let first = random.below(pages);
        let count = (1 + random.below(200)).min(pages - first);
        let (at, end) = (first * PAGE, (first + count) * PAGE);
        let range = first as usize..(first + count) as usize;
        if random.below(2) == 0 {
            if mapped[range.clone()].iter().any(|m| *m) {
                continue;
            }
            // Sometimes the memory runs out in the middle.
            let (before, mut left) = (heap.available(), random.below(60));
            let shared = std::cell::RefCell::new(&mut heap);
            let made = tables.cover(at, end, |bytes| {
                left = left.checked_sub(1).ok_or(Error::NoSpace)?;
                Ok(Place { segment: 1, offset: shared.borrow_mut().take(bytes, PAGE)? })
            }, |place, bytes| shared.borrow_mut().give(place.offset, bytes).unwrap());
            match made {
                Ok(updates) => {
                    card.apply(&updates, true);
                    card.apply(&tables.leaves(at, end).unwrap(), true);
                    mapped[range].fill(true);
                }
                Err(_) => assert_eq!(heap.available(), before),
            }
        } else if mapped[range.clone()].iter().all(|m| *m) {
            card.apply(&tables.leaves(at, end).unwrap(), false);
            mapped[range].fill(false);
            // Only what is empty on both sides may lose its tables.
            let low = mapped[..first as usize].iter().rposition(|m| *m).map_or(0, |p| p as u64 + 1);
            let high = mapped[first as usize..].iter().position(|m| *m).map_or(pages, |p| first + p as u64);
            let (updates, gone) = tables.drop_empty(low * PAGE, high * PAGE).unwrap();
            card.apply(&updates, false);
            for (place, bytes) in gone {
                card.entries.retain(|(table, _), _| *table != place.offset);
                heap.give(place.offset, bytes).unwrap();
            }
        }
        for (i, wanted) in mapped.iter().enumerate() {
            assert_eq!(card.sees(tables.root(), &levels, i as u64 * PAGE), *wanted, "page {i}");
        }
        let used: u64 = tables.all().map(|(_, bytes)| bytes).sum();
        assert_eq!(heap.available() + used + PAGE, heap.size(), "no table is lost");
    }
}

#[test]
fn tables_refuse_what_a_driver_must_not_say() {
    let root = Place { segment: 0, offset: 0 };
    let level = |index_bits, bytes| Level { index_bits, bytes };
    assert!(Tables::new(&[level(9, PAGE); 4], 48, root).is_ok());
    assert!(Tables::new(&[level(9, PAGE); 4], 49, root).is_err(), "bits do not add up");
    assert!(Tables::new(&[level(36, PAGE)], 48, root).is_err());
    assert!(Tables::new(&[level(13, PAGE); 4], 64, root).is_err(), "too wide for an address");
    assert!(Tables::new(&[level(9, PAGE), level(0, PAGE)], 21, root).is_err());
    assert!(Tables::new(&[level(9, 100), level(9, PAGE)], 30, root).is_err());
    assert!(Tables::new(&[level(9, PAGE), level(9, 0)], 30, root).is_err());
    let tables = Tables::new(&[level(9, PAGE); 2], 30, root).unwrap();
    assert_eq!(tables.leaves(0, PAGE), Err(Error::Conflict), "no table yet");
    assert_eq!(tables.leaves(0, 1 << 31), Err(Error::Invalid));
    assert_eq!(tables.leaves(PAGE, PAGE), Err(Error::Invalid));
    let mut tables = Tables::new(&[level(9, PAGE); 4], 48, root).unwrap();
    let all = tables.cover(0, 1 << 48, |_| panic!("too much at once"), |_, _| ());
    assert_eq!(all, Err(Error::Invalid));
}

/// Carries out the steps as a card would, with one letter per page.
struct Machine {
    card: Vec<u32>,
    system: HashMap<u32, u32>,
    shown: HashMap<u32, Place>,
    pages: HashMap<u32, u64>,
}

impl Machine {
    fn fill(&mut self, id: u32, at: Place, letter: u32) {
        let first = (at.offset / PAGE) as usize;
        self.card[first..first + self.pages[&id] as usize].fill(letter);
    }

    fn read(&self, id: u32, at: Place) -> u32 {
        let first = (at.offset / PAGE) as usize;
        let all = &self.card[first..first + self.pages[&id] as usize];
        assert!(all.iter().all(|l| *l == all[0]), "a part belongs to somebody else");
        all[0]
    }

    fn run(&mut self, steps: &[Step]) {
        for step in steps {
            match *step {
                Step::Hide { allocation } => assert!(self.shown.remove(&allocation).is_some()),
                Step::Save { allocation, from } => {
                    assert!(!self.shown.contains_key(&allocation), "still visible");
                    let letter = self.read(allocation, from);
                    self.system.insert(allocation, letter);
                }
                Step::Clear { allocation, to } => self.fill(allocation, to, 0),
                // Somebody looked at its pages before it had a place. They were empty.
                Step::Load { allocation, to } => self.fill(allocation, to, self.system.get(&allocation).copied().unwrap_or(0)),
                Step::Attach { allocation, .. } => {
                    self.system.entry(allocation).or_insert(0);
                }
                Step::Detach { allocation, .. } => assert!(!self.shown.contains_key(&allocation)),
                Step::Show { allocation, at } => assert!(self.shown.insert(allocation, at).is_none()),
                Step::Gone { allocation } => {
                    assert!(!self.shown.contains_key(&allocation));
                    self.system.remove(&allocation);
                }
            }
        }
    }
}

#[test]
fn no_content_is_lost_or_seen_by_others() {
    for seed in 1..40 {
        let mut random = Random(seed * 7919);
        let segment = |pages, aperture| Segment { heap: Heap::new(pages * PAGE), aperture };
        let mut memory = Memory::new(vec![segment(64, false), segment(24, true)]);
        let mut machine =
            Machine { card: vec![999; 64], system: HashMap::new(), shown: HashMap::new(), pages: HashMap::new() };
        // Letter, wanted, held, ended
        let mut model: HashMap<u32, (u32, u32, u32, bool)> = HashMap::new();
        // Room on the card that somebody still sees after a reset
        let mut old: HashMap<u32, u64> = HashMap::new();
        let mut letter = 1000;
        for _ in 0..3_000 {
            let mut ids: Vec<u32> = model.keys().copied().collect();
            ids.sort();
            let id = if ids.is_empty() { 0 } else { ids[random.below(ids.len() as u64) as usize] };
            match random.below(12) {
                0 | 1 if model.len() < 24 => {
                    let pages = 1 + random.below(20);
                    let id = memory.create(pages * PAGE, PAGE, [&[0u32][..], &[0, 1], &[1]][random.below(3) as usize]).unwrap();
                    machine.pages.insert(id, pages);
                    model.insert(id, (0, 0, 0, false));
                }
                2..=5 if id != 0 => match memory.want(id) {
                    Ok(steps) => {
                        assert!(!model[&id].3);
                        machine.run(&steps);
                        model.get_mut(&id).unwrap().1 += 1;
                    }
                    Err(e) => assert!(model[&id].3 || e == Error::NoSpace),
                },
                6 | 7 if id != 0 => {
                    let m = model.get_mut(&id).unwrap();
                    assert_eq!(memory.release(id).is_ok(), m.1 > 0 && !m.3);
                    m.1 = m.1.saturating_sub(1);
                }
                8 if id != 0 => {
                    let m = model.get_mut(&id).unwrap();
                    assert_eq!(memory.hold(id).is_ok(), !m.3);
                    m.2 += !m.3 as u32;
                    if !m.3 && memory.place(id).is_none() {
                        // Somebody writes to its pages in the computer. They come along to the card.
                        letter += 1;
                        machine.system.insert(id, letter);
                        m.0 = letter;
                    }
                }
                9 if id != 0 => match memory.unhold(id) {
                    Ok(steps) => {
                        let m = model.get_mut(&id).unwrap();
                        m.2 -= 1;
                        let gone = m.3 && m.2 == 0;
                        if m.2 == 0 {
                            old.remove(&id);
                        }
                        assert_eq!(steps.contains(&Step::Gone { allocation: id }), gone);
                        machine.run(&steps);
                        if gone {
                            model.remove(&id);
                        }
                    }
                    Err(_) => assert_eq!(model[&id].2, 0),
                },
                10 if id != 0 && !model[&id].3 => {
                    let steps = memory.end(id).unwrap();
                    machine.run(&steps);
                    let m = model.get_mut(&id).unwrap();
                    (m.1, m.3) = (0, true);
                    if m.2 == 0 {
                        model.remove(&id);
                    }
                }
                11 if random.below(30) == 0 => {
                    // The card hangs in the middle of bringing something.
                    let steps = memory.want(id).unwrap_or_default();
                    let (finished, open) = steps.split_at(random.below(steps.len() as u64 + 1) as usize);
                    machine.run(finished);
                    for (&id, m) in &model {
                        if let Some(at) = memory.place(id).filter(|p| p.segment == 0 && m.2 != 0) {
                            old.insert(id, at.offset / PAGE);
                        }
                    }
                    let lost = memory.forget(open);
                    machine.card.fill(888);
                    machine.shown.clear();
                    for (id, m) in &mut model {
                        m.1 = 0;
                        if lost.contains(id) {
                            m.0 = 0;
                            machine.system.remove(id);
                        }
                    }
                }
                // The card draws into something it sees.
                _ => {
                    let Some(&at) = machine.shown.get(&id) else { continue };
                    letter += 1;
                    if at.segment == 0 { machine.fill(id, at, letter) } else { machine.system.insert(id, letter); }
                    model.get_mut(&id).unwrap().0 = letter;
                }
            }
            for (id, at) in model.keys().filter_map(|&id| Some((id, memory.place(id).filter(|p| p.segment == 0)?.offset / PAGE))) {
                let apart = |(o, &start): (&u32, &u64)| at + machine.pages[&id] <= start || start + machine.pages[o] <= at;
                assert!(old.iter().all(apart), "somebody sees this from before the reset");
            }
            for (&id, m) in &model {
                assert_eq!(memory.place(id), machine.shown.get(&id).copied());
                match memory.place(id) {
                    Some(at) if at.segment == 0 => assert_eq!(machine.read(id, at), m.0),
                    Some(_) => assert_eq!(machine.system[&id], m.0),
                    None => {
                        assert_eq!(m.1, 0, "wanted, but not there");
                        assert_eq!(machine.system.get(&id).copied().unwrap_or(0), m.0);
                    }
                }
            }
        }
    }
}

#[test]
fn a_hang_before_saving_loses_the_content() {
    let mut memory = Memory::new(vec![Segment { heap: Heap::new(PAGE), aperture: false }]);
    let (a, b) = (memory.create(PAGE, PAGE, &[0]).unwrap(), memory.create(PAGE, PAGE, &[0]).unwrap());
    memory.want(a).unwrap();
    memory.release(a).unwrap();
    let open = memory.want(b).unwrap();
    assert!(matches!(open[..], [Step::Hide { .. }, Step::Save { .. }, Step::Clear { .. }, Step::Show { .. }]));
    let mut lost = memory.forget(&open);
    lost.sort();
    assert_eq!(lost, [a, b]);
    assert!(matches!(memory.want(a).unwrap()[0], Step::Clear { .. }), "nothing was saved");
    assert_eq!(memory.size(a), Some(PAGE));
}

/// A place that somebody still looks at leaves a smaller gap behind it. What the card needs
/// at its old place does not go there.
#[test]
fn tables_come_back_where_they_were() {
    let mut r = Memory::new(vec![Segment { heap: Heap::new(64 * PAGE), aperture: false }]);
    let [tables, other, seen] = [8, 40, 8].map(|n| r.create(n * PAGE, PAGE, &[0]).unwrap());
    for id in [tables, other, seen] {
        r.want(id).unwrap();
    }
    let at = r.place(tables).unwrap();
    r.hold(seen).unwrap();
    r.forget(&[]);
    assert_eq!(r.want_again(tables, at), Ok(()));
    assert_eq!(r.place(tables), Some(at));
    assert_eq!(r.want_again(tables, at), Err(Error::Conflict));
    r.want(other).unwrap();
    assert_ne!(r.place(other).unwrap().offset, at.offset);
    // Without that it lands behind the one that is held.
    r.forget(&[]);
    r.want(tables).unwrap();
    assert_ne!(r.place(tables), Some(at));
}

#[test]
fn a_program_cannot_make_endless_ranges() {
    let mut space = Space::new(47).unwrap();
    let count = (1..).take_while(|i| space.reserve(i * STEP, PAGE).is_ok()).count();
    assert!(count < RANGES);
    space.free(STEP, PAGE).unwrap();
}

/// Size, then offsets. The numbers are from a C compiler for x64, fed with the
/// declarations that Microsoft shows in its documentation.
macro_rules! layout {
    ($kind:ty, $size:expr $(, $field:ident = $at:expr)*) => {
        assert_eq!(std::mem::size_of::<$kind>(), $size, stringify!($kind));
        $(assert_eq!(std::mem::offset_of!($kind, $field), $at, stringify!($kind.$field));)*
    };
}

#[test]
fn layouts_match_the_published_interface() {
    use memory::abi::*;
    layout!(Query, 48, process = 40);
    layout!(Segments, 40, stride = 32);
    layout!(Segment, 96, cpu = 40, invalid_ranges = 56, protected_start = 64, firmware_ranges = 92);
    layout!(MmuCaps, 24, levels = 16);
    layout!(memory::abi::Level, 20);
    layout!(SetRoot, 32, table = 8, entries = 24);
    layout!(AllocationInfo, 88, size = 16, segments = 44, handle = 56, flags2 = 84);
    layout!(CreateAllocation, 40, flags = 32);
    layout!(Transfer, 64, target_table = 56);
    layout!(Fill, 40, target = 32);
    layout!(UpdateTable, 104, entries = 32, flags = 52, process = 72, first_address = 96);
    layout!(Flush, 40);
    layout!(MapAperture, 56, list_offset = 52);
    layout!(UnmapAperture, 48, dummy = 40);
    layout!(Paging, 320, progress = 32, work = 40, context = 296, written = 312);
}

#[test]
fn entries_say_where_and_how() {
    use memory::abi::{Entry, Physical, SegmentId};
    let at = Physical::card(Place { segment: 2, offset: 0x5000 }).unwrap();
    assert_eq!(Entry::page(at, true, true), Some(Entry { flags: 1 | 3 << 5, address: 5 }));
    assert_eq!(Entry::page(at, false, false), Some(Entry { flags: 1 | 1 << 3 | 1 << 4 | 3 << 5, address: 5 }));
    let system = Physical::computer(0x1000);
    assert_eq!(Entry::page(system, true, true), Some(Entry { flags: 1 | 1 << 2, address: 1 }));
    assert_eq!(Entry::table(Physical::card(Place { segment: 31, offset: 0 }).unwrap()), None, "five bits only");
    assert_eq!(Entry::table(Physical::computer(0x800)), None);
    assert_eq!((Entry::INVALID.flags, Entry::EMPTY.flags), (0, 2));
    assert_eq!(Physical::card(Place { segment: u32::MAX, offset: 0 }), None);

    // The first segment of the card is not the memory of the computer.
    let mut memory = Memory::new(vec![Segment { heap: Heap::new(16 * PAGE), aperture: false }]);
    let id = memory.create(PAGE, PAGE, &[0]).unwrap();
    memory.want(id).unwrap();
    let place = memory.place(id).unwrap();
    assert_eq!(place.segment, 0);
    assert_eq!(SegmentId::card(0).unwrap().index(), Some(0));
    assert_eq!(SegmentId::COMPUTER.index(), None);
    let entry = Entry::page(Physical::card(place).unwrap(), true, true).unwrap();
    assert_eq!((entry.flags >> 5 & 31, entry.flags & 1 << 2), (1, 0));
}

#[test]
fn free_addresses_are_found_beside_unaligned_ones() {
    let mut space = Space::new(40).unwrap();
    space.reserve(STEP, PAGE).unwrap();
    // Begins before the next aligned address, and covers it.
    space.reserve(STEP + 2 * PAGE, STEP).unwrap();
    let at = space.find(PAGE, PAGE, 0, 0).unwrap();
    assert_eq!(at, 3 * STEP);
    space.reserve(at, PAGE).unwrap();
}

#[test]
fn entries_only_say_what_the_card_knows() {
    use memory::abi::{can, Entry, Physical};
    let entry = Entry::page(Physical::computer(7 * PAGE), false, false).unwrap();
    assert_eq!((entry.flags, entry.address), (1 | 4 | 8 | 16, 7));
    assert_eq!(entry.fit(!0), entry);
    assert_eq!(entry.fit(can::READ_ONLY).flags, 1 | 8);
    assert_eq!(entry.fit(can::COHERENT | can::NO_EXECUTE).flags, 1 | 4 | 16);
    assert_eq!((Entry::EMPTY.fit(can::ZERO), Entry::EMPTY.fit(0)), (Entry::EMPTY, Entry::INVALID));
}
