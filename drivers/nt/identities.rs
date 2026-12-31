// SPDX-License-Identifier: MIT
//! `SE_EXPORTS`: numbers of privileges and well-known security identifiers
//! that drivers read, in the order of Microsoft's description of ntifs.h.
//! Every entry takes eight bytes.
use alloc::{boxed::Box, vec::Vec};

enum Entry {
    Privilege(u64),
    /// Authority and the parts behind it
    Sid(u8, &'static [u32]),
}
use Entry::{Privilege as P, Sid as S};

/// The last five entries came after the Windows version that drivers see.
const ALL: [Entry; 75] = [
    P(2), P(3), P(4), P(5), P(6), P(7), P(8), P(9), P(10),
    P(15), // page file
    P(14), // base priority
    P(11), P(12), P(13), P(16), P(17), P(18), P(19), P(20), P(21), P(22), P(23), P(24),
    S(0, &[0]),
    S(1, &[0]), // everyone
    S(2, &[0]),
    S(3, &[0]),
    S(3, &[1]),
    S(5, &[]),
    S(5, &[1]),
    S(5, &[2]),
    S(5, &[3]),
    S(5, &[4]),
    S(5, &[18]), // the system
    S(5, &[32, 544]), // administrators
    S(5, &[32, 545]),
    S(5, &[32, 546]),
    S(5, &[32, 547]),
    S(5, &[32, 548]),
    S(5, &[32, 549]),
    S(5, &[32, 550]),
    S(5, &[32, 551]),
    S(5, &[11]), // authenticated users
    S(5, &[12]),
    S(5, &[7]),
    P(25), P(26), P(27),
    S(5, &[19]),
    S(5, &[20]),
    P(28), P(29), P(30), P(31), P(32), P(33), P(34), P(35),
    S(5, &[17]),
    S(16, &[0]), // integrity levels
    S(16, &[4096]),
    S(16, &[8192]),
    S(16, &[12288]),
    S(16, &[16384]),
    S(3, &[4]),
    S(15, &[2, 1]),
    S(5, &[84, 0, 0, 0, 0, 0]),
    S(19, &[512, 8192]),
    S(5, &[80, 956_008_885, 3_418_522_649, 1_831_038_044, 1_853_292_631, 2_271_478_464]),
    P(36),
    S(0, &[0]), S(0, &[0]), S(0, &[0]), S(0, &[0]), S(0, &[0]),
];

/// The table, which stays for good
pub fn table() -> &'static [u64] {
    let entry = |e: &Entry| match e {
        P(number) => *number,
        S(authority, parts) => {
            let mut sid: Vec<u32> = Vec::with_capacity(2 + parts.len());
            sid.push(1 | (parts.len() as u32) << 8);
            sid.push(u32::from(*authority) << 24);
            sid.extend_from_slice(parts);
            Box::leak(sid.into_boxed_slice()).as_ptr() as u64
        }
    };
    Box::leak(ALL.iter().map(entry).collect::<Vec<u64>>().into_boxed_slice())
}
