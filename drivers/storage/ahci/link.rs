// SPDX-License-Identifier: MIT
//! Boot-time observation only. A link active after IDENTIFY says nothing
//! about the power state it will use while the disk is idle.
use core::fmt;

pub(super) struct Sample {
    pub cap: u32,
    pub cmd: u32,
    pub status: u32,
    pub sata: u16,
    pub features: u16,
    pub enabled: u16,
}

impl Sample {
    pub(super) fn from_identify(cap: u32, cmd: u32, status: u32, data: &[u8; 512]) -> Self {
        let word = |n: usize| u16::from_le_bytes([data[2 * n], data[2 * n + 1]]);
        Self {
            cap,
            cmd,
            status,
            sata: word(76),
            features: word(78),
            enabled: word(79),
        }
    }
}

fn flag(valid: bool, set: bool) -> &'static str {
    match (valid, set) {
        (false, _) => "?",
        (true, true) => "1",
        (true, false) => "0",
    }
}

impl fmt::Display for Sample {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let present = self.status & 15 == 3;
        let sata = present && !matches!(self.sata, 0 | 0xffff);
        let features = sata && self.features != 0xffff;
        let state = match (present, (self.status >> 8) & 15) {
            (true, 1) => "active",
            (true, 2) => "partial",
            (true, 6) => "slumber",
            (true, 8) => "devsleep",
            _ => "?",
        };
        write!(
            f,
            "salp={} alpe={} hipm={} dipm={} dipm_on={} link={}",
            flag(self.cap != u32::MAX, self.cap & (1 << 26) != 0),
            flag(self.cmd != u32::MAX, self.cmd & (1 << 26) != 0),
            flag(sata, self.sata & (1 << 9) != 0),
            flag(features, self.features & 8 != 0),
            flag(features && self.enabled != 0xffff, self.enabled & 8 != 0),
            state
        )
    }
}
