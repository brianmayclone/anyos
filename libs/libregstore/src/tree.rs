// SPDX-License-Identifier: MIT
//! Records in the order of their keys. Changes that belong together first find
//! every page they need, then work without a way to fail.
use crate::{
    cache::Memory,
    page::{self, CHAIN, CHAINED, HEADER, PAGE, TREE},
    store::{KEY_LIMIT, VALUE_LIMIT},
    Error, Result, Store,
};
use alloc::{vec, vec::Vec};

/// A larger record keeps its data in pages of its own.
const INSIDE: usize = 1000;
/// Data of a chain follows the number of its next page.
const FROM: usize = HEADER + 4;
const LOAD: usize = PAGE - FROM;
const DEPTH: usize = 16;

/// Data of a record
#[derive(Clone, Copy, Debug)]
pub enum Data<'a> {
    Here(&'a [u8]),
    Chain { bytes: usize, first: u32 },
}
impl Data<'_> {
    pub fn len(&self) -> usize {
        match self {
            Data::Here(b) => b.len(),
            Data::Chain { bytes, .. } => *bytes,
        }
    }
}

type Path = Vec<(u32, usize)>;
/// Data for a record, or its removal
pub type Change<'a> = (&'a [u8], Option<&'a [u8]>);

fn pages_outside(key: &[u8], data: &[u8]) -> usize {
    if page::needs(key.len(), data.len()) > INSIDE { data.len().div_ceil(LOAD) } else { 0 }
}

impl<M: Memory> Store<M> {
    /// The pages from the root to the leaf where the key belongs, each with
    /// the place in it, and whether the key is there
    fn path(&self, key: &[u8]) -> Result<(Path, bool)> {
        let mut path = Path::new();
        let mut number = self.root;
        let mut b = self.page(number, TREE)?;
        loop {
            let level = page::level(b);
            if level == 0 {
                let found = page::find(b, key);
                path.push((number, found.unwrap_or_else(|i| i)));
                return Ok((path, found.is_ok()));
            }
            if path.len() >= DEPTH {
                return Err(Error::Damaged);
            }
            let at = page::below(b, key);
            path.push((number, at));
            (number, b) = self.child(b, at)?;
        }
    }
    fn child(&self, b: &page::Bytes, at: usize) -> Result<(u32, &page::Bytes)> {
        let (number, age) = page::child(b, at);
        let below = self.page(number, TREE)?;
        if page::level(below) + 1 != page::level(b) || page::generation(below) as u32 != age {
            return Err(Error::Damaged);
        }
        Ok((number, below))
    }
    fn data_at(&self, number: u32, at: usize) -> Result<Data<'_>> {
        let (length, inside) = page::data(self.page(number, TREE)?, at);
        if length & CHAINED == 0 {
            return Ok(Data::Here(inside));
        }
        let bytes = page::get32(inside, 0) as usize;
        if bytes > VALUE_LIMIT { Err(Error::Damaged) } else { Ok(Data::Chain { bytes, first: page::get32(inside, 4) }) }
    }

    pub fn get(&self, key: &[u8]) -> Result<Option<Data<'_>>> {
        let (path, found) = self.path(key)?;
        let (leaf, at) = path[path.len() - 1];
        if found { self.data_at(leaf, at).map(Some) } else { Ok(None) }
    }
    /// The first record with this key or a later one
    pub fn seek(&self, key: &[u8]) -> Result<Option<(&[u8], Data<'_>)>> {
        let (mut path, _) = self.path(key)?;
        loop {
            let Some((number, at)) = path.pop() else { return Ok(None) };
            let b = self.page(number, TREE)?;
            if page::level(b) == 0 {
                if at < page::count(b) {
                    // A damaged branch can lead to a page with earlier keys.
                    // Going back would let a caller search forever.
                    let found = page::key(b, at);
                    if found < key {
                        return Err(Error::Damaged);
                    }
                    return Ok(Some((found, self.data_at(number, at)?)));
                }
            } else if at + 1 < page::count(b) {
                path.push((number, at + 1));
                let (mut number, mut b) = self.child(b, at + 1)?;
                while page::level(b) > 0 {
                    path.push((number, 0));
                    (number, b) = self.child(b, 0)?;
                }
                path.push((number, 0));
            }
        }
    }
    /// The pages with the first `bytes` of a chain
    fn chain(&self, bytes: usize, first: u32) -> Result<Vec<u32>> {
        let mut pages = Vec::new();
        let mut next = first;
        for _ in 0..bytes.div_ceil(LOAD) {
            pages.push(next);
            next = page::get32(self.page(next, CHAIN)?, HEADER);
        }
        Ok(pages)
    }
    /// Copies data from `from` on. The number of bytes copied
    pub fn read(&self, data: &Data, from: usize, out: &mut [u8]) -> Result<usize> {
        let n = out.len().min(data.len().saturating_sub(from));
        match *data {
            Data::Here(b) => out[..n].copy_from_slice(&b[from..from + n]),
            Data::Chain { bytes, first } if n > 0 => {
                debug_assert!(from + n <= bytes);
                for (i, number) in self.chain(from + n, first)?.into_iter().enumerate() {
                    let (start, stop) = ((i * LOAD).max(from), ((i + 1) * LOAD).min(from + n));
                    if start < stop {
                        let at = FROM + start - i * LOAD;
                        out[start - from..stop - from]
                            .copy_from_slice(&self.page(number, CHAIN)?[at..at + stop - start]);
                    }
                }
            }
            _ => {}
        }
        Ok(n)
    }
    /// Whether these are the bytes of a record
    pub fn holds(&self, data: &Data, wanted: &[u8]) -> Result<bool> {
        if data.len() != wanted.len() {
            return Ok(false);
        }
        match *data {
            Data::Here(b) => Ok(b == wanted),
            Data::Chain { bytes, first } => {
                for (number, part) in self.chain(bytes, first)?.into_iter().zip(wanted.chunks(LOAD)) {
                    if self.page(number, CHAIN)?[FROM..FROM + part.len()] != *part {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
        }
    }

    /// Sets and removes records, all or none: every page and all memory that
    /// this can need is there before the first change. Those to set come
    /// first. `removal`: may take the last free pages of the file
    pub fn apply(&mut self, changes: &[Change], removal: bool) -> Result<()> {
        let long = |data: &[u8]| data.len() > VALUE_LIMIT;
        if changes.iter().any(|(key, data)| key.is_empty() || key.len() > KEY_LIMIT || data.is_some_and(long)) {
            return Err(Error::TooLong);
        }
        self.load_map()?;
        let (more, pages) = self.survey(changes)?;
        self.prepare(more, removal, &pages)?;
        for (key, data) in changes {
            match data {
                Some(data) => self.set(key, data)?,
                None => self.clear(key)?,
            }
        }
        Ok(())
    }
    pub fn put(&mut self, key: &[u8], data: &[u8]) -> Result<()> { self.apply(&[(key, Some(data))], false) }
    /// False if there is no such record
    pub fn remove(&mut self, key: &[u8]) -> Result<bool> {
        let there = self.get(key)?.is_some();
        if there {
            self.apply(&[(key, None)], true)?;
        }
        Ok(there)
    }
    /// How many new pages the changes can take, and which ones they use
    fn survey(&self, changes: &[Change]) -> Result<(usize, Vec<u32>)> {
        let (mut more, mut paths, mut chains) = (0, Vec::new(), Vec::new());
        // The most that all together add to one leaf, and to a page above
        let growth: usize = changes
            .iter()
            .filter_map(|(key, data)| data.map(|data| page::needs(key.len(), data.len()).min(INSIDE + KEY_LIMIT)))
            .sum();
        let links = changes.len() * page::needs(KEY_LIMIT, page::LINK);
        for (key, data) in changes {
            let (path, found) = self.path(key)?;
            if found {
                let (leaf, at) = path[path.len() - 1];
                if let Data::Chain { bytes, first } = self.data_at(leaf, at)? {
                    chains.extend(self.chain(bytes, first)?);
                }
            }
            if let Some(data) = data {
                more += pages_outside(key, data);
                let mut needed = growth;
                let mut splits = 0;
                for (number, _) in path.iter().rev() {
                    if page::room(self.page(*number, TREE)?) >= needed {
                        break;
                    }
                    (splits, needed) = (splits + 1, links);
                }
                more += splits + usize::from(splits == path.len());
            }
            paths.extend(path.iter().map(|(number, _)| *number));
        }
        paths.sort_unstable();
        paths.dedup();
        for number in &paths {
            more += usize::from(page::generation(self.page(*number, TREE)?) != self.generation);
        }
        paths.extend(chains);
        paths.sort_unstable();
        Ok((more, paths))
    }

    /// Copies the pages of the path that belong to an older state.
    fn own(&mut self, path: &mut Path) {
        for i in 0..path.len() {
            let former = path[i].0;
            let bytes = *self.cache.get(former).expect("on the path");
            if page::generation(&bytes) == self.generation {
                continue;
            }
            let number = self.take();
            let generation = self.generation;
            let b = self.cache.get_mut(number).expect("just taken");
            *b = bytes;
            page::put32(&mut b[..], 4, number);
            page::put64(&mut b[..], 16, generation);
            path[i].0 = number;
            if i == 0 {
                self.root = number;
            } else {
                let (above, at) = path[i - 1];
                page::set_child(self.edit(above), at, &page::link(number, generation));
            }
            self.leave(former);
        }
    }
    fn edit(&mut self, number: u32) -> &mut page::Bytes { self.cache.get_mut(number).expect("in memory") }

    fn set(&mut self, key: &[u8], data: &[u8]) -> Result<()> {
        let (mut path, found) = self.path(key)?;
        let (leaf, at) = path[path.len() - 1];
        let mut former = Vec::new();
        if found {
            match self.data_at(leaf, at)? {
                Data::Here(b) if b == data => return Ok(()),
                Data::Here(_) => {}
                Data::Chain { bytes, first } => former = self.chain(bytes, first)?,
            }
        }
        self.own(&mut path);
        former.into_iter().for_each(|p| self.leave(p));
        let mut link = [0u8; 8];
        let (length, inside) = if pages_outside(key, data) > 0 {
            page::put32(&mut link, 0, data.len() as u32);
            let first = self.write_chain(data);
            page::put32(&mut link, 4, first);
            (CHAINED, &link[..])
        } else {
            (data.len() as u32, data)
        };
        let (leaf, at) = path[path.len() - 1];
        if found {
            page::remove(self.edit(leaf), at);
        }
        self.insert(path, key, length, inside);
        Ok(())
    }
    fn write_chain(&mut self, data: &[u8]) -> u32 {
        let pages: Vec<u32> = data.chunks(LOAD).map(|_| self.take()).collect();
        let generation = self.generation;
        for (i, part) in data.chunks(LOAD).enumerate() {
            let b = self.edit(pages[i]);
            page::format(b, pages[i], CHAIN, 0, generation);
            page::put32(&mut b[..], HEADER, pages.get(i + 1).copied().unwrap_or(0));
            b[FROM..FROM + part.len()].copy_from_slice(part);
        }
        pages[0]
    }

    /// Puts a record at the end of the path. Full pages split, up to the root.
    fn insert(&mut self, mut path: Path, key: &[u8], length: u32, inside: &[u8]) {
        let mut key = key.to_vec();
        let mut record: Vec<u8> = inside.to_vec();
        let mut length = length;
        while let Some((number, at)) = path.pop() {
            if page::insert(self.edit(number), at, &key, length, &record) {
                return;
            }
            let right = self.split(number, at);
            let left = page::count(self.edit(number));
            let (target, place) = if at > left || (at == left && page::count(self.edit(right)) == 0) {
                (right, at - left)
            } else {
                (number, at)
            };
            let fits = page::insert(self.edit(target), place, &key, length, &record);
            assert!(fits, "half a page has room for one record");
            let above = page::key(self.edit(right), 0).to_vec();
            let level = page::level(self.edit(right));
            if level > 0 {
                self.first_without_key(right);
            }
            let link = page::link(right, self.generation);
            if path.is_empty() {
                let (root, generation) = (self.take(), self.generation);
                let b = self.edit(root);
                page::format(b, root, TREE, level + 1, generation);
                page::insert(b, 0, &[], 8, &page::link(number, generation));
                page::insert(b, 1, &above, 8, &link);
                self.root = root;
                return;
            }
            let last = path.len() - 1;
            path[last].1 += 1;
            (key, record, length) = (above, link.to_vec(), 8);
        }
    }
    /// Moves the later half of the records to a new page. Records that come in
    /// their order leave full pages behind.
    fn split(&mut self, number: u32, at: usize) -> u32 {
        let right = self.take();
        let generation = self.generation;
        let former = *self.edit(number);
        let n = page::count(&former);
        let mut from = n;
        if at < n {
            let half = page::used(&former) / 2;
            let mut bytes = 0;
            from = (0..n)
                .find(|i| {
                    bytes += page::needs(page::key(&former, *i).len(), page::data(&former, *i).1.len());
                    bytes >= half
                })
                .map_or(n - 1, |i| (i + 1).min(n - 1))
                .max(1);
        }
        for (page, range) in [(number, 0..from), (right, from..n)] {
            let b = self.edit(page);
            page::format(b, page, TREE, page::level(&former), generation);
            for (place, i) in range.enumerate() {
                let (length, inside) = page::data(&former, i);
                page::insert(b, place, page::key(&former, i), length, inside);
            }
        }
        right
    }
    fn first_without_key(&mut self, number: u32) {
        let b = self.edit(number);
        let (page, age) = page::child(b, 0);
        page::remove(b, 0);
        page::insert(b, 0, &[], 8, &page::link(page, u64::from(age)));
    }

    fn clear(&mut self, key: &[u8]) -> Result<()> {
        let (mut path, found) = self.path(key)?;
        if !found {
            return Ok(());
        }
        let (leaf, at) = path[path.len() - 1];
        let former = match self.data_at(leaf, at)? {
            Data::Chain { bytes, first } => self.chain(bytes, first)?,
            _ => vec![],
        };
        self.own(&mut path);
        former.into_iter().for_each(|p| self.leave(p));
        while let Some((number, at)) = path.pop() {
            page::remove(self.edit(number), at);
            let b = self.edit(number);
            let (left, level) = (page::count(b), page::level(b));
            if left == 0 && path.is_empty() {
                page::format(b, number, TREE, 0, page::generation(&{ *b }));
            } else if left == 0 {
                self.leave(number);
                continue;
            } else if level > 0 && at == 0 {
                self.first_without_key(number);
            }
            break;
        }
        // A root with one page below it is not needed. The page is only
        // looked at if it is in memory, the next removal gets another chance.
        loop {
            let root = self.root;
            let b = self.edit(root);
            if page::level(b) == 0 || page::count(b) != 1 {
                return Ok(());
            }
            let below = page::child(b, 0).0;
            let former = core::mem::replace(&mut self.root, below);
            if self.cache.has(below) {
                self.leave(former);
            } else {
                self.root = former;
                return Ok(());
            }
        }
    }
}
