// SPDX-License-Identifier: MIT
//! Keys and values above the records.
//!
//! A path is what the registry of Windows programs uses for its files: parts
//! in ASCII, separated by `\`. The first letter of a part tells a key (`K`)
//! from a value (`V`) and from the access list of the key around it (`S`). The
//! rest is the name, with everything but letters and digits escaped. Capitals
//! and small letters name the same part; the spelling of the first one stays.
//!
//! Each key has a number that is never used again. Its records follow each
//! other in the file: number, then the part in capitals. So moving a key takes
//! two records, however much is below it.
//!
//! Calls that change something do all of it or nothing. After `Error::Missing`
//! the caller supplies the page and repeats them. It asks for `room` first.
use crate::{cache::Memory, page::get64, tree::{Change, Data}, Error, Result, Store};
use alloc::vec::Vec;

const ROOT: u64 = 1;
/// Places in `Store::numbers`
const NEXT_KEY: usize = 0;
const NEXT_VALUE: usize = 1;
/// Longest part, as in a file name
pub const PART: usize = 255;
/// Pages that one change takes at most, beside those for its data
const CHANGE: usize = 80;

/// Why a change is not possible, in the words of a file system
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    /// The entry is not there.
    Entry,
    /// A key above it is not there.
    Path,
    Exists,
    NotEmpty,
    /// The name cannot be stored.
    Name,
}
pub type Answer<T> = Result<core::result::Result<T, No>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// A key with its number and the time of its last change
    Key { number: u64, time: u64 },
    /// Bytes of a value or list
    Value { bytes: usize },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// In the spelling it was made with
    pub name: Vec<u8>,
    pub found: Found,
    /// Values are listed in the order in which they were made.
    order: u64,
}

/// Values found so far
#[derive(Default)]
pub struct Values {
    from: Vec<u8>,
    pub entries: Vec<Entry>,
}
type Record = (Vec<u8>, Vec<u8>);

fn record(number: u64, part: &[u8]) -> Vec<u8> {
    let mut key = Vec::with_capacity(8 + part.len());
    key.extend_from_slice(&number.to_be_bytes());
    key.extend(part.iter().map(u8::to_ascii_uppercase));
    key
}
/// Bytes of a record before its name: for a key number, time. For a value its
/// place in the order. Then the length of the name.
fn before(part: &[u8]) -> usize { if part.first() == Some(&b'K') { 17 } else { 9 } }
fn valid(part: &[u8]) -> bool {
    matches!(part.first(), Some(b'K' | b'V' | b'S'))
        && part.len() <= PART
        && part.iter().all(|c| c.is_ascii_graphic() && !b"\\/:*?\"<>|".contains(c))
}

pub struct Hive<M: Memory> {
    pub store: Store<M>,
}

impl<M: Memory> Hive<M> {
    pub fn create(mut store: Store<M>) -> Self {
        store.numbers[NEXT_KEY] = ROOT + 1;
        Self { store }
    }
    pub fn open(store: Store<M>) -> Result<Self> {
        if store.numbers[NEXT_KEY] <= ROOT { Err(Error::Damaged) } else { Ok(Self { store }) }
    }

    /// The beginning of a record with at most `N` bytes, and its length
    fn start<const N: usize>(&self, data: &Data) -> Result<([u8; N], usize)> {
        let mut out = [0; N];
        self.store.read(data, 0, &mut out)?;
        Ok((out, data.len()))
    }
    fn look(&self, part: &[u8], data: &Data) -> Result<Found> {
        let head = before(part);
        let (b, length) = self.start::<17>(data)?;
        let name = usize::from(b[head - 1]);
        if length < head + name || (head == 17 && length != head + name) {
            return Err(Error::Damaged);
        }
        Ok(if head == 17 {
            let (number, time) = (get64(&b, 0), get64(&b, 8));
            // A key below itself would never end.
            if number <= ROOT || number >= self.store.numbers[NEXT_KEY] {
                return Err(Error::Damaged);
            }
            Found::Key { number, time }
        } else {
            Found::Value { bytes: length - head - name }
        })
    }
    /// The number of the key at this path. The empty path is the hive.
    fn walk(&self, path: &[u8]) -> Result<Option<u64>> {
        let mut number = ROOT;
        if path.is_empty() {
            return Ok(Some(number));
        }
        for part in path.split(|c| *c == b'\\') {
            if part.first() != Some(&b'K') {
                return Ok(None);
            }
            let Some(data) = self.store.get(&record(number, part))? else { return Ok(None) };
            let Found::Key { number: next, .. } = self.look(part, &data)? else { return Ok(None) };
            number = next;
        }
        Ok(Some(number))
    }
    fn place<'a>(&self, path: &'a [u8]) -> Answer<(u64, &'a [u8])> {
        let (above, part) = match path.iter().rposition(|c| *c == b'\\') {
            Some(i) => (&path[..i], &path[i + 1..]),
            None => (&path[..0], path),
        };
        if !valid(part) {
            return Ok(Err(No::Name));
        }
        Ok(self.walk(above)?.map(|number| (number, part)).ok_or(No::Path))
    }

    pub fn find(&self, path: &[u8]) -> Answer<Found> {
        if path.is_empty() {
            return Ok(Ok(Found::Key { number: ROOT, time: 0 }));
        }
        let (number, part) = match self.place(path)? {
            Ok(place) => place,
            Err(no) => return Ok(Err(no)),
        };
        match self.store.get(&record(number, part))? {
            Some(data) => self.look(part, &data).map(Ok),
            None => Ok(Err(No::Entry)),
        }
    }
    /// Copies bytes of a value or list. How many it has in all
    pub fn read(&self, path: &[u8], from: usize, out: &mut [u8]) -> Answer<usize> {
        let (number, part) = match self.place(path)? {
            Ok(place) if place.1[0] != b'K' => place,
            Ok(_) => return Ok(Err(No::Entry)),
            Err(no) => return Ok(Err(no)),
        };
        let Some(data) = self.store.get(&record(number, part))? else { return Ok(Err(No::Entry)) };
        let Found::Value { bytes } = self.look(part, &data)? else { return Err(Error::Damaged) };
        self.store.read(&data, data.len() - bytes + from.min(bytes), out)?;
        Ok(Ok(bytes))
    }
    /// The next entry of a key from this record on, with the rest of its name
    fn next(&self, from: &[u8], kind: u8) -> Result<Option<(Vec<u8>, Entry)>> {
        let Some((key, data)) = self.store.seek(from)? else { return Ok(None) };
        if key.len() < 9 || key[..8] != from[..8] || key[8] != kind {
            return Ok(None);
        }
        let part = &key[8..];
        let found = self.look(part, &data)?;
        let head = before(part);
        let (b, _) = self.start::<{ 17 + 256 }>(&data)?;
        let name = b[head..head + usize::from(b[head - 1])].to_vec();
        if !name.eq_ignore_ascii_case(part) {
            return Err(Error::Damaged);
        }
        let mut after = key.to_vec();
        after.push(0);
        Ok(Some((after, Entry { name, found, order: if head == 9 { get64(&b, 0) } else { 0 } })))
    }
    /// The keys in a key by name, at most `most`, after the one with this part
    pub fn keys(&self, path: &[u8], after: &[u8], most: usize) -> Answer<Vec<Entry>> {
        let Some(number) = self.walk(path)? else { return Ok(Err(No::Path)) };
        let mut from = record(number, if after.is_empty() { b"K" } else { after });
        if !after.is_empty() {
            from.push(0);
        }
        let mut entries = Vec::new();
        while entries.len() < most {
            let Some((next, entry)) = self.next(&from, b'K')? else { break };
            entries.push(entry);
            from = next;
        }
        Ok(Ok(entries))
    }
    /// The values of a key in the order in which they were made. `all` keeps
    /// what was found when a page is missing, so one page after the other is
    /// enough for a long list.
    pub fn values_into(&self, path: &[u8], all: &mut Values) -> Answer<()> {
        let Some(number) = self.walk(path)? else { return Ok(Err(No::Path)) };
        if all.from.get(..8) != Some(&number.to_be_bytes()[..]) {
            *all = Values { from: record(number, b"V"), entries: Vec::new() };
        }
        while let Some((next, entry)) = self.next(&all.from, b'V')? {
            all.entries.push(entry);
            all.from = next;
        }
        all.entries.sort_by_key(|e| e.order);
        Ok(Ok(()))
    }
    pub fn values(&self, path: &[u8]) -> Answer<Vec<Entry>> {
        let mut all = Values::default();
        Ok(self.values_into(path, &mut all)?.map(|()| all.entries))
    }
    /// The record of the key around an entry, with the time of a change. That
    /// is never an earlier one.
    fn touched(&self, path: &[u8], now: u64) -> Result<Option<Record>> {
        let Some(place) = path.iter().rposition(|c| *c == b'\\') else { return Ok(None) };
        let Ok((number, part)) = self.place(&path[..place])? else { return Ok(None) };
        let key = record(number, part);
        let Some(data) = self.store.get(&key)? else { return Ok(None) };
        let (mut b, length) = self.start::<{ 17 + 256 }>(&data)?;
        if length > b.len() {
            return Err(Error::Damaged);
        }
        let time = now.max(get64(&b, 8) + 1);
        b[8..16].copy_from_slice(&time.to_le_bytes());
        Ok(Some((key, b[..length].to_vec())))
    }
    /// Sets the records in `new`, then removes those in `old`.
    fn change(&mut self, new: &[Record], old: &[Vec<u8>], removal: bool) -> Result<()> {
        let mut all: Vec<Change> = new.iter().map(|(key, data)| (&key[..], Some(&data[..]))).collect();
        all.extend(old.iter().map(|key| (&key[..], None)));
        self.store.apply(&all, removal)
    }

    /// Whether a change with so much data can begin. If not, waiting changes
    /// have to be written first.
    pub fn room(&self, bytes: usize) -> bool { self.store.room(CHANGE + bytes / 4000) }
    /// The same for the place in the file, see `Store::fits`
    pub fn fits(&self, bytes: usize) -> bool { self.store.fits(CHANGE + bytes / 4000) }

    pub fn make(&mut self, path: &[u8], now: u64) -> Answer<()> {
        let (number, part) = match self.place(path)? {
            Ok(place) if place.1[0] == b'K' => place,
            Ok(_) => return Ok(Err(No::Name)),
            Err(no) => return Ok(Err(no)),
        };
        let key = record(number, part);
        if self.store.get(&key)?.is_some() {
            return Ok(Err(No::Exists));
        }
        let mut new: Vec<Record> = self.touched(path, now)?.into_iter().collect();
        let next = self.store.numbers[NEXT_KEY];
        let mut data = next.to_le_bytes().to_vec();
        data.extend_from_slice(&now.to_le_bytes());
        data.push(part.len() as u8);
        data.extend_from_slice(part);
        new.push((key, data));
        self.change(&new, &[], false)?;
        self.store.numbers[NEXT_KEY] = next + 1;
        Ok(Ok(()))
    }
    /// Sets a value or list. `fresh`: only if there is none
    pub fn put(&mut self, path: &[u8], bytes: [&[u8]; 2], fresh: bool, now: u64) -> Answer<()> {
        let (number, part) = match self.place(path)? {
            Ok(place) if place.1[0] != b'K' => place,
            Ok(_) => return Ok(Err(No::Name)),
            Err(no) => return Ok(Err(no)),
        };
        let key = record(number, part);
        let next = self.store.numbers[NEXT_VALUE];
        let mut data = Vec::with_capacity(9 + PART + bytes[0].len() + bytes[1].len());
        match self.store.get(&key)? {
            Some(_) if fresh => return Ok(Err(No::Exists)),
            Some(former) => {
                self.look(part, &former)?;
                let (b, _) = self.start::<{ 17 + 256 }>(&former)?;
                data.extend_from_slice(&b[..9 + usize::from(b[8])]);
            }
            None => {
                data.extend_from_slice(&next.to_le_bytes());
                data.push(part.len() as u8);
                data.extend_from_slice(part);
            }
        }
        let made = get64(&data, 0) == next;
        bytes.iter().for_each(|b| data.extend_from_slice(b));
        // The same data again is no change, and the key keeps its time.
        if let Some(former) = self.store.get(&key)? {
            if self.store.holds(&former, &data)? {
                return Ok(Ok(()));
            }
        }
        let mut new: Vec<Record> = self.touched(path, now)?.into_iter().collect();
        new.push((key, data));
        self.change(&new, &[], false)?;
        if made {
            self.store.numbers[NEXT_VALUE] = next + 1;
        }
        Ok(Ok(()))
    }
    /// Removes a value, a list or a key without entries. An access list does
    /// not keep its key.
    pub fn remove(&mut self, path: &[u8], now: u64) -> Answer<()> {
        let (number, part) = match self.place(path)? {
            Ok(place) => place,
            Err(no) => return Ok(Err(no)),
        };
        let key = record(number, part);
        let Some(data) = self.store.get(&key)? else { return Ok(Err(No::Entry)) };
        let mut old = Vec::new();
        if let Found::Key { number, .. } = self.look(part, &data)? {
            let first = number.to_be_bytes();
            let mut from = first.to_vec();
            while let Some((below, _)) = self.store.seek(&from)? {
                if below[..8.min(below.len())] != first {
                    break;
                }
                if below[8..] != *b"S" {
                    return Ok(Err(No::NotEmpty));
                }
                old.push(below.to_vec());
                from = below.to_vec();
                from.push(0);
            }
        }
        old.push(key);
        let new: Vec<Record> = self.touched(path, now)?.into_iter().collect();
        self.change(&new, &old, true)?;
        Ok(Ok(()))
    }
    /// Gives a key another name or place. Everything below it stays with it.
    pub fn rename(&mut self, from: &[u8], to: &[u8], now: u64) -> Answer<()> {
        let inside = to.len() > from.len() && to[from.len()] == b'\\' && to[..from.len()].eq_ignore_ascii_case(from);
        let (a, b) = match (self.place(from)?, self.place(to)?) {
            (Err(no), _) | (_, Err(no)) => return Ok(Err(no)),
            (Ok(a), Ok(b)) if a.1[0] == b'K' && b.1[0] == b'K' && !inside => (a, b),
            _ => return Ok(Err(No::Name)),
        };
        let (old, new) = (record(a.0, a.1), record(b.0, b.1));
        let Some(data) = self.store.get(&old)? else { return Ok(Err(No::Entry)) };
        let Found::Key { .. } = self.look(a.1, &data)? else { return Err(Error::Damaged) };
        let mut moved = self.start::<16>(&data)?.0.to_vec();
        moved.push(b.1.len() as u8);
        moved.extend_from_slice(b.1);
        if old != new && self.store.get(&new)?.is_some() {
            return Ok(Err(No::Exists));
        }
        let mut records: Vec<Record> = self.touched(from, now)?.into_iter().collect();
        if let Some(place) = self.touched(to, now)? {
            if !records.contains(&place) {
                records.push(place);
            }
        }
        records.push((new, moved));
        let gone = if records[records.len() - 1].0 == old { Vec::new() } else { [old].to_vec() };
        self.change(&records, &gone, false)?;
        Ok(Ok(()))
    }
}
