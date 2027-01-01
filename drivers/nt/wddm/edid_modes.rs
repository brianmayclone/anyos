// SPDX-License-Identifier: MIT
//! What a monitor can show, from what it says about itself (VESA E-EDID 1.4) in the form of
//! Microsoft's d3dkmdt.h (libdxg, MIT). Read are detailed timings, also those of CTA
//! extensions, and the common 60 Hz sizes of the older lists. Interlaced signals and the
//! numbered modes of CTA are left out. Drivers read those from the descriptor.
use alloc::{boxed::Box, vec::Vec};

pub const BLOCK: usize = 128;
const DMT: u32 = 1;
const OTHER: u32 = 255;
const PROGRESSIVE: u32 = 1;
const SRGB: u32 = 2;
pub const PREFERRED: u32 = 1;
pub const NOT_PREFERRED: u32 = 2;
/// `D3DKMDT_MONITOR_CAPABILITIES_ORIGIN`
const FROM_PROFILE: u32 = 1;
const FROM_DESCRIPTOR: u32 = 2;
const MAX_PIXEL_RATE: u32 = 2;

/// `D3DKMDT_VIDEO_SIGNAL_INFO`. Frequencies are fractions.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
#[repr(C)]
pub struct Signal {
    pub standard: u32,
    pub total: [u32; 2],
    pub active: [u32; 2],
    pub vertical: [u32; 2],
    pub horizontal: [u32; 2],
    pub rate: u64,
    pub order: u32,
}
/// `D3DKMDT_MONITOR_SOURCE_MODE`
#[derive(Clone, Copy, PartialEq, Default, Debug)]
#[repr(C)]
pub struct Mode {
    pub id: u32,
    pub signal: Signal,
    pub basis: u32,
    pub depth: [u32; 4],
    pub origin: u32,
    pub preference: u32,
}
/// `D3DKMDT_MONITOR_FREQUENCY_RANGE`: lowest and highest vertical and horizontal frequency
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(C)]
pub struct Range {
    origin: u32,
    pub limits: [[u32; 2]; 4],
    constraint: u32,
    pub rate: u64,
}
/// `D3DKMDT_MONITOR_DESCRIPTOR`
#[repr(C)]
pub struct Descriptor {
    id: u32,
    kind: u32,
    bytes: u64,
    data: *const u8,
    origin: u32,
}
const _: () = assert!(size_of::<Signal>() == 56 && size_of::<Mode>() == 96);
const _: () = assert!(size_of::<Range>() == 48 && size_of::<Descriptor>() == 32);

fn signal(standard: u32, rate: u32, total: [u32; 2], active: [u32; 2]) -> Signal {
    let (vertical, horizontal) = ([rate, total[0] * total[1]], [rate, total[0]]);
    Signal { standard, total, active, vertical, horizontal, rate: rate.into(), order: PROGRESSIVE }
}

/// VESA DMT at 60 Hz: width, height, whole width and height, clock in kHz
const COMMON: [[u32; 5]; 13] = [
    [640, 480, 800, 525, 25_175],
    [800, 600, 1056, 628, 40_000],
    [1024, 768, 1344, 806, 65_000],
    [1280, 720, 1650, 750, 74_250],
    [1280, 800, 1680, 831, 83_500],
    [1280, 960, 1800, 1000, 108_000],
    [1280, 1024, 1688, 1066, 108_000],
    [1440, 900, 1904, 934, 106_500],
    [1600, 900, 1800, 1000, 108_000],
    [1600, 1200, 2160, 1250, 162_000],
    [1680, 1050, 2240, 1089, 146_250],
    [1920, 1080, 2200, 1125, 148_500],
    [1920, 1200, 2080, 1235, 154_000],
];
fn common(width: u32, height: u32) -> Option<Signal> {
    let found = COMMON.iter().find(|m| m[..2] == [width, height])?;
    Some(signal(DMT, found[4] * 1000, [found[2], found[3]], [width, height]))
}

/// One of the timings with 18 bytes. Texts have no clock.
fn detailed(t: &[u8]) -> Option<Signal> {
    let long = |low: usize, high: u8| u32::from(t[low]) | u32::from(high) << 8;
    let rate = long(0, t[1]) * 10_000;
    let active = [long(2, t[4] >> 4), long(5, t[7] >> 4)];
    let blank = [long(3, t[4] & 15), long(6, t[7] & 15)];
    let interlaced = t[17] & 0x80 != 0;
    if rate == 0 || active.contains(&0) || interlaced {
        return None;
    }
    Some(signal(OTHER, rate, [active[0] + blank[0], active[1] + blank[1]], active))
}

fn list(signals: Vec<Signal>, depth: u32, origin: u32, best: Option<Signal>) -> Vec<Box<Mode>> {
    let mut modes: Vec<Box<Mode>> = Vec::new();
    for signal in signals {
        if modes.iter().any(|m| m.signal == signal) {
            continue;
        }
        let preference = if best == Some(signal) { PREFERRED } else { NOT_PREFERRED };
        let (id, depth) = (modes.len() as u32, [depth, depth, depth, 0]);
        modes.push(Box::new(Mode { id, signal, basis: SRGB, depth, origin, preference }));
    }
    modes
}

/// Modes of a monitor. One that names none gets sizes that nearly all can show. A broken
/// switch may answer with zeros only, and their sum is right.
pub fn modes(blocks: &[u8]) -> Vec<Box<Mode>> {
    let named = blocks.get(..BLOCK).map(|base| named(base, blocks)).unwrap_or_default();
    if !named.is_empty() {
        return named;
    }
    let all = COMMON.iter().filter(|m| m[0] <= 1600 && m[1] <= 1200).filter_map(|m| common(m[0], m[1]));
    list(all.collect(), 8, FROM_PROFILE, common(1024, 768))
}
fn named(base: &[u8], blocks: &[u8]) -> Vec<Box<Mode>> {
    let mut all: Vec<_> = base[54..126].chunks_exact(18).filter_map(detailed).collect();
    let best = detailed(&base[54..72]);
    for block in blocks.chunks_exact(BLOCK).skip(1).filter(|b| b[0] == 2 && b[2] >= 4) {
        let timings = block[..BLOCK - 1].get(block[2].into()..).unwrap_or_default();
        all.extend(timings.chunks_exact(18).take_while(|t| t[..2] != [0, 0]).filter_map(detailed));
    }
    for (byte, bit, width, height) in [(35, 5, 640, 480), (35, 0, 800, 600), (36, 3, 1024, 768)] {
        if base[byte] >> bit & 1 != 0 {
            all.extend(common(width, height));
        }
    }
    for pair in base[38..54].chunks_exact(2).filter(|p| *p != [1, 1] && p[0] != 0 && p[1] & 63 == 0) {
        let width = (u32::from(pair[0]) + 31) * 8;
        let (across, down) = [(16, 10), (4, 3), (5, 4), (16, 9)][usize::from(pair[1] >> 6)];
        all.extend(common(width, width * down / across));
    }
    let digital = base[20] & 0x80 != 0 && base[19] >= 4;
    let depth = match base[20] >> 4 & 7 {
        n @ 1..=6 if digital => u32::from(n) * 2 + 4,
        _ => 8,
    };
    list(all, depth, FROM_DESCRIPTOR, best)
}

/// The limits that a monitor names
pub fn range(blocks: &[u8]) -> Option<Box<Range>> {
    let d = blocks.get(54..126)?.chunks_exact(18).find(|d| d[..4] == [0, 0, 0, 0xfd])?;
    // The upper bit of a pair: the highest counts from 255. Both bits: the lowest too.
    let high = |bits: u8| if d[4] & bits & 10 != 0 { 255 } else { 0 };
    let low = |bits: u8| if d[4] & bits == bits { 255 } else { 0 };
    let value = |at: usize, add: u32, unit: u32| [(u32::from(d[at]) + add) * unit, 1];
    let limits = [value(5, low(3), 1), value(6, high(3), 1), value(7, low(12), 1000), value(8, high(12), 1000)];
    let rate = u64::from(d[9]) * 10_000_000;
    (rate != 0).then(|| Box::new(Range { origin: FROM_DESCRIPTOR, limits, constraint: MAX_PIXEL_RATE, rate }))
}

/// The blocks themselves. They have to stay where they are as long as this is used.
pub fn descriptors(blocks: &[u8]) -> Vec<Box<Descriptor>> {
    let one = |(i, block): (usize, &[u8])| {
        let kind = match (i, block[0]) {
            (0, _) => 1,
            (_, 0xf0) => 2,
            _ => OTHER,
        };
        Box::new(Descriptor { id: i as u32, kind, bytes: BLOCK as u64, data: block.as_ptr(), origin: FROM_DESCRIPTOR })
    };
    blocks.chunks_exact(BLOCK).enumerate().map(one).collect()
}
