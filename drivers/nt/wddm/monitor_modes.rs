// SPDX-License-Identifier: MIT
//! `DXGK_MONITOR_INTERFACE`: what a display driver asks about the monitor at an output while
//! it lists modes. Functions, answers and their order from Microsoft's documentation of
//! d3dkmddi.h. No call into the driver happens here.
use super::edid_modes::{self, Descriptor, Mode, Range, NOT_PREFERRED, PREFERRED};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, vec::Vec};
use core::{ptr, sync::atomic::{AtomicU64, Ordering}};

const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const UNSUPPORTED: u32 = 0xc000_00bb;
const NO_MEMORY: u32 = 0xc000_0017;
const NOT_FOUND: u32 = 0xc000_0225;
const EMPTY: u32 = 0x401e_034b;
const NO_MORE: u32 = 0x401e_034c;
const NOTHING_PREFERRED: u32 = 0x401e_031e;
const BAD_ADAPTER: u32 = 0xc01e_0002;
const KNOWN_MODE: u32 = 0xc01e_0314;
const BAD_RANGES: u32 = 0xc01e_031b;
const BAD_RANGE: u32 = 0xc01e_031c;
const BAD_MODES: u32 = 0xc01e_0321;
const BAD_MODE: u32 = 0xc01e_0322;
const BAD_DESCRIPTORS: u32 = 0xc01e_032a;
const BAD_DESCRIPTOR: u32 = 0xc01e_032b;
const NO_MONITOR: u32 = 0xc01e_0338;
/// A wrong loop in a driver ends here.
const MOST: usize = 1024;
/// The handles of one monitor: its modes, and these beside them
const DESCRIPTORS: u64 = 4;
const RANGES: u64 = 8;

struct Monitor {
    handle: u64,
    adapter: u64,
    output: u32,
    /// It is connected. A former one stays while the driver may still read its lists.
    there: bool,
    users: usize,
    /// Given out without a way to give it back
    lasting: bool,
    blocks: Box<[u8]>,
    descriptors: Vec<Box<Descriptor>>,
    range: Option<Box<Range>>,
    modes: Vec<Box<Mode>>,
    fresh: Vec<Box<Mode>>,
}
// The addresses in the descriptors lead into `blocks` of the same monitor.
unsafe impl Send for Monitor {}
static ALL: Spinlock<Vec<Monitor>> = Spinlock::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(0x4d4f_0000);

fn clean(all: &mut Vec<Monitor>) {
    all.retain(|m| m.there || m.lasting || m.users != 0);
}
/// A monitor is connected. `blocks` is what it says about itself, or nothing.
pub fn connected(adapter: u64, output: u32, blocks: &[u8]) {
    let mut all = ALL.lock();
    let same = |m: &Monitor| m.adapter == adapter && m.output == output && *m.blocks == *blocks;
    let known = all.iter().position(same);
    for (i, m) in all.iter_mut().enumerate().filter(|(_, m)| m.adapter == adapter && m.output == output) {
        m.there = Some(i) == known;
    }
    clean(&mut all);
    if known.is_some() {
        return;
    }
    let blocks: Box<[u8]> = blocks.into();
    all.push(Monitor {
        handle: NEXT.fetch_add(16, Ordering::Relaxed),
        adapter, output, there: true, users: 0, lasting: false,
        descriptors: edid_modes::descriptors(&blocks),
        range: edid_modes::range(&blocks),
        modes: edid_modes::modes(&blocks),
        fresh: Vec::new(),
        blocks,
    });
}
/// No monitor any more at this output, or at all outputs
pub fn gone(adapter: u64, output: Option<u32>) {
    let mut all = ALL.lock();
    let named = |m: &&mut Monitor| m.adapter == adapter && output.is_none_or(|o| o == m.output);
    all.iter_mut().filter(named).for_each(|m| m.there = false);
    clean(&mut all);
}
/// The driver is stopped and reads nothing any more.
pub fn end(adapter: u64) {
    ALL.lock().retain(|m| m.adapter != adapter);
}

#[derive(Clone, Copy)]
#[repr(transparent)]
struct Function(*const ());
unsafe impl Sync for Function {}
/// Version 1 has four functions, version 2 six.
#[repr(C)]
pub struct Interface {
    version: u32,
    functions: [Function; 6],
}
const fn interface(version: u32) -> Interface {
    Interface {
        version,
        functions: [
            Function(acquire as *const ()),
            Function(release as *const ()),
            Function(ranges as *const ()),
            Function(descriptors as *const ()),
            Function(more as *const ()),
            Function(release_more as *const ()),
        ],
    }
}
static VERSIONS: [Interface; 2] = [interface(1), interface(2)];
static MODES: [Function; 7] = [
    Function(count as *const ()),
    Function(preferred as *const ()),
    Function(first as *const ()),
    Function(next as *const ()),
    Function(create as *const ()),
    Function(add as *const ()),
    Function(give_back as *const ()),
];
static DESCRIPTOR_LIST: [Function; 4] = [
    Function(count_descriptors as *const ()),
    Function(first_descriptor as *const ()),
    Function(next_descriptor as *const ()),
    Function(release_descriptor as *const ()),
];
static RANGE_LIST: [Function; 4] = [
    Function(count_ranges as *const ()),
    Function(first_range as *const ()),
    Function(next_range as *const ()),
    Function(release_range as *const ()),
];

/// `DxgkCbQueryMonitorInterface`. The caller has checked the adapter.
pub unsafe fn query(version: u32, out: *mut *const Interface) -> u32 {
    let Some(found) = VERSIONS.iter().find(|v| v.version == version) else { return UNSUPPORTED };
    answer(out, found)
}
unsafe fn answer<T>(out: *mut T, value: T) -> u32 {
    if out.is_null() {
        return INVALID;
    }
    out.write(value);
    OK
}

fn at<T>(adapter: u64, output: u32, f: impl FnOnce(&mut Monitor) -> T) -> Result<T, u32> {
    if super::adapter::own(adapter).is_none() {
        return Err(BAD_ADAPTER);
    }
    let mut all = ALL.lock();
    all.iter_mut().find(|m| m.there && m.adapter == adapter && m.output == output).map(f).ok_or(NO_MONITOR)
}
type Table = *mut *const Function;
unsafe extern "win64" fn acquire(adapter: u64, output: u32, out: *mut u64, table: Table) -> u32 {
    if out.is_null() || table.is_null() {
        return INVALID;
    }
    match at(adapter, output, |m| {
        m.users += 1;
        m.handle
    }) {
        Ok(handle) => {
            table.write(MODES.as_ptr());
            answer(out, handle)
        }
        Err(status) => status,
    }
}
extern "win64" fn release(adapter: u64, handle: u64) -> u32 {
    if super::adapter::own(adapter).is_none() {
        return BAD_ADAPTER;
    }
    let mut all = ALL.lock();
    let Some(m) = all.iter_mut().find(|m| m.handle == handle && m.adapter == adapter && m.users != 0) else {
        return BAD_MODES;
    };
    m.users -= 1;
    if m.users == 0 {
        m.fresh.clear();
    }
    clean(&mut all);
    OK
}
unsafe fn lasting(adapter: u64, output: u32, beside: u64, list: &'static [Function; 4], out: *mut u64, table: Table) -> u32 {
    if out.is_null() || table.is_null() {
        return INVALID;
    }
    match at(adapter, output, |m| {
        m.lasting = true;
        m.handle + beside
    }) {
        Ok(handle) => {
            table.write(list.as_ptr());
            answer(out, handle)
        }
        Err(status) => status,
    }
}
unsafe extern "win64" fn ranges(adapter: u64, output: u32, out: *mut u64, table: Table) -> u32 {
    lasting(adapter, output, RANGES, &RANGE_LIST, out, table)
}
unsafe extern "win64" fn descriptors(adapter: u64, output: u32, out: *mut u64, table: Table) -> u32 {
    lasting(adapter, output, DESCRIPTORS, &DESCRIPTOR_LIST, out, table)
}
/// Timings that someone added by hand: none
unsafe extern "win64" fn more(adapter: u64, output: u32, number: *mut u32, list: *mut *const u8) -> u32 {
    if let Err(status) = at(adapter, output, |_| ()) {
        return status;
    }
    if answer(number, 0) != OK || answer(list, ptr::null()) != OK { INVALID } else { NOT_FOUND }
}
extern "win64" fn release_more(adapter: u64, _output: u32, _list: u64) -> u32 {
    if super::adapter::own(adapter).is_some() { OK } else { BAD_ADAPTER }
}

fn with<T>(handle: u64, wrong: u32, f: impl FnOnce(&mut Monitor) -> Result<T, u32>) -> Result<T, u32> {
    ALL.lock().iter_mut().find(|m| m.handle == handle).ok_or(wrong).and_then(f)
}
unsafe fn give<T>(value: Result<T, u32>, out: *mut T) -> u32 {
    value.map_or_else(|status| status, |value| answer(out, value))
}
/// An answer without an entry is no failure. The driver looks for a null.
unsafe fn entry<T>(found: Result<Option<*const T>, u32>, none: u32, out: *mut *const T) -> u32 {
    let missing = found == Ok(None);
    match give(found.map(|f| f.unwrap_or(ptr::null())), out) {
        OK if missing => none,
        status => status,
    }
}
fn place<T>(list: &[Box<T>], i: usize) -> Option<*const T> {
    list.get(i).map(|entry| &**entry as *const T)
}
fn index<T>(list: &[Box<T>], now: *const T) -> Option<usize> {
    list.iter().position(|entry| ptr::eq(&**entry, now))
}

unsafe extern "win64" fn count(h: u64, out: *mut u64) -> u32 {
    give(with(h, BAD_MODES, |m| Ok(m.modes.len() as u64)), out)
}
unsafe extern "win64" fn preferred(h: u64, out: *mut *const Mode) -> u32 {
    let best = |m: &mut Monitor| {
        let best = m.modes.iter().position(|mode| mode.preference == PREFERRED);
        Ok(best.and_then(|i| place(&m.modes, i)))
    };
    entry(with(h, BAD_MODES, best), NOTHING_PREFERRED, out)
}
unsafe extern "win64" fn first(h: u64, out: *mut *const Mode) -> u32 {
    entry(with(h, BAD_MODES, |m| Ok(place(&m.modes, 0))), EMPTY, out)
}
unsafe extern "win64" fn next(h: u64, now: *const Mode, out: *mut *const Mode) -> u32 {
    let next = |m: &mut Monitor| Ok(place(&m.modes, index(&m.modes, now).ok_or(BAD_MODE)? + 1));
    entry(with(h, BAD_MODES, next), NO_MORE, out)
}
unsafe extern "win64" fn create(h: u64, out: *mut *const Mode) -> u32 {
    if out.is_null() {
        return INVALID;
    }
    let new = with(h, BAD_MODES, |m| {
        if m.modes.len() + m.fresh.len() >= MOST {
            return Err(NO_MEMORY);
        }
        let id = m.modes.iter().chain(&m.fresh).map(|mode| mode.id.wrapping_add(1)).max().unwrap_or(0);
        m.fresh.push(Box::new(Mode { id, ..Mode::default() }));
        Ok(&**m.fresh.last().ok_or(NO_MEMORY)? as *const Mode)
    });
    give(new, out)
}
extern "win64" fn add(h: u64, new: *const Mode) -> u32 {
    let done = with(h, BAD_MODES, |m| {
        let i = index(&m.fresh, new).ok_or(BAD_MODE)?;
        let mode = *m.fresh[i];
        if mode.signal.active.contains(&0) || m.modes.iter().any(|k| k.id == mode.id) {
            return Err(BAD_MODE);
        }
        if m.modes.iter().any(|k| k.signal == mode.signal) {
            return Err(KNOWN_MODE);
        }
        if mode.preference == PREFERRED {
            m.modes.iter_mut().for_each(|k| k.preference = NOT_PREFERRED);
        }
        let mode = m.fresh.swap_remove(i);
        m.modes.push(mode);
        Ok(())
    });
    done.err().unwrap_or(OK)
}
extern "win64" fn give_back(h: u64, now: *const Mode) -> u32 {
    let done = with(h, BAD_MODES, |m| {
        if let Some(i) = index(&m.fresh, now) {
            m.fresh.swap_remove(i);
            return Ok(());
        }
        index(&m.modes, now).map(|_| ()).ok_or(BAD_MODE)
    });
    done.err().unwrap_or(OK)
}

fn described<T>(h: u64, f: impl FnOnce(&mut Monitor) -> Result<T, u32>) -> Result<T, u32> {
    with(h.wrapping_sub(DESCRIPTORS), BAD_DESCRIPTORS, f)
}
unsafe extern "win64" fn count_descriptors(h: u64, out: *mut u64) -> u32 {
    give(described(h, |m| Ok(m.descriptors.len() as u64)), out)
}
unsafe extern "win64" fn first_descriptor(h: u64, out: *mut *const Descriptor) -> u32 {
    entry(described(h, |m| Ok(place(&m.descriptors, 0))), EMPTY, out)
}
unsafe extern "win64" fn next_descriptor(h: u64, now: *const Descriptor, out: *mut *const Descriptor) -> u32 {
    let next = |m: &mut Monitor| Ok(place(&m.descriptors, index(&m.descriptors, now).ok_or(BAD_DESCRIPTOR)? + 1));
    entry(described(h, next), NO_MORE, out)
}
extern "win64" fn release_descriptor(h: u64, now: *const Descriptor) -> u32 {
    let known = described(h, |m| index(&m.descriptors, now).map(|_| ()).ok_or(BAD_DESCRIPTOR));
    known.err().unwrap_or(OK)
}

fn limited<T>(h: u64, f: impl FnOnce(&mut Monitor) -> Result<T, u32>) -> Result<T, u32> {
    with(h.wrapping_sub(RANGES), BAD_RANGES, f)
}
fn only(m: &Monitor) -> Option<*const Range> {
    m.range.as_deref().map(|r| r as *const Range)
}
unsafe extern "win64" fn count_ranges(h: u64, out: *mut u64) -> u32 {
    give(limited(h, |m| Ok(m.range.iter().count() as u64)), out)
}
unsafe extern "win64" fn first_range(h: u64, out: *mut *const Range) -> u32 {
    entry(limited(h, |m| Ok(only(m))), EMPTY, out)
}
/// At the end of this list the documentation names the answer of an empty one.
unsafe extern "win64" fn next_range(h: u64, now: *const Range, out: *mut *const Range) -> u32 {
    let next = |m: &mut Monitor| if only(m) == Some(now) { Ok(None) } else { Err(BAD_RANGE) };
    entry(limited(h, next), EMPTY, out)
}
extern "win64" fn release_range(h: u64, now: *const Range) -> u32 {
    limited(h, |m| if only(m) == Some(now) { Ok(()) } else { Err(BAD_RANGE) }).err().unwrap_or(OK)
}
