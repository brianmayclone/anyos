// SPDX-License-Identifier: MIT
//! Graphics memory of Windows display drivers on a modelled card: it walks page
//! tables, and it remembers an entry until it is told to forget it.
//!     rustc --edition 2021 --test tests/drivers/nt/wddm_paging.rs -o build/wddm-paging && build/wddm-paging
extern crate alloc;
#[path = "../../../drivers/nt/wddm/memory/mod.rs"]
#[allow(dead_code)]
mod memory;

use memory::{abi::*, heap::Heap, paging::*, residency, residency::Memory, space::*, tables, tables::*, Error, PAGE};
use std::{cell::RefCell, collections::HashMap};

const LEVELS: [(u32, u64); 3] = [(4, PAGE), (6, PAGE), (12, PAGE)];
const BITS: u32 = 34;
/// Tables lie in segment 1, after the 40 pages for programs in segment 0.
const TABLES: u32 = 1;
/// What the driver writes into new memory of its own
const FRESH: u32 = 1;

type Page = (Option<u32>, u64);

fn page(at: Physical) -> Page {
    (at.segment().index(), at.offset() / PAGE)
}

#[derive(Default)]
struct Card {
    roots: HashMap<Option<u32>, Page>,
    entries: HashMap<(Page, u32), Entry>,
    /// Letter in each page
    content: HashMap<Page, u32>,
    remembered: RefCell<HashMap<(Option<u32>, u64), Option<Entry>>>,
    /// Tables on the way, by space, level and the part of the address above them
    ways: RefCell<HashMap<(Option<u32>, usize, u64), Page>>,
    aperture: HashMap<u64, u64>,
}

impl Card {
    fn target(entry: Entry) -> Page {
        ((entry.flags >> 5 & 31).checked_sub(1).map(|s| s as u32), entry.address)
    }

    fn walk(&self, space: Option<u32>, address: u64) -> Option<Entry> {
        *self.remembered.borrow_mut().entry((space, address / PAGE)).or_insert_with(|| {
            let mut table = self.roots[&space];
            for level in (0..3).rev() {
                let shift = 12 + LEVELS[..level].iter().map(|l| l.0).sum::<u32>();
                let index = (address >> shift) as u32 & ((1 << LEVELS[level].0) - 1);
                if let Some(next) = self.ways.borrow().get(&(space, level, address >> shift)).filter(|_| level > 0) {
                    table = *next;
                    continue;
                }
                let entry = *self.entries.get(&(table, index)).expect("the card follows what was never written");
                if entry.flags & 3 == 0 {
                    return None;
                }
                if level == 0 {
                    return Some(entry);
                }
                table = *self.ways.borrow_mut().entry((space, level, address >> shift)).or_insert(Self::target(entry));
            }
            None
        })
    }

    /// The page behind an address. Those of the computer are never named by their
    /// place in the aperture.
    fn find(&self, space: Option<u32>, address: u64) -> Option<Page> {
        let entry = self.walk(space, address)?;
        assert_eq!(entry.flags & 1, 1);
        let page = Self::target(entry);
        assert_ne!(page.0, Some(2));
        Some(page)
    }

    fn run(&mut self, operations: &[Operation], pages: &HashMap<u32, Vec<u64>>) {
        for operation in operations {
            match operation {
                Operation::Update { level, table, address, first, count, entries, of, .. } => {
                    let shift = 12 + LEVELS[..*level].iter().map(|l| l.0).sum::<u32>();
                    assert_eq!((address >> shift) as u32 & ((1 << LEVELS[*level].0) - 1), *first);
                    for i in 0..*count {
                        // What it says about the allocation has to fit what it points to.
                        let entry = entries.get(i).unwrap();
                        if let Some((id, offset)) = of.filter(|_| entry.flags & 1 != 0) {
                            let page = Self::target(entry);
                            let index = (offset / PAGE + u64::from(i)) as usize;
                            assert!(page.0.is_some() || page.1 == pages[&id][index]);
                        }
                        self.entries.insert((page(*table), first + i), entries.get(i).unwrap());
                    }
                }
                Operation::Flush { space, start, end } => {
                    let gone = |k: &(Option<u32>, u64)| k.0 == *space && (start / PAGE..end / PAGE).contains(&k.1);
                    self.remembered.borrow_mut().retain(|k, _| !gone(k));
                    self.ways.borrow_mut().retain(|(s, level, part), _| {
                        let shift = 12 + LEVELS[..*level].iter().map(|l| l.0).sum::<u32>();
                        s != space || (part + 1) << shift <= *start || part << shift >= *end
                    });
                }
                Operation::Copy { bytes, source, target, .. } => {
                    for at in (0..*bytes).step_by(PAGE as usize) {
                        let letter = self.content[&self.find(None, source + at).unwrap()];
                        let to = self.find(None, target + at).unwrap();
                        self.content.insert(to, letter);
                    }
                }
                Operation::Clear { bytes, target, .. } => {
                    for at in (0..*bytes).step_by(PAGE as usize) {
                        let to = self.find(None, target + at).unwrap();
                        self.content.insert(to, 0);
                    }
                }
                Operation::Attach { allocation, at, bytes } => {
                    for i in 0..bytes / PAGE {
                        assert!(self.aperture.insert(at.offset / PAGE + i, pages[allocation][i as usize]).is_none());
                    }
                }
                Operation::Detach { at, bytes, .. } => {
                    (0..bytes / PAGE).for_each(|i| assert!(self.aperture.remove(&(at.offset / PAGE + i)).is_some()));
                }
                Operation::Residency { .. } => {}
                Operation::Init { allocation, address, .. } => {
                    for i in 0..pages[allocation].len() as u64 {
                        let to = self.find(None, address + i * PAGE).unwrap();
                        self.content.insert(to, FRESH);
                    }
                }
                Operation::Context { address, bytes, private, .. } => {
                    for i in 0..bytes / PAGE {
                        let to = self.find(None, address + i * PAGE).unwrap();
                        self.content.insert(to, *private as u32);
                    }
                }
            }
        }
    }
}

struct Books {
    memory: Memory,
    bytes: HashMap<u32, u64>,
    pages: HashMap<u32, Vec<u64>>,
    spaces: Vec<(Space, Tables)>,
}

impl Book for Books {
    fn bytes(&self, allocation: u32) -> Option<u64> {
        self.bytes.get(&allocation).copied()
    }
    fn page(&self, allocation: u32, index: u64) -> Option<u64> {
        Some(self.pages.get(&allocation)?.get(index as usize)? * PAGE)
    }
    fn uses(&self, allocation: u32) -> Vec<(u32, Range)> {
        let all = self.spaces.iter().enumerate();
        all.flat_map(|(i, s)| s.0.uses(allocation).map(move |r| (i as u32, *r))).collect()
    }
    fn leaves(&self, space: Option<u32>, at: u64, end: u64) -> memory::Result<Vec<tables::Update>> {
        self.spaces[space.unwrap() as usize].1.leaves(at, end)
    }
    fn aperture(&self, segment: u32) -> bool {
        segment == 2
    }
    fn physical(&self, allocation: u32) -> bool {
        allocation % 2 == 0
    }
    fn table(&self, place: Place) -> Option<Physical> {
        Physical::card(place)
    }
}

fn levels() -> Vec<tables::Level> {
    LEVELS.map(|(index_bits, bytes)| tables::Level { index_bits, bytes }).to_vec()
}

#[test]
fn programs_always_see_their_own_memory() {
    for seed in 1..25u64 {
        let mut state = seed * 0x9e37_79b9;
        let mut random = |limit: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % limit
        };
        let room = RefCell::new(Heap::new(4096 * PAGE));
        let make = |bytes| Ok(Place { segment: TABLES, offset: room.borrow_mut().take(bytes, PAGE)? });
        let undo = |place: Place, bytes| room.borrow_mut().give(place.offset, bytes).unwrap();
        let segment = |pages, aperture| residency::Segment { heap: Heap::new(pages * PAGE), aperture };
        let mut card = Card::default();
        let mut books = Books {
            memory: Memory::new(vec![segment(40, false), segment(0, false), segment(12, true)]),
            bytes: HashMap::new(),
            pages: HashMap::new(),
            spaces: Vec::new(),
        };
        for space in 0..2 {
            let root = make(PAGE).unwrap();
            card.roots.insert(Some(space), page(Physical::card(root).unwrap()));
            let tables = Tables::new(&levels(), BITS, root).unwrap();
            card.run(&[empty(&tables, Some(space), &books).unwrap()], &books.pages);
            books.spaces.push((Space::new(BITS).unwrap(), tables));
        }
        let root = make(PAGE).unwrap();
        card.roots.insert(None, page(Physical::card(root).unwrap()));
        // A small window, so that most copies need several rounds.
        let (pager, made) = Pager::new(&levels(), BITS, root, 1 << 30, (5 * PAGE, 0), make, undo).unwrap();
        card.run(&[empty(pager.tables(), None, &books).unwrap()], &books.pages);
        card.run(&pointers(pager.tables(), &made, None, &books).unwrap(), &books.pages);

        let mut letters: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut wanted: HashMap<u32, u32> = HashMap::new();
        let (mut letter, mut next_page) = (10, 1);
        for _ in 0..1_500 {
            let mut ids: Vec<u32> = letters.keys().copied().collect();
            ids.sort();
            let id = if ids.is_empty() { 0 } else { ids[random(ids.len() as u64) as usize] };
            match random(10) {
                0 if ids.len() < 12 => {
                    let count = 1 + random(12);
                    let allowed = [&[0u32][..], &[0, 2], &[2]][random(3) as usize];
                    let id = books.memory.create(count * PAGE, PAGE, allowed).unwrap();
                    books.bytes.insert(id, count * PAGE);
                    // Pages of the computer lie anywhere.
                    let pages: Vec<u64> = (0..count).map(|i| (next_page + i) * 7919 % 100_003).collect();
                    next_page += count;
                    pages.iter().for_each(|p| assert!(card.content.insert((None, *p), 0).is_none()));
                    books.pages.insert(id, pages);
                    letters.insert(id, vec![0; count as usize]);
                    wanted.insert(id, 0);
                }
                1 | 2 if id != 0 => {
                    // A part of it, in one of the programs
                    let count = letters[&id].len() as u64;
                    let first = random(count);
                    let size = (1 + random(count - first)) * PAGE;
                    let number = random(2) as u32;
                    let (space, tables) = &mut books.spaces[number as usize];
                    // Often across the end of a table
                    let at = space.find(size + 16 * PAGE, PAGE, random(1 << 24), 0).unwrap() + random(16) * PAGE;
                    space.reserve(at, size).unwrap();
                    let what = What::Memory { allocation: id, offset: first * PAGE, write: true, execute: false, protection: 0 };
                    space.set(at, size, what, books.memory.size(id).unwrap()).unwrap();
                    let made = tables.cover(at, at + size, make, undo).unwrap();
                    let mut list = pointers(&books.spaces[number as usize].1, &made, Some(number), &books).unwrap();
                    let range = Range { start: at, size, what };
                    view(&mut list, &books, Some(number), &range, books.memory.place(id)).unwrap();
                    card.run(&list, &books.pages);
                }
                3..=5 if id != 0 => match books.memory.want(id) {
                    Ok(steps) => {
                        card.run(&pager.operations(&steps, &books).unwrap(), &books.pages);
                        *wanted.get_mut(&id).unwrap() += 1;
                    }
                    Err(e) => assert_eq!(e, Error::NoSpace),
                },
                6 | 7 if id != 0 && wanted[&id] > 0 => {
                    books.memory.release(id).unwrap();
                    *wanted.get_mut(&id).unwrap() -= 1;
                }
                8 if id != 0 && random(4) == 0 => {
                    let steps = books.memory.end(id).unwrap();
                    card.run(&pager.operations(&steps, &books).unwrap(), &books.pages);
                    for (space, range) in books.uses(id) {
                        assert_eq!(card.find(Some(space), range.start), None, "still visible");
                        let (ranges, tables) = &mut books.spaces[space as usize];
                        ranges.free(range.start, range.size).unwrap();
                        let (low, high) = ranges.gap(range.start).unwrap();
                        let (updates, gone) = tables.drop_empty(low, high).unwrap();
                        let list = pointers(&books.spaces[space as usize].1, &updates, Some(space), &books).unwrap();
                        card.run(&list, &books.pages);
                        for (place, bytes) in gone {
                            let old = page(Physical::card(place).unwrap());
                            card.entries.retain(|(table, _), _| *table != old);
                            undo(place, bytes);
                        }
                        assert_eq!(card.find(Some(space), range.start), None, "follows a table that is gone");
                    }
                    (letters.remove(&id), wanted.remove(&id), books.bytes.remove(&id));
                    books.pages.remove(&id).unwrap().iter().for_each(|p| assert!(card.content.remove(&(None, *p)).is_some()));
                }
                // The driver fills all of it, as far as the windows reach.
                9 if id != 0 && random(3) == 0 && books.memory.place(id).is_some() => {
                    let (at, bytes) = (books.memory.place(id).unwrap(), books.bytes[&id]);
                    let shown = pager.show(&books, id, at);
                    if bytes > 10 * PAGE {
                        assert_eq!(shown, Err(Error::NoSpace));
                        continue;
                    }
                    let (address, mut list) = shown.unwrap();
                    letter += 1;
                    let new = random(2) == 0;
                    list.push(if new {
                        Operation::Init { allocation: id, at, address }
                    } else {
                        Operation::Context { address, bytes, private: letter.into(), private_bytes: 8 }
                    });
                    card.run(&list, &books.pages);
                    letters.get_mut(&id).unwrap().fill(if new { FRESH } else { letter });
                }
                // A program draws.
                _ => {
                    let uses = books.uses(id);
                    if uses.is_empty() || books.memory.place(id).is_none() {
                        continue;
                    }
                    let (space, range) = uses[random(uses.len() as u64) as usize];
                    let i = random(range.size / PAGE);
                    letter += 1;
                    let to = card.find(Some(space), range.start + i * PAGE).unwrap();
                    card.content.insert(to, letter);
                    let What::Memory { offset, .. } = range.what else { panic!() };
                    letters.get_mut(&id).unwrap()[(offset / PAGE + i) as usize] = letter;
                }
            }
            // Beside what is mapped, the card must find nothing.
            for (i, (space, _)) in books.spaces.iter().enumerate() {
                let near = space.uses(id).next().map_or(0, |r| r.start);
                let address = near ^ PAGE << random(u64::from(BITS) - 12);
                if space.at(address).is_none() {
                    assert_eq!(card.find(Some(i as u32), address), None);
                    card.remembered.borrow_mut().remove(&(Some(i as u32), address / PAGE));
                }
            }
            for (&id, letters) in &letters {
                for (space, range) in books.uses(id) {
                    let What::Memory { offset, .. } = range.what else { panic!() };
                    for i in 0..range.size / PAGE {
                        let found = card.find(Some(space), range.start + i * PAGE);
                        assert_eq!(found.is_some(), books.memory.place(id).is_some());
                        if let Some(found) = found {
                            assert_eq!(card.content[&found], letters[(offset / PAGE + i) as usize]);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn books_that_do_not_fit_are_refused() {
    let books = Books { memory: Memory::new(vec![]), bytes: HashMap::new(), pages: HashMap::new(), spaces: vec![] };
    let root = Place { segment: 0, offset: 0 };
    let mut next = 0;
    let mut make = |_| {
        next += PAGE;
        Ok(Place { segment: 0, offset: next })
    };
    for window in [0, 5, 1 << 31] {
        assert!(Pager::new(&levels(), BITS, root, 1 << 30, (window, 0), &mut make, |_, _| ()).is_err());
    }
    let (pager, _) = Pager::new(&levels(), BITS, root, 1 << 30, (PAGE, 0), &mut make, |_, _| ()).unwrap();
    let steps = [residency::Step::Clear { allocation: 1, to: root }];
    assert_eq!(pager.operations(&steps, &books), Err(Error::Invalid), "no such allocation");
    assert_eq!(pager.operations(&[residency::Step::Gone { allocation: 1 }], &books), Ok(vec![]));
}
