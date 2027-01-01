// SPDX-License-Identifier: MIT
//! Loaded PE sections remain resident until the image owner retires them.
//! Record nested holds without changing page tables or the card's lifetime.
//! A handle still denotes its section at count zero, never a later image.
use super::context;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0x5345_0000_0000);

struct Section {
    start: u64,
    end: u64,
    holds: u64,
}

#[derive(Default)]
pub(crate) struct Table {
    first: u64,
    sections: Vec<Section>,
    closed: bool,
}

impl Table {
    fn index(&self, handle: u64) -> Option<usize> {
        let offset = handle.checked_sub(self.first)?;
        (offset % 4 == 0).then_some((offset / 4) as usize)
    }

    #[cfg(test)]
    pub(super) fn count(&self, handle: u64) -> Option<u64> {
        Some(self.sections.get(self.index(handle)?)?.holds)
    }
}

/// DriverEntry receives only the checked, non-overlapping sections of its image.
/// Build the sorted lookup once. Neither lock path allocates.
pub(crate) fn bind(domain: &context::Domain, base: u64, ranges: impl Iterator<Item = (usize, usize)>) {
    let mut sections = Vec::new();
    for (from, to) in ranges {
        let (Some(start), Some(end)) = (base.checked_add(from as u64), base.checked_add(to as u64)) else {
            return;
        };
        if start >= end || sections.try_reserve(1).is_err() {
            return;
        }
        sections.push(Section { start, end, holds: 0 });
    }
    sections.sort_unstable_by_key(|s| s.start);
    let bytes = sections.len() as u64 * 4;
    let Ok(first) = NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(bytes)) else {
        return;
    };
    let mut table = domain.sections.lock();
    if !domain.dead() && !table.closed && table.sections.is_empty() {
        table.first = first;
        table.sections = sections;
    }
}

pub(crate) fn end(domain: &context::Domain) {
    let mut table = domain.sections.lock();
    table.closed = true;
    let sections = core::mem::take(&mut table.sections);
    drop(table);
    drop(sections);
}

pub(super) extern "win64" fn lock(address: u64) -> u64 {
    let Some(domain) = context::domain() else { return 0 };
    let mut table = domain.sections.lock();
    if domain.dead() {
        return 0;
    }
    let index = table.sections.partition_point(|s| s.end <= address);
    let Some(section) = table.sections.get_mut(index) else {
        return 0;
    };
    if address < section.start {
        return 0;
    }
    section.holds = section.holds.saturating_add(1);
    table.first + index as u64 * 4
}

fn adjust(handle: u64, acquire: bool) {
    let Some(domain) = context::domain() else { return };
    let mut table = domain.sections.lock();
    if domain.dead() {
        return;
    }
    let Some(index) = table.index(handle) else { return };
    let Some(section) = table.sections.get_mut(index) else {
        return;
    };
    section.holds = if acquire {
        section.holds.saturating_add(1)
    } else {
        section.holds.saturating_sub(1)
    };
}

pub(crate) extern "win64" fn by_handle(handle: u64) {
    adjust(handle, true);
}

pub(super) extern "win64" fn unlock(handle: u64) {
    adjust(handle, false);
}
