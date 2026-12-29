//! NVMe SMART / Health log, controller-wide. The admin queue owns one
//! permanent DMA page. Timeouts invalidate the reading, never the DMA lease.

/// NVMe 2.0b, Get Log Page. Read 128 dwords, retaining async events.
pub(super) const LOG: u32 = (127 << 16) | (1 << 15) | 2;
const REFRESH_MS: u64 = 10_000;
const MAX_AGE_MS: u64 = 30_000;

#[derive(Default)]
pub(super) struct Health {
    pending: Option<(u16, u64)>,
    // Rate-limit commands independently of the last valid measurement.
    requested: Option<u64>,
    last: Option<(u64, i32)>,
}

impl Health {
    pub(super) fn pending(&self) -> bool {
        self.pending.is_some()
    }

    /// The caller holds the admin mutex across submission.
    pub(super) fn begin(&mut self, now: u64, id: u16) -> bool {
        if self.pending() || self.requested.is_some_and(|at| now.wrapping_sub(at) < REFRESH_MS) {
            return false;
        }
        self.requested = Some(now);
        self.pending = Some((id, now));
        true
    }

    /// A late reply releases the slot but cannot make old data current.
    /// Only read DMA after a matching, successful admin completion.
    pub(super) fn complete(&mut self, now: u64, sq: u16, id: u16, ok: bool, kelvin: impl FnOnce() -> u16) {
        let Some((expected, at)) = self.pending else { return };
        if sq != 0 || id != expected {
            return;
        }
        self.pending = None;
        if ok && now.wrapping_sub(at) < REFRESH_MS {
            if let Some(value) = temperature(kelvin()) {
                self.last = Some((at, value));
            }
        }
    }

    pub(super) fn value(&self, now: u64) -> Option<i32> {
        let (at, value) = self.last?;
        (now.wrapping_sub(at) < MAX_AGE_MS).then_some(value)
    }
}

// Composite Temperature is an unsigned integer in kelvin. Keep the range
// used for platform telemetry (-50 to +150 C), rounded to tenths.
fn temperature(kelvin: u16) -> Option<i32> {
    (224..=423).contains(&kelvin).then(|| i32::from(kelvin) * 10 - if kelvin <= 273 { 2732 } else { 2731 })
}
