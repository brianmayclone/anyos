//! Borrow package paragraphs from the Debian index for the duration of a
//! dependency resolution. Only the packages selected for installation need
//! owned metadata. In particular, dropping the index does not return hundreds
//! of thousands of small strings to the userspace free list.
use alloc::collections::{btree_map::Entry, BTreeMap};

#[derive(Default)]
struct Record<'a> {
    package: Option<&'a str>,
    matches_arch: bool,
    has_filename: bool,
    has_provides: bool,
}

pub(crate) struct PackageLookup<'a> {
    packages: BTreeMap<&'a str, &'a [u8]>,
    providers: BTreeMap<&'a str, &'a [u8]>,
}

impl<'a> PackageLookup<'a> {
    pub fn new(arch: &str, index: &'a [u8]) -> Self {
        let mut lookup = Self {
            packages: BTreeMap::new(),
            providers: BTreeMap::new(),
        };
        let mut start = 0;
        let mut offset = 0;
        let mut record = Record::default();
        for raw in index.split_inclusive(|&b| b == b'\n') {
            let line = raw.strip_suffix(b"\n").unwrap_or(raw);
            if raw == b"\n" || raw == b"\r\n" {
                lookup.insert(record, &index[start..offset]);
                record = Record::default();
                start = offset + raw.len();
            } else if let Some(value) = line.strip_prefix(b"Package: ") {
                record.package = core::str::from_utf8(value.trim_ascii()).ok();
            } else if let Some(value) = line.strip_prefix(b"Architecture: ") {
                let value = value.trim_ascii();
                record.matches_arch = value == b"all" || value == arch.as_bytes();
            } else if let Some(value) = line.strip_prefix(b"Filename: ") {
                record.has_filename = !value.trim_ascii().is_empty();
            } else if line.starts_with(b"Provides: ") {
                record.has_provides = true;
            }
            offset += raw.len();
        }
        lookup.insert(record, &index[start..]);
        lookup
    }

    fn insert(&mut self, record: Record<'a>, paragraph: &'a [u8]) {
        let Some(name) = record.package else { return };
        if !record.matches_arch || !record.has_filename || name.is_empty() {
            return;
        }
        let Entry::Vacant(slot) = self.packages.entry(name) else { return };
        slot.insert(paragraph);
        if !record.has_provides {
            return;
        }
        let mut collecting = false;
        for line in paragraph.split(|&b| b == b'\n') {
            let value = if let Some(value) = line.strip_prefix(b"Provides: ") {
                collecting = true;
                value
            } else if collecting && matches!(line.first(), Some(b' ' | b'\t')) {
                line
            } else if collecting {
                break;
            } else {
                continue;
            };
            if let Ok(value) = core::str::from_utf8(value) {
                for part in value.split([',', '|']) {
                    let Some(token) = part.split_ascii_whitespace().next() else {
                        continue;
                    };
                    let provided = token.split(':').next().unwrap_or_default();
                    if !provided.is_empty() {
                        self.providers.entry(provided).or_insert(paragraph);
                    }
                }
            }
        }
    }

    pub fn find(&self, name: &str) -> Option<&'a [u8]> {
        self.packages
            .get(name)
            .or_else(|| self.providers.get(name))
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_names_win_and_providers_keep_the_first_matching_record() {
        let data = b"Package: wrong\nArchitecture: arm64\nFilename: x\nProvides: v\n\n\
                     Package: one\r\nArchitecture: all\r\nFilename: a\r\nProvides: real,\r\n v:any (= 2)\r\n\r\n\
                     Package: two\nArchitecture: amd64\nFilename: b\nProvides: v\n\n\
                     Package: real\nArchitecture: amd64\nFilename: c";
        let lookup = PackageLookup::new("amd64", data);
        assert!(lookup.find("wrong").is_none());
        assert_eq!(lookup.find("v"), lookup.find("one"));
        assert!(lookup.find("v").unwrap().starts_with(b"Package: one"));
        assert!(lookup.find("real").unwrap().starts_with(b"Package: real"));
        assert!(lookup.find("absent").is_none());
    }
}

#[cfg(test)]
#[path = "index/tests.rs"]
mod extra_tests;
