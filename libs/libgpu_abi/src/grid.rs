//! Versioned compute programs shared by native clients, LXE and drivers.
//! Each invocation owns exactly one u32. There are no indirect addresses,
//! branches, device pointers, or vendor binaries in the user ABI.
pub const MAGIC: u32 = u32::from_le_bytes(*b"AGD1");
pub const MAX_WORDS: usize = 3 + 2 * 14;
pub const MAX_BYTES: usize = 16 << 20;
pub const LITERAL: u32 = 0;
pub const ADD: u32 = 1;
pub const SUB: u32 = 2;
pub const MUL: u32 = 3;
pub const XOR: u32 = 4;
pub const AND: u32 = 5;
pub const OR: u32 = 6;
pub const SHL: u32 = 7;
pub const SHR: u32 = 8;

/// r0 = global invocation ID, r1 = buffer[r0]. Each instruction appends
/// one immutable register, starting at r2. Write the selected register back.
#[derive(Clone, Copy, Debug)]
pub struct Grid<'a> {
    words: &'a [u32],
    groups: u32,
}

impl<'a> Grid<'a> {
    pub fn parse(words: &'a [u32], groups: u32, capacity: usize) -> Option<Self> {
        let &[MAGIC, local, output, ref code @ ..] = words else {
            return None;
        };
        if !(1..=256).contains(&local)
            || !(1..=65535).contains(&groups)
            || words.len() > MAX_WORDS
            || code.len() % 2 != 0
            || output as usize >= 2 + code.len() / 2
            || (local * groups) as usize * 4 > capacity.min(MAX_BYTES)
        {
            return None;
        }
        for (i, pair) in code.chunks_exact(2).enumerate() {
            let ins = pair[0];
            if ins == LITERAL {
                continue;
            }
            let limit = i as u32 + 2;
            if !(ADD..=SHR).contains(&(ins & 255))
                || pair[1] != 0
                || (ins >> 8) & 255 >= limit
                || (ins >> 16) >= limit
            {
                return None;
            }
        }
        Some(Self { words, groups })
    }

    pub fn words(&self) -> &'a [u32] {
        self.words
    }
    pub fn groups(&self) -> u32 {
        self.groups
    }
    pub fn local(&self) -> u32 {
        self.words[1]
    }
    pub fn output(&self) -> u32 {
        self.words[2]
    }
    pub fn bytes(&self) -> usize {
        (self.groups * self.local()) as usize * 4
    }
}

/// Multi-group capability probe. The return value depends on both the
/// incoming word and the lane index, including across group boundaries.
pub const PROBE: [u32; 7] = [
    MAGIC,
    32,
    3,
    ADD | (1 << 8),
    0,
    XOR | (2 << 8) | (1 << 16),
    0,
];

/// Require a real readback before publishing the compute capability.
pub fn probe(run: impl FnOnce(Grid<'_>, &mut [u8]) -> bool) -> bool {
    let mut data = [0u8; 256];
    for (i, dst) in data.chunks_exact_mut(4).enumerate() {
        dst.copy_from_slice(&(i as u32 + 17).to_le_bytes());
    }
    let Some(job) = Grid::parse(&PROBE, 2, data.len()) else {
        return false;
    };
    run(job, &mut data)
        && data.chunks_exact(4).enumerate().all(|(i, v)| {
            let input = i as u32 + 17;
            v == ((i as u32 + input) ^ input).to_le_bytes()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_and_acyclic() {
        assert_eq!(Grid::parse(&PROBE, 2, 256).unwrap().bytes(), 256);
        assert!(Grid::parse(&PROBE, 2, 255).is_none());
        for len in 0..PROBE.len() {
            assert!(Grid::parse(&PROBE[..len], 2, 256).is_none());
        }
        for (idx, value) in [
            (0, 0),
            (1, 0),
            (1, 257),
            (2, 4),
            (3, 9),
            (3, 513),
            (3, 0x1000001),
            (4, 1),
            (5, 0x30004),
        ] {
            let mut bad = PROBE;
            bad[idx] = value;
            assert!(Grid::parse(&bad, 2, MAX_BYTES).is_none());
        }
        assert!(Grid::parse(&PROBE, 0, 1024).is_none());
        assert!(Grid::parse(&[MAGIC, 256, 1], 16385, usize::MAX).is_none());
        assert!(Grid::parse(&[MAGIC, 1, 2, 0, u32::MAX], 65535, MAX_BYTES).is_some());
    }
}
