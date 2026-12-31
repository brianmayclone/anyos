// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The package and its objects. Every object has a number and a kind, and lies with
//! others in a part of the package.

use crate::proto::{varint, Message};
use crate::{snappy, Error};
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::{cell::Cell, ops::Range};
use libopc::{Limits, Package};

/// Unpacked bytes of all objects together
const MOST_BYTES: usize = 256 << 20;
const MOST_OBJECTS: usize = 1_000_000;
/// Bytes that may be read beyond eight times all objects
const SPARE_WORK: usize = 64 << 20;

/// Kinds of objects that both programs use
pub mod kind {
    pub const PAGES_DOCUMENT: u32 = 10000;
    pub const PAGES_SECTION: u32 = 10011;
    pub const PAGES_MASTER: u32 = 10143;
    pub const STORAGES: [u32; 2] = [2001, 2005];
    pub const DRAWABLE_ATTACHMENT: u32 = 2003;
    pub const FOOTNOTE: u32 = 2008;
    pub const NUMBER_ATTACHMENT: u32 = 2043;
    pub const TEXT_SHAPE: u32 = 2011;
    pub const HIGHLIGHT: u32 = 2013;
    pub const LINK: u32 = 2032;
    pub const DATE: u32 = 2034;
    pub const BOOKMARK: u32 = 2035;
    pub const MERGE_FIELD: u32 = 2036;
    pub const CONTENTS_STYLE: u32 = 2026;
    pub const CONTENTS: u32 = 2240;
    pub const CONTENTS_ATTACHMENT: u32 = 2241;
    pub const SHAPE: u32 = 3004;
    pub const IMAGE: u32 = 3005;
    pub const MOVIE: u32 = 3007;
    pub const GROUP: u32 = 3008;
    /// Stands where a picture has no caption
    pub const NO_CAPTION: u32 = 3097;
    pub const CHARTS: [u32; 2] = [5000, 5021];
    pub const TABLE: u32 = 6000;
    pub const TEXT_TABLE: u32 = 6007;
    pub const METADATA: u32 = 11006;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Pages,
    Numbers,
    Keynote,
}

struct Entry {
    kind: u32,
    component: usize,
    range: Range<usize>,
    /// Only changes to an older object
    is_patch: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Object<'a> {
    pub id: u64,
    pub kind: u32,
    pub message: Message<'a>,
}

pub struct Store {
    package: Package,
    components: Vec<Vec<u8>>,
    objects: BTreeMap<u64, Entry>,
    /// Names of files with pictures by their number
    files: BTreeMap<u64, String>,
    damaged: Cell<bool>,
    /// Bytes that may still be read. A small file may name a large object many times.
    work: Cell<usize>,
}

impl Store {
    pub fn open(bytes: Vec<u8>) -> Result<Store, Error> {
        let package = Package::open(bytes, &Limits::default())?;
        let names: Vec<String> = package.names().map(String::from).collect();
        let ends = |end: &str| names.iter().any(|name| name.ends_with(end));
        if ends(".iwph") || ends(".iwpv2") {
            return Err(Error::Encrypted);
        }
        let mut store =
            Store { package, components: Vec::new(), objects: BTreeMap::new(), files: BTreeMap::new(), damaged: Cell::new(false), work: Cell::new(0) };
        let mut left = MOST_BYTES;
        // The objects lie in the package itself, or in a package inside of it.
        match names.iter().find(|name| name.ends_with("Index.zip")) {
            Some(name) => {
                let inner = Package::open(store.package.read(name)?, &Limits::default())?;
                store.take(&inner, &mut left)?;
            }
            None => {
                for name in names.iter().filter(|name| name.ends_with(".iwa")) {
                    let bytes = store.package.read(name)?;
                    store.component(&bytes, &mut left)?;
                }
            }
        }
        if store.objects.is_empty() {
            let old = ["index.xml", "index.apxl", "index.xml.gz", "index.apxl.gz"];
            let is_old = names.iter().any(|name| old.contains(&name.as_str()));
            return Err(if is_old { Error::TooOld } else { Error::NotADocument });
        }
        store.work.set((MOST_BYTES - left) * 8 + SPARE_WORK);
        let lists: Vec<u64> = store.objects.iter().filter(|(_, o)| o.kind == kind::METADATA).map(|(id, _)| *id).collect();
        for id in lists {
            let Some(list) = store.object(id) else { continue };
            // An empty name stands for a picture of the program itself, which is not in the file.
            let entries = list.message.messages(4).filter_map(|entry| {
                let name = entry.text(4).filter(|name| !name.is_empty())?;
                Some((entry.number(1)?, name))
            });
            let entries: Vec<_> = entries.collect();
            store.files.extend(entries);
        }
        Ok(store)
    }

    fn take(&mut self, package: &Package, left: &mut usize) -> Result<(), Error> {
        for name in package.names().filter(|name| name.ends_with(".iwa")) {
            self.component(&package.read(name)?, left)?;
        }
        Ok(())
    }

    fn component(&mut self, packed: &[u8], left: &mut usize) -> Result<(), Error> {
        let bytes = snappy::unpack(packed, *left)?;
        *left -= bytes.len();
        let mut rest = &bytes[..];
        while !rest.is_empty() {
            let size = varint(&mut rest).and_then(|size| usize::try_from(size).ok()).ok_or(Error::Damaged)?;
            let (head, after) = rest.split_at_checked(size).ok_or(Error::Damaged)?;
            rest = after;
            let head = Message(head);
            let id = head.number(1).ok_or(Error::Damaged)?;
            let is_patch = head.flag(3).unwrap_or(false);
            for (number, info) in head.messages(2).enumerate() {
                let (Some(kind), Some(size)) = (info.number(1), info.number(3)) else { return Err(Error::Damaged) };
                let start = bytes.len() - rest.len();
                let (_, after) = usize::try_from(size).ok().and_then(|size| rest.split_at_checked(size)).ok_or(Error::Damaged)?;
                rest = after;
                // Further messages are changes for older programs.
                if number > 0 || self.objects.get(&id).is_some_and(|old| !old.is_patch || is_patch) {
                    continue;
                }
                let kind = u32::try_from(kind).map_err(|_| Error::Damaged)?;
                let entry = Entry { kind, component: self.components.len(), range: start..bytes.len() - rest.len(), is_patch };
                self.objects.insert(id, entry);
                if self.objects.len() > MOST_OBJECTS {
                    return Err(Error::TooLarge);
                }
            }
        }
        self.components.push(bytes);
        Ok(())
    }

    pub fn app(&self) -> Option<App> {
        match self.objects.get(&1)?.kind {
            kind::PAGES_DOCUMENT => Some(App::Pages),
            // Both begin with kind 1. Only Keynote has the kinds from 3 to 25, for slides.
            1 if self.objects.values().any(|o| matches!(o.kind, 5 | 6)) => Some(App::Keynote),
            1 => Some(App::Numbers),
            _ => None,
        }
    }

    /// Counts work of about so many bytes.
    pub(crate) fn charge(&self, bytes: usize) -> Result<(), Error> {
        let left = self.work.get().checked_sub(bytes);
        self.work.set(left.unwrap_or(0));
        left.map(|_| ()).ok_or(Error::TooLarge)
    }

    /// The object with this number. Once a file has asked for far more than it holds,
    /// nothing is found any more, see [`Store::is_exhausted`].
    pub fn object(&self, id: u64) -> Option<Object<'_>> {
        let entry = self.objects.get(&id)?;
        self.charge(entry.range.len() + 16).ok()?;
        let message = Message(&self.components[entry.component][entry.range.clone()]);
        if !message.is_sound() {
            self.damaged.set(true);
        }
        Some(Object { id, kind: entry.kind, message })
    }

    /// Numbers of all objects of these kinds
    pub fn all<'a>(&'a self, kinds: &'a [u32]) -> impl Iterator<Item = u64> + 'a {
        self.objects.iter().filter(|(_, object)| kinds.contains(&object.kind)).map(|(id, _)| *id)
    }

    /// The object, if it is of one of these kinds
    pub fn of_kind(&self, id: u64, kinds: &[u32]) -> Option<Message<'_>> {
        self.object(id).filter(|object| kinds.contains(&object.kind)).map(|object| object.message)
    }

    /// Was an object broken that was asked for?
    pub fn is_damaged(&self) -> bool {
        self.damaged.get()
    }

    /// Was more asked for than a real file needs? Then what was read is not complete.
    pub fn is_exhausted(&self) -> bool {
        self.work.get() == 0
    }

    /// The name of a file with a picture by the number in a data reference
    pub fn file_name(&self, id: u64) -> Option<&str> {
        self.files.get(&id).map(String::as_str)
    }

    pub fn file(&self, id: u64) -> Option<(&str, Vec<u8>)> {
        let name = self.file_name(id)?;
        let path = self.package.names().find(|path| path.strip_suffix(name).is_some_and(|start| start.ends_with("Data/")))?;
        Some((name, self.package.read(path).ok()?))
    }
}
