//! Snapshot the low address window once when a PE32 mmap search fails.
//! Virtual byte counts can overlap. Only tracked shared files and device
//! areas have separate totals. Direct device PTEs count towards used only.
use super::{ProcessVmas, Ranges};

#[derive(Debug)]
pub(super) struct Occupancy {
    used: u64,
    reserved: u64,
    files: u64,
    devices: u64,
    largest_gap: u64,
}

pub(super) fn occupancy(proc: &ProcessVmas) -> Occupancy {
    let (low, limit) = proc.low;
    let bytes = |a: u64, b: u64| b.min(limit).saturating_sub(a.max(low));
    let mapped = |r: &Ranges| r.0.iter().map(|&(a, b)| bytes(a, b)).sum::<u64>();
    let mut next = low;
    let mut largest_gap = 0;
    for &(a, b) in &proc.vmas.0 {
        if a >= limit { break; }
        largest_gap = largest_gap.max(a.saturating_sub(next));
        next = next.max(b);
    }
    Occupancy {
        used: mapped(&proc.vmas),
        reserved: proc.reservations.iter().map(|r| bytes(r.base, r.end)).sum(),
        files: proc.files.iter().map(|f| bytes(f.addr, f.addr.saturating_add(f.len))).sum(),
        #[cfg(target_arch = "x86_64")]
        devices: proc.devices.iter().map(|m| mapped(&m.ranges)).sum(),
        #[cfg(not(target_arch = "x86_64"))]
        devices: 0,
        largest_gap: largest_gap.max(limit.saturating_sub(next)),
    }
}

impl Occupancy {
    pub(super) fn report(self, request: u64) {
        crate::serial_verbose_println!(
            "PE32 mmap: tid={} request={} used={} reservations={} shared_files={} device_areas={} largest_gap={}",
            crate::task::scheduler::debug_current_tid(), request, self.used, self.reserved, self.files, self.devices, self.largest_gap
        );
    }
}
