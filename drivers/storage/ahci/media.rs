// SPDX-License-Identifier: MIT
//! Policy for the polled, secondary ports of the boot HBA.
pub(super) const CHANGE: u32 = (1 << 16) | (1 << 26); // SERR.DIAG.N and X
pub(super) fn eligible(cmd: u32, primary: u32, port: u32, optical: Option<u32>) -> bool {
    cmd != u32::MAX
        && cmd & ((1 << 18) | (1 << 21)) != 0
        && primary != port
        && optical != Some(port)
}

pub(super) fn present(ssts: u32) -> bool {
    ssts & 15 == 3
}

pub(super) fn capacity(data: &[u8; 512]) -> Option<u64> {
    let word = |n: usize| u16::from_le_bytes([data[n * 2], data[n * 2 + 1]]);
    // This driver issues DMA EXT against 512-byte logical sectors.
    if word(0) & 0x8000 != 0 || word(83) & (1 << 10) == 0 || word(106) & 0xd000 == 0x5000 {
        return None;
    }
    let n = u64::from_le_bytes(data[200..208].try_into().ok()?);
    (n > 0 && n <= 1 << 48).then_some(n)
}

#[derive(Default)]
pub(super) struct Link {
    stable: u8,
    latched: bool,
}

impl Link {
    // Readiness must persist for two polls. A software eject suppresses
    // rediscovery until an actual disconnect or latched PHY change.
    pub(super) fn ready(&mut self, up: bool, changed: bool, published: bool) -> bool {
        if !up || changed {
            self.latched = false;
            self.stable = 0;
            return false;
        }
        if published {
            self.latched = true;
        }
        if self.latched {
            return false;
        }
        self.stable = self.stable.saturating_add(1);
        // A drive can take several seconds after link-up to send its signature.
        // Retry transient readiness failures every two seconds at 4 Hz.
        if self.stable == 10 {
            self.stable = 2;
        }
        self.stable == 2
    }
}

// A polled port owns a single command table and bounce buffer. Even a
// different active tag means the controller has not relinquished the port.
pub(super) fn can_submit(cmd: u32, issued: u32, active: u32) -> bool {
    let enabled = super::CMD_ST | super::CMD_FRE;
    cmd != u32::MAX && cmd & enabled == enabled && issued == 0 && active == 0
}

/// The drive reports an error or a device fault. A drive that breaks can report
/// the fault alone, and then nothing was written.
pub(super) fn failed(tfd: u32) -> bool {
    tfd & 0x21 != 0
}

// Polled commands on secondary ports are non-NCQ. PRDBC must match the
// requested transfer, including zero for FLUSH CACHE. Reject ERR and DF.
pub(super) fn complete(tfd: u32, transferred: u32, requested: u32) -> bool {
    !failed(tfd) && transferred == requested
}
