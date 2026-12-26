// The filters follow image-webp 0.2.4 (MIT). See LICENSE-MIT and mod.rs.
//! Does loop filtering on webp lossy images
//!
//! An edge is filtered as a whole: 16 places, and across it the four samples
//! before and the four after it. There are no branches for single places, so
//! that the compiler can work on many of them at once.

/// The samples across an edge, the edge is between the rows 3 and 4.
type Edge = [[u8; 16]; 8];

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// 15.2 in the specification, changes 2 samples on each side at most.
    Simple,
    /// 15.3, between the subblocks of a macroblock.
    Subblock,
    /// 15.3, between macroblocks.
    Macroblock,
}

#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub hev_threshold: u8,
    pub interior: u8,
    pub edge: u8,
}

/// Filter the edge above `at`, `at` is its first sample below.
pub(crate) fn above<const COUNT: usize>(kind: Kind, limits: Limits, plane: &mut [u8], at: usize, stride: usize) {
    let start = at - 4 * stride;
    let plane = &mut plane[start..start + 7 * stride + COUNT];
    let mut edge = [[0; 16]; 8];
    for (row, samples) in edge.iter_mut().enumerate() {
        samples[..COUNT].copy_from_slice(&plane[row * stride..][..COUNT]);
    }
    filter(kind, limits, &mut edge);
    for (row, samples) in edge.iter().enumerate().skip(1).take(6) {
        plane[row * stride..][..COUNT].copy_from_slice(&samples[..COUNT]);
    }
}

/// Filter the edge left of `at`, `at` is its first sample on the right.
pub(crate) fn left<const COUNT: usize>(kind: Kind, limits: Limits, plane: &mut [u8], at: usize, stride: usize) {
    let start = at - 4;
    let plane = &mut plane[start..start + (COUNT - 1) * stride + 8];
    let mut edge = [[0; 16]; 8];
    for part in (0..COUNT).step_by(8) {
        let lines = core::array::from_fn(|line| *plane[(part + line) * stride..].first_chunk().unwrap());
        for (samples, turned) in edge.iter_mut().zip(turn(lines)) {
            samples[part..part + 8].copy_from_slice(&turned);
        }
    }
    filter(kind, limits, &mut edge);
    for part in (0..COUNT).step_by(8) {
        let samples = core::array::from_fn(|row: usize| *edge[row][part..].first_chunk().unwrap());
        for (line, turned) in turn(samples).iter().enumerate() {
            plane[(part + line) * stride..][..8].copy_from_slice(turned);
        }
    }
}

/// Exchange rows and columns.
#[inline(always)]
fn turn(rows: [[u8; 8]; 8]) -> [[u8; 8]; 8] {
    let mut rows = rows.map(u64::from_le_bytes);
    // Exchange the halves of pairs of rows, then quarters, then single bytes.
    for (distance, mask) in [(4, 0xFFFF_FFFF), (2, 0x0000_FFFF_0000_FFFF), (1, 0x00FF_00FF_00FF_00FF)] {
        for first in (0..8).filter(|row| row & distance == 0) {
            let second = first + distance;
            let shift = distance * 8;
            let change = (rows[first] >> shift ^ rows[second]) & mask;
            rows[first] ^= change << shift;
            rows[second] ^= change;
        }
    }
    rows.map(u64::to_le_bytes)
}

#[inline(always)]
fn c(val: i16) -> i16 {
    val.clamp(-128, 127)
}

/// `value` where the condition holds, otherwise 0.
#[inline(always)]
fn only(condition: bool, value: i16) -> i16 {
    -(condition as i16) & value
}

fn filter(kind: Kind, limits: Limits, edge: &mut Edge) {
    match kind {
        Kind::Simple => filter_kind::<0>(limits, edge),
        Kind::Subblock => filter_kind::<1>(limits, edge),
        Kind::Macroblock => filter_kind::<2>(limits, edge),
    }
}

fn filter_kind<const KIND: usize>(limits: Limits, edge: &mut Edge) {
    let [interior, edge_limit, threshold] = [limits.interior, limits.edge, limits.hev_threshold].map(i16::from);
    let [p3, p2, p1, p0, q0, q1, q2, q3] = edge;
    // How far neighbours differ at most, and those next to the edge.
    let (mut inner, mut near, mut across) = ([0i16; 16], [0i16; 16], [0i16; 16]);
    for i in 0..16 {
        let diff = |a: u8, b: u8| (a as i16 - b as i16).abs();
        near[i] = diff(p1[i], p0[i]).max(diff(q1[i], q0[i]));
        inner[i] = near[i].max(diff(p3[i], p2[i])).max(diff(p2[i], p1[i])).max(diff(q3[i], q2[i])).max(diff(q2[i], q1[i]));
        across[i] = diff(p0[i], q0[i]) * 2 + (diff(p1[i], q1[i]) >> 1);
    }
    for i in 0..16 {
        let signed = |value: u8| value as i16 - 128;
        let sample = |value: i16| (c(value) + 128) as u8;
        let (b2, b1, b0) = (signed(p2[i]), signed(p1[i]), signed(p0[i]));
        let (a0, a1, a2) = (signed(q0[i]), signed(q1[i]), signed(q2[i]));
        let wanted = (across[i] <= edge_limit) & (KIND == 0 || inner[i] <= interior);
        let high = near[i] > threshold;

        // The two samples at the edge.
        let outer = only(KIND != 1 || high, c(b1 - a1));
        let all = only(wanted, c(outer + 3 * (a0 - b0)));
        let some = only(KIND != 2 || high, all);
        let (down, up) = (c(some + 4) >> 3, c(some + 3) >> 3);
        let (mut on0, mut on1, mut on2) = (0, 0, 0);
        if KIND == 1 {
            on1 = only(!high, (down + 1) >> 1);
        }
        if KIND == 2 {
            let w = only(!high, all);
            on0 = (27 * w + 63) >> 7;
            on1 = (18 * w + 63) >> 7;
            on2 = (9 * w + 63) >> 7;
        }
        p0[i] = sample(b0 + up + on0);
        q0[i] = sample(a0 - down - on0);
        p1[i] = sample(b1 + on1);
        q1[i] = sample(a1 - on1);
        p2[i] = sample(b2 + on2);
        q2[i] = sample(a2 - on2);
    }
}
