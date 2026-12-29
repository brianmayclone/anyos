// SPDX-License-Identifier: MIT
//! What keeps the processors from resting, as one record for `sysinfo(27)`.
//! See docs/syscalls.md for the layout.
use super::{idle, quiet};
use crate::arch::x86::{acpi_pm, pit, smp};
use crate::{drivers::pci_msi, task::scheduler};
use alloc::vec::Vec;

const VERSION: u64 = 1;

pub(crate) fn record() -> Vec<u8> {
    let (firmware, sources) = acpi_pm::watch::numbers();
    let owners = pci_msi::owners();
    let threads = scheduler::idle_starts();
    let cpus = (smp::cpu_count() as usize).min(smp::MAX_CPUS);
    let mut words = Vec::with_capacity(
        8 + firmware.len() + 2 * (sources.len() + owners.len() + threads.len()) + cpus * (1 + idle::WORDS),
    );
    words.extend([
        VERSION, pit::real_ms_since_boot(), sources.len() as u64, owners.len() as u64,
        threads.len() as u64, cpus as u64, idle::WORDS as u64, quiet::rest_state().into(),
    ]);
    words.extend(firmware);
    words.extend(sources.iter().flatten());
    words.extend(owners.iter().flatten());
    words.extend(threads.iter().flat_map(|&(tid, cpu, starts)| [u64::from(tid) | (cpu as u64) << 32, starts.into()]));
    for cpu in 0..cpus {
        words.push(quiet::resting(cpu).into());
        words.extend(idle::numbers(cpu));
    }
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}
